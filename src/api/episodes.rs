//! The episodes: filing one, reading and changing it, its stream, its poster, the caller's position in it, and
//! its burns (`docs/api.md`, 「Titles」, 「Episodes」, 「Streams」, 「Positions and progress」, 「Burns」).

use std::path::Path as FilePath;

use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::HeaderMap;
use axum::response::{Json, Response};

use super::uploads::{Handed, Temporary, copy_in, grounded_file, number_field, receive, text_field};
use super::{Answer, Shared, body, created, id_of, no_content, one_line, page_size, paged, query, titles};
use crate::app::App;
use crate::burns;
use crate::caller::{Caller, caller};
use crate::callers::files_by_path;
use crate::clips::{self, NewClip};
use crate::error::ApiError;
use crate::media;
use crate::names::{self, video_type};
use crate::progress::reaches_done;
use crate::range;
use crate::relations::{self, Tuple, VIEWER};
use crate::scan::write_read;
use crate::store::{self, Stored, burn_of};
use crate::wire::{
  Burn, Deleted, Episode, EpisodeChange, EpisodeKind, FiledByPath, NewBurn, Page, PageQuery, Position,
  PositionSet, now_ms,
};

/// An episode the caller reads.
pub async fn readable(app: &App, caller: &Caller, id: &str) -> Answer<Stored> {
  let id = id_of(id, "episode")?;
  match store::episode(&app.pool, id, caller.account.as_deref()).await? {
    Some(stored) if app.reads(caller, &stored.standing).await? => Ok(stored),
    _ => Err(ApiError::not_found("No episode stands there.")),
  }
}

/// An episode the caller watches: one it reads, or one whose own object the account service names it a viewer
/// of, a grant, marked so (`docs/api.md`, 「Grants」). Only the routes that watch an episode reach it this way;
/// every other route reads it as `readable` does.
pub async fn watchable(app: &App, caller: &Caller, id: &str) -> Answer<Stored> {
  let id = id_of(id, "episode")?;
  let account = caller.account.as_deref();
  let Some(mut stored) = store::episode(&app.pool, id, account).await? else {
    return Err(ApiError::not_found("No episode stands there."));
  };
  let subject = caller.subject()?;
  let tuples: Vec<Tuple> = [stored.standing.object.clone(), relations::object("episode", id)]
    .into_iter()
    .map(|object| Tuple {
      subject: subject.clone(),
      relation: VIEWER,
      object,
    })
    .collect();
  match app.relations.checks(&tuples).await?.as_slice() {
    [true, _] => Ok(stored),
    [false, true] => {
      stored.episode.granted = true;
      Ok(stored)
    }
    _ => Err(ApiError::not_found("No episode stands there.")),
  }
}

/// What a filing names beside the file.
struct Filing {
  name: Option<String>,
  label: Option<String>,
  season: Option<i32>,
  number: Option<i32>,
}

/// The file a filing hands over, standing in the uploads folder, the name it came under, and what is named
/// beside it: an upload's bytes, or a copy of a path on the service's own host.
async fn received(
  app: &App,
  headers: &HeaderMap,
  caller: &Caller,
  request: Request,
) -> Answer<(Temporary, String, Filing)> {
  Ok(match receive(app, request).await? {
    Handed::Upload {
      file,
      file_name,
      fields,
    } => {
      let filing = Filing {
        name: text_field(&fields, "name"),
        label: text_field(&fields, "label"),
        season: number_field(&fields, "season")?,
        number: number_field(&fields, "number")?,
      };
      (file, file_name, filing)
    }
    Handed::Json(bytes) => {
      // A path is filed by the service's credential or a unit's key holding the filing alone, and only one inside the acting account's own
      // ground, as the receiver answers it (`docs/api.md`, 「The tool」), and a console call files by bytes.
      if !files_by_path(app, headers, caller).await? {
        return Err(ApiError::forbidden(
          "Only the service's credential, or a unit's key holding the filing, files a video by its path.",
        ));
      }
      let given: FiledByPath = body(&bytes)?;
      let path = grounded_file(app, caller.account()?, &given.path).await?;
      let file_name = super::uploads::file_name_of(&given.path);
      if video_type(names::extension(&file_name)).is_none() {
        return Err(not_a_video(&file_name));
      }
      let filing = Filing {
        name: given.name,
        label: given.label,
        season: given.season,
        number: given.number,
      };
      (copy_in(app, &path).await?, file_name, filing)
    }
  })
}

