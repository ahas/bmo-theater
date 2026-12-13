//! The share links and the share reads (`docs/api.md`, 「Share links」): a link made and ended by a caller who
//! reads its member, and what its token opens read with no owner key.

use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Json, Response};
use rand::Rng;
use rand::distr::Alphanumeric;
use sha2::{Digest, Sha256};

use super::subtitles::{subtitle_file, vtt_of};
use super::{Answer, Shared, body, created, episodes, id_of, no_content, query, titles};
use crate::app::App;
use crate::caller::{Caller, Standing, caller, credential};
use crate::console;
use crate::error::ApiError;
use crate::relations::{Tuple, VIEWER};
use crate::store::{self, Stored, share_of};
use crate::wire::{
  Episode, HeadQuery, NewShare, Page, Playlist, Realm, Share, ShareDeleted, ShareHead, SharesQuery,
  Subtitle, TitleKind, now_ms,
};

/// How many letters and digits a token holds.
const TOKEN_LENGTH: usize = 32;

fn fresh_token() -> String {
  rand::rng().sample_iter(&Alphanumeric).take(TOKEN_LENGTH).map(char::from).collect()
}

/// The object a link stands as in the account service's relations: its token's bytes in lowercase hex, as an
/// object's id takes no capital.
pub fn share_object(token: &str) -> String {
  let hex: String = token.bytes().map(|byte| format!("{byte:02x}")).collect();
  format!("theater/share:{hex}")
}