pub async fn file(
  State(app): Shared,
  headers: HeaderMap,
  Path(id): Path<String>,
  request: Request,
) -> Answer<Response> {
  let caller = caller(&app.settings, &headers)?;
  let (title, standing) = titles::readable(&app, &caller, &id).await?;
  app.may_change(&caller, &standing, "title").await?;
  let (file, file_name, filing) = received(&app, &headers, &caller, request).await?;
  let media_type = video_type(names::extension(&file_name)).ok_or_else(|| not_a_video(&file_name))?;
  let probe = match media::probe(&app.settings.media, &file.path).await {
    Ok(probe) => probe,
    Err(why) if why.starts_with("ffprobe refused") => media::Probe::default(),
    Err(why) => return Err(ApiError::failed(why)),
  };
  if !probe.has_video() {
    return Err(not_a_video(&file_name));
  }
  let name = match filing.name.as_deref() {
    Some(name) => one_line(name, "name")?,
    None => names::clean(names::stem(&file_name)),
  };
  let name = if name.is_empty() { file_name.clone() } else { name };
  let new = NewClip {
    title_id: title.id,
    season: filing.season,
    number: filing.number,
    name: &name,
    label: filing.label.as_deref().unwrap_or_default(),
    file_name: &file_name,
    media_type,
    creator: &caller.creator()?,
    burned_from: None,
  };
  let (id, path) = clips::file(&app, new, &file.path).await?;
  let poster = media::poster(&app.settings.media, &path, probe.duration_ms, &app.poster_path(id)).await;
  write_read(&app, id, &probe, poster).await?;
  let stored = store::episode(&app.pool, id, caller.account.as_deref())
    .await?
    .ok_or_else(|| ApiError::failed("the episode was not kept"))?;
  let mut told = stored.episode.clone();
  told.position = None;
  app.publish("episode.created", &told, &stored.standing);
  Ok(created(stored.episode))
}

fn not_a_video(file_name: &str) -> ApiError {
  ApiError::of("not-a-video", format!("{file_name} is no video the theater keeps."))
}

pub async fn read(State(app): Shared, headers: HeaderMap, Path(id): Path<String>) -> Answer<Json<Episode>> {
  let caller = caller(&app.settings, &headers)?;
  Ok(Json(watchable(&app, &caller, &id).await?.episode))
}

/// The title a change moves an episode to, where it names another one.
///
/// A move stands the episode under another title of its own realm, which the caller changes too; a library's
/// episode follows the title its file was indexed under (docs/api.md, 「Episodes」).
async fn destination_of(
  app: &App,
  caller: &Caller,
  stored: &Stored,
  title_id: Option<i64>,
) -> Answer<Option<i64>> {
  let episode = &stored.episode;
  Ok(match title_id {
    Some(title_id) if title_id != episode.title_id => {
      if episode.kind == EpisodeKind::Episode || stored.library_id.is_some() {
        return Err(ApiError::conflict(
          "A library's episode stays with the title its file was indexed under.",
        ));
      }
      let Some((title, standing)) = store::title(&app.pool, title_id).await? else {
        return Err(ApiError::of("unknown-title", format!("No title {title_id} stands.")));
      };
      if !app.reads(caller, &standing).await? {
        return Err(ApiError::of("unknown-title", format!("No title {title_id} stands.")));
      }
      if title.realm != episode.realm {
        return Err(ApiError::of(
          "not-in-realm",
          format!("Episode {} is not moved to a title of another realm.", episode.id),
        ));
      }
      app.may_change(caller, &standing, "title").await?;
      Some(title.id)
    }
    _ => None,
  })
}

pub async fn change(
  State(app): Shared,
  headers: HeaderMap,
  Path(id): Path<String>,
  bytes: Bytes,
) -> Answer<Json<Episode>> {
  let caller = caller(&app.settings, &headers)?;
  let stored = readable(&app, &caller, &id).await?;
  app.may_change(&caller, &stored.standing, "episode").await?;
  let change: EpisodeChange = body(&bytes)?;
  let destination = destination_of(&app, &caller, &stored, change.title_id).await?;
  let episode = stored.episode;
  let name = match &change.name {
    Some(name) => one_line(name, "name")?,
    None => episode.name,
  };
  let title_id = destination.unwrap_or(episode.title_id);
  let now = now_ms();
  sqlx::query(
    "UPDATE episodes SET title_id = $2, name = $3, label = $4, season = $5, number = $6, changed_at = $7 \
     WHERE id = $1",
  )
  .bind(episode.id)
  .bind(title_id)
  .bind(name)
  .bind(change.label.map(|label| label.trim().to_owned()).unwrap_or(episode.label))
  .bind(change.season.unwrap_or(episode.season))
  .bind(change.number.unwrap_or(episode.number))
  .bind(now)
  .execute(&app.pool)
  .await?;
  if let Some(destination) = destination {
    for title in [episode.title_id, destination] {
      sqlx::query("UPDATE titles SET changed_at = $2 WHERE id = $1")
        .bind(title)
        .bind(now)
        .execute(&app.pool)
        .await?;
    }
  }
  let stored = store::episode(&app.pool, episode.id, caller.account.as_deref())
    .await?
    .ok_or_else(|| ApiError::not_found("No episode stands there."))?;
  let mut told = stored.episode.clone();
  told.position = None;
  app.publish("episode.changed", &told, &stored.standing);
  if let Some(destination) = destination {
    for title in [episode.title_id, destination] {
      if let Some((title, standing)) = store::title(&app.pool, title).await? {
        app.publish("title.changed", &title, &standing);
      }
    }
  }
  Ok(Json(stored.episode))
}

pub async fn delete(State(app): Shared, headers: HeaderMap, Path(id): Path<String>) -> Answer<Response> {
  let caller = caller(&app.settings, &headers)?;
  let stored = readable(&app, &caller, &id).await?;
  app.may_change(&caller, &stored.standing, "episode").await?;
  if stored.episode.kind == EpisodeKind::Episode || stored.library_id.is_some() {
    return Err(ApiError::conflict("A library's episode goes with its file; it is not deleted alone."));
  }
  let subtitles = store::episode_subtitles(&app.pool, stored.episode.id).await?;
  sqlx::query("DELETE FROM episodes WHERE id = $1")
    .bind(stored.episode.id)
    .execute(&app.pool)
    .await?;
  let subtitles = subtitles.into_iter().map(|subtitle| subtitle.id);
  app.remove_derived(stored.episode.id, true, subtitles).await;
  app.publish(
    "episode.deleted",
    Deleted {
      id: stored.episode.id,
    },
    &stored.standing,
  );
  Ok(no_content())
}

/// An episode's file answered to a request, as 「Streams」 states.
pub async fn stream_of(app: &App, stored: &Stored, headers: &HeaderMap) -> Answer<Response> {
  match range::serve(FilePath::new(&stored.path), &stored.episode.media_type, headers).await? {
    Some(response) => Ok(response),
    None => {
      if stored.episode.available {
        sqlx::query("UPDATE episodes SET available = FALSE, changed_at = $2 WHERE id = $1")
          .bind(stored.episode.id)
          .bind(now_ms())
          .execute(&app.pool)
          .await?;
        if let Some(changed) = store::episode(&app.pool, stored.episode.id, None).await? {
          app.publish("episode.changed", &changed.episode, &changed.standing);
        }
      }
      Err(ApiError::not_found("The episode's file is no longer on disk."))
    }
  }
}

pub async fn stream(State(app): Shared, headers: HeaderMap, Path(id): Path<String>) -> Answer<Response> {
  let caller = caller(&app.settings, &headers)?;
  let stored = watchable(&app, &caller, &id).await?;
  stream_of(&app, &stored, &headers).await
}

pub async fn poster(State(app): Shared, headers: HeaderMap, Path(id): Path<String>) -> Answer<Response> {
  let caller = caller(&app.settings, &headers)?;
  let stored = watchable(&app, &caller, &id).await?;
  titles::poster_of(&app, stored.episode.id).await
}