/// The relation a link opens by: `link:` as a viewer of the link's object, each with the SHA-256 of its token in
/// lowercase hex.
fn link_tuple(token: &str) -> Tuple {
  let digest: String = Sha256::digest(token.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
  Tuple {
    subject: format!("link:{digest}"),
    relation: VIEWER,
    object: format!("theater/link:{digest}"),
  }
}

/// Where the member a link opens stands, where it still stands.
async fn member_standing(app: &App, share: &Share) -> Answer<Option<Standing>> {
  if let Some(episode) = share.episode_id {
    return Ok(store::episode(&app.pool, episode, None).await?.map(|stored| stored.standing));
  }
  match share.playlist_id {
    Some(playlist) => Ok(store::playlist(&app.pool, playlist).await?.map(|(_, standing)| standing)),
    None => Ok(None),
  }
}

/// A link removed and told.
async fn end(app: &App, share: &Share) -> Answer<()> {
  let standing = member_standing(app, share).await?;
  sqlx::query("DELETE FROM shares WHERE token = $1")
    .bind(&share.token)
    .execute(&app.pool)
    .await?;
  let told = ShareDeleted {
    token: share.token.clone(),
  };
  match standing {
    Some(standing) => app.publish("share.deleted", told, &standing),
    None => app.events.publish("share.deleted", told, None, Some(share_object(&share.token))),
  }
  // The row is gone, so the link opens nothing whether or not its relation could be taken off.
  if let Err(why) = app.relations.remove(&link_tuple(&share.token)).await {
    eprintln!("bmo-theater: the relation of a share link taken away was not removed: {}", why.error);
  }
  Ok(())
}

/// The live link a token names: `not-found` where it names none, `gone` where its time has passed.
async fn live(app: &App, token: &str) -> Answer<Share> {
  let share = store::share(&app.pool, token, &app.settings.share.address)
    .await?
    .ok_or_else(|| ApiError::not_found("No share link stands at that token."))?;
  if share.expires_at.is_some_and(|expires| expires <= now_ms()) {
    end(app, &share).await?;
    return Err(ApiError::gone("The share link's time has passed."));
  }
  Ok(share)
}

/// The episodes a link opens, in its playlist's order.
async fn opened(app: &App, share: &Share) -> Answer<(Vec<Stored>, Option<Playlist>)> {
  if let Some(episode) = share.episode_id {
    let found = store::episode(&app.pool, episode, None).await?;
    return Ok((found.into_iter().collect(), None));
  }
  let Some(playlist) = share.playlist_id else {
    return Ok((Vec::new(), None));
  };
  let Some((playlist, _)) = store::playlist(&app.pool, playlist).await? else {
    return Ok((Vec::new(), None));
  };
  Ok((store::episodes_named(&app.pool, &playlist.episode_ids, None).await?, Some(playlist)))
}

/// One episode a link opens, or `not-found`.
async fn opened_episode(app: &App, share: &Share, episode: &str) -> Answer<Stored> {
  let id = id_of(episode, "episode")?;
  opened(app, share)
    .await?
    .0
    .into_iter()
    .find(|stored| stored.episode.id == id)
    .ok_or_else(|| ApiError::not_found("The link opens no such episode."))
}

/// The link a share read names, under any credential: a live link whose relation stands too; anything else is
/// not found.
async fn share_read(app: &App, headers: &HeaderMap, token: &str) -> Answer<Share> {
  credential(&app.settings, headers)?;
  let share = live(app, token).await?;
  let link = link_tuple(&share.token);
  app.relate(&link, share.expires_at).await?;
  if !app.relations.check(&link).await? {
    return Err(ApiError::not_found("No share link stands at that token."));
  }
  Ok(share)
}

pub async fn list(
  State(app): Shared,
  headers: HeaderMap,
  given: Result<Query<SharesQuery>, QueryRejection>,
) -> Answer<Json<Page<Share>>> {
  let given = query(given)?;
  let caller = caller(&app.settings, &headers)?;
  let rows = sqlx::query(
    "SELECT * FROM shares WHERE ($1::BIGINT IS NULL OR episode_id = $1) AND ($2::BIGINT IS NULL OR playlist_id = $2) \
     ORDER BY created_at, token",
  )
  .bind(given.episode_id)
  .bind(given.playlist_id)
  .fetch_all(&app.pool)
  .await?;
  let mut listed = Vec::new();
  for row in &rows {
    let share = share_of(row, &app.settings.share.address)?;
    if share.expires_at.is_some_and(|expires| expires <= now_ms()) {
      end(&app, &share).await?;
      continue;
    }
    if let Some(standing) = member_standing(&app, &share).await? {
      listed.push((share, standing));
    }
  }
  let items = app.visible(&caller, listed).await?;
  Ok(Json(Page { items, more: false }))
}

/// Where the member a new link names stands, read by the caller.
async fn named(app: &App, caller: &Caller, new: &NewShare) -> Answer<Standing> {
  match (new.episode_id, new.playlist_id) {
    (Some(episode), None) => Ok(episodes::readable(app, caller, &episode.to_string()).await?.standing),
    (None, Some(playlist)) => {
      Ok(app.read(caller, store::playlist(&app.pool, playlist).await?, "playlist").await?.1)
    }
    _ => Err(ApiError::bad_request("A link names an episodeId or a playlistId, one of the two.")),
  }
}

pub async fn create(State(app): Shared, headers: HeaderMap, bytes: Bytes) -> Answer<Response> {
  let caller = caller(&app.settings, &headers)?;
  let new: NewShare = body(&bytes)?;
  let standing = named(&app, &caller, &new).await?;
  if new.expires_at.is_some_and(|expires| expires <= now_ms()) {
    return Err(ApiError::bad_request("expiresAt is not in the future."));
  }
  let standing_link = sqlx::query("SELECT * FROM shares WHERE episode_id = $1 OR playlist_id = $2")
    .bind(new.episode_id)
    .bind(new.playlist_id)
    .fetch_optional(&app.pool)
    .await?;
  if let Some(row) = standing_link {
    let share = share_of(&row, &app.settings.share.address)?;
    if share.expires_at.is_none_or(|expires| expires > now_ms()) {
      return Ok(Json(share).into_response());
    }
    end(&app, &share).await?;
  }
  let token = fresh_token();
  sqlx::query(
    "INSERT INTO shares (token, episode_id, playlist_id, creator, created_at, expires_at) \
     VALUES ($1, $2, $3, $4, $5, $6)",
  )
  .bind(&token)
  .bind(new.episode_id)
  .bind(new.playlist_id)
  .bind(caller.creator()?)
  .bind(now_ms())
  .bind(new.expires_at)
  .execute(&app.pool)
  .await?;
  let share = store::share(&app.pool, &token, &app.settings.share.address)
    .await?
    .ok_or_else(|| ApiError::failed("the link was not kept"))?;
  // The one who makes a link owns it, beside the editors of what it opens.
  let own = Standing {
    realm: Realm::Mine,
    owner: share.creator.clone(),
    creator: share.creator.clone(),
    object: share_object(&token),
  };
  if let Err(why) = app.own(&own).await {
    sqlx::query("DELETE FROM shares WHERE token = $1")
      .bind(&token)
      .execute(&app.pool)
      .await?;
    return Err(why);
  }
  // A link whose relation is not written yet is written at its first opening.
  if let Err(why) = app.relate(&link_tuple(&token), share.expires_at).await {
    eprintln!("bmo-theater: the relation of a share link was not written: {}", why.error);
  }
  app.publish("share.created", &share, &standing);
  Ok(created(share))
}

pub async fn read(
  State(app): Shared,
  headers: HeaderMap,
  Path(token): Path<String>,
) -> Answer<Json<Share>> {
  Ok(Json(share_read(&app, &headers, &token).await?))
}

pub async fn delete(State(app): Shared, headers: HeaderMap, Path(token): Path<String>) -> Answer<Response> {
  let caller = caller(&app.settings, &headers)?;
  let share = store::share(&app.pool, &token, &app.settings.share.address)
    .await?
    .ok_or_else(|| ApiError::not_found("No share link stands at that token."))?;
  let unseen = || ApiError::not_found("No share link stands at that token.");
  let standing = member_standing(&app, &share).await?.ok_or_else(unseen)?;
  if !app.reads(&caller, &standing).await? {
    return Err(unseen());
  }
  let own = share_object(&share.token);
  app.may_change_any(&caller, &[&own, &standing.object], "share link").await?;
  end(&app, &share).await?;
  Ok(no_content())
}

/// An episode as a share read answers it: with no position.
fn shared(stored: Stored) -> Episode {
  Episode {
    position: None,
    ..stored.episode
  }
}

pub async fn playlist(
  State(app): Shared,
  headers: HeaderMap,
  Path(token): Path<String>,
) -> Answer<Json<Playlist>> {
  let share = share_read(&app, &headers, &token).await?;
  opened(&app, &share)
    .await?
    .1
    .map(Json)
    .ok_or_else(|| ApiError::not_found("The link opens an episode, not a playlist."))
}

pub async fn episodes(
  State(app): Shared,
  headers: HeaderMap,
  Path(token): Path<String>,
) -> Answer<Json<Page<Episode>>> {
  let share = share_read(&app, &headers, &token).await?;
  let items = opened(&app, &share).await?.0.into_iter().map(shared).collect();
  Ok(Json(Page { items, more: false }))
}

pub async fn stream(
  State(app): Shared,
  headers: HeaderMap,
  Path((token, episode)): Path<(String, String)>,
) -> Answer<Response> {
  let share = share_read(&app, &headers, &token).await?;
  let stored = opened_episode(&app, &share, &episode).await?;
  episodes::stream_of(&app, &stored, &headers).await
}

pub async fn poster(
  State(app): Shared,
  headers: HeaderMap,
  Path((token, episode)): Path<(String, String)>,
) -> Answer<Response> {
  let share = share_read(&app, &headers, &token).await?;
  let stored = opened_episode(&app, &share, &episode).await?;
  titles::poster_of(&app, stored.episode.id).await
}

pub async fn subtitles(
  State(app): Shared,
  headers: HeaderMap,
  Path((token, episode)): Path<(String, String)>,
) -> Answer<Json<Page<Subtitle>>> {
  let share = share_read(&app, &headers, &token).await?;
  let stored = opened_episode(&app, &share, &episode).await?;
  Ok(Json(Page {
    items: store::episode_subtitles(&app.pool, stored.episode.id).await?,
    more: false,
  }))
}

pub async fn vtt(
  State(app): Shared,
  headers: HeaderMap,
  Path((token, segment)): Path<(String, String)>,
) -> Answer<Response> {
  let share = share_read(&app, &headers, &token).await?;
  let (id, vtt) = subtitle_file(&segment)?;
  if !vtt {
    return Err(ApiError::not_found("A subtitle is read here as its WebVTT, <id>.vtt."));
  }
  let subtitle = store::subtitle(&app.pool, id)
    .await?
    .ok_or_else(|| ApiError::not_found("No subtitle stands there."))?;
  opened_episode(&app, &share, &subtitle.episode_id.to_string()).await?;
  vtt_of(&app, subtitle.id).await
}

pub async fn head(
  State(app): Shared,
  headers: HeaderMap,
  Path(token): Path<String>,
  given: Result<Query<HeadQuery>, QueryRejection>,
) -> Answer<Json<ShareHead>> {
  let given = query(given)?;
  let share = share_read(&app, &headers, &token).await?;
  let url = share
    .url
    .clone()
    .ok_or_else(|| ApiError::not_found("No share address is set, so the link has no head."))?;
  let (episodes, playlist) = opened(&app, &share).await?;
  let first = episodes.first();
  let title = match first {
    Some(stored) => store::title(&app.pool, stored.episode.title_id).await?.map(|(title, _)| title),
    None => None,
  };
  let (name, kind, description) = match (&playlist, first, &title) {
    (Some(playlist), ..) => (playlist.name.clone(), "video.other", None),
    (None, Some(stored), Some(title)) => (
      format!("{} · {}", title.name, stored.episode.name),
      if title.kind == TitleKind::Show { "video.episode" } else { "video.movie" },
      Some(title.description.clone()).filter(|text| !text.is_empty()),
    ),
    (None, Some(stored), None) => (stored.episode.name.clone(), "video.movie", None),
    (None, None, _) => return Err(ApiError::not_found("The link opens nothing that stands.")),
  };
  let image = first
    .filter(|stored| stored.episode.has_poster)
    .map(|stored| format!("/shares/{}/episodes/{}/poster", share.token, stored.episode.id));
  let language = given.language.as_deref();
  let word = |key: &str, default: &str| {
    app
      .face
      .as_ref()
      .and_then(|face| console::word(face, language, key))
      .unwrap_or_else(|| default.to_owned())
  };
  Ok(Json(ShareHead {
    title: name,
    description,
    image,
    url,
    locale: word("theater.share.locale", "en_US"),
    site_name: word("theater.share.siteName", "Theater"),
    kind: kind.to_owned(),
  }))
}