pub async fn position(
  State(app): Shared,
  headers: HeaderMap,
  Path(id): Path<String>,
) -> Answer<Json<Position>> {
  let caller = caller(&app.settings, &headers)?;
  let account = caller.account()?.to_owned();
  let stored = watchable(&app, &caller, &id).await?;
  store::position(&app.pool, &account, stored.episode.id)
    .await?
    .map(Json)
    .ok_or_else(|| ApiError::not_found("The caller has no position in the episode."))
}

pub async fn set_position(
  State(app): Shared,
  headers: HeaderMap,
  Path(id): Path<String>,
  bytes: Bytes,
) -> Answer<Json<Position>> {
  let caller = caller(&app.settings, &headers)?;
  let account = caller.account()?.to_owned();
  let stored = watchable(&app, &caller, &id).await?;
  let set: PositionSet = body(&bytes)?;
  if !set.seconds.is_finite() || set.seconds < 0.0 {
    return Err(ApiError::bad_request("seconds is a number, 0 or more."));
  }
  let was = store::position(&app.pool, &account, stored.episode.id)
    .await?
    .is_some_and(|position| position.done);
  let done = match set.done {
    Some(done) => done,
    None => was || reaches_done(set.seconds, stored.episode.duration_ms),
  };
  sqlx::query(
    "INSERT INTO positions (account, episode_id, seconds, done, updated_at, set_aside) \
     VALUES ($1, $2, $3, $4, $5, FALSE) \
     ON CONFLICT (account, episode_id) DO UPDATE SET seconds = $3, done = $4, updated_at = $5, set_aside = FALSE",
  )
  .bind(&account)
  .bind(stored.episode.id)
  .bind(set.seconds)
  .bind(done)
  .bind(now_ms())
  .execute(&app.pool)
  .await?;
  let position = store::position(&app.pool, &account, stored.episode.id)
    .await?
    .ok_or_else(|| ApiError::failed("the position was not kept"))?;
  app.publish_for("position.changed", &position, &account);
  Ok(Json(position))
}

pub async fn burn(
  State(app): Shared,
  headers: HeaderMap,
  Path(id): Path<String>,
  bytes: Bytes,
) -> Answer<Response> {
  let caller = caller(&app.settings, &headers)?;
  let stored = readable(&app, &caller, &id).await?;
  // A burn files its output under the episode's title, so it is the title's editors'.
  app.may_change(&caller, &stored.standing, "title").await?;
  let new: NewBurn = body(&bytes)?;
  match store::subtitle(&app.pool, new.subtitle_id).await? {
    Some(subtitle) if subtitle.episode_id == stored.episode.id => {}
    _ => {
      return Err(ApiError::of(
        "unknown-subtitle",
        format!("The episode has no subtitle {}.", new.subtitle_id),
      ));
    }
  }
  Ok(created(
    burns::start(&app, stored.episode.id, new.subtitle_id, caller.creator()?).await?,
  ))
}

pub async fn burns(
  State(app): Shared,
  headers: HeaderMap,
  Path(id): Path<String>,
  given: Result<Query<PageQuery>, QueryRejection>,
) -> Answer<Json<Page<Burn>>> {
  let given = query(given)?;
  let caller = caller(&app.settings, &headers)?;
  let stored = readable(&app, &caller, &id).await?;
  let limit = page_size(given.limit)?;
  let rows = sqlx::query("SELECT * FROM burns WHERE episode_id = $1 AND id < $2 ORDER BY id DESC LIMIT $3")
    .bind(stored.episode.id)
    .bind(given.after.unwrap_or(i64::MAX))
    .bind(limit + 1)
    .fetch_all(&app.pool)
    .await?;
  let items = rows.iter().map(burn_of).collect::<Result<_, _>>()?;
  Ok(Json(paged(items, limit)))
}

pub async fn read_burn(
  State(app): Shared,
  headers: HeaderMap,
  Path(id): Path<String>,
) -> Answer<Json<Burn>> {
  let caller = caller(&app.settings, &headers)?;
  let id = id_of(&id, "burn")?;
  let burn = store::burn(&app.pool, id)
    .await?
    .ok_or_else(|| ApiError::not_found("No burn stands there."))?;
  readable(&app, &caller, &burn.episode_id.to_string())
    .await
    .map_err(|_| ApiError::not_found("No burn stands there."))?;
  Ok(Json(burn))
}
