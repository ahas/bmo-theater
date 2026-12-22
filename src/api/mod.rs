//! The routes (`docs/api.md`): the helpers every route shares, the health, each resource's routes and the event
//! stream in a module of their own, and the console face's routes beside them where a face stands.

mod episodes;
mod events;
pub mod grants;
mod libraries;
mod playlists;
pub mod shares;
pub(crate) mod source;
mod subtitles;
mod titles;
mod uploads;
mod watching;

use std::future::Future;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{delete, get, post, put};
use serde::de::DeserializeOwned;

use crate::app::App;
use crate::caller::{Caller, Standing, credential};
use crate::callers;
use crate::error::ApiError;
use crate::wire::{Health, Page};

/// The most items a page answers, and how many where it names none.
const MOST: i64 = 1000;
const PAGE: i64 = 200;

type Answer<T> = Result<T, ApiError>;
type Shared = State<Arc<App>>;

/// Every route, the unknown ones answered `no-route`: the health, the routes the screens call under the console
/// face's guard, and the face's own routes, where a face stands (`docs/api.md`, 「Console」).
pub fn router(app: Arc<App>) -> Router {
  let face = app.face.clone();
  // A unit's key is judged behind the face's guard, which passes on every key that is not the console's.
  let admitted = middleware::from_fn_with_state(Arc::clone(&app), callers::admit);
  let screens = screens().route_layer(admitted.clone());
  let screens = match &face {
    Some(face) => face.guard_screens(screens),
    None => screens,
  };
  let health = Router::new().route("/health", get(health)).route_layer(admitted);
  let mut routes = health.merge(screens);
  if let Some(face) = &face {
    routes = routes.merge(face.router());
  }
  routes
    .fallback(|| async { ApiError::no_route() })
    .method_not_allowed_fallback(|| async { ApiError::no_route() })
    .with_state(app)
}

/// The routes the screens call, which the service's other callers reach as well.
fn screens() -> Router<Arc<App>> {
  Router::new()
    .route("/events", get(events::read))
    .route("/libraries", get(libraries::list).post(libraries::create))
    .route(
      "/libraries/{libraryId}",
      get(libraries::read).patch(libraries::change).delete(libraries::delete),
    )
    .route("/libraries/{libraryId}/scans", get(libraries::scans).post(libraries::scan))
    .route("/links/find", get(source::find))
    .route("/links/resolve", axum::routing::post(source::resolve))
    .route("/links/read", get(source::read))
    .route("/project-source/find", get(source::find))
    .route("/project-source/resolve", axum::routing::post(source::resolve))
    .route("/project-source/read", get(source::read))
    .route("/titles", get(titles::list).post(titles::create))
    .route("/titles/{titleId}", get(titles::read).patch(titles::change).delete(titles::delete))
    .route("/titles/{titleId}/poster", get(titles::poster))
    .route(
      "/titles/{titleId}/episodes",
      get(titles::episodes).post(episodes::file).layer(DefaultBodyLimit::disable()),
    )
    .route("/titles/{titleId}/progress", get(titles::progress))
    .route(
      "/episodes/{episodeId}",
      get(episodes::read).patch(episodes::change).delete(episodes::delete),
    )
    .route("/episodes/{episodeId}/stream", get(episodes::stream))
    .route("/episodes/{episodeId}/poster", get(episodes::poster))
    .route("/episodes/{episodeId}/position", get(episodes::position).put(episodes::set_position))
    .route("/watching", get(watching::list))
    .route("/watching/{episodeId}", delete(watching::set_aside))
    .route("/next-up", get(watching::next_up))
    .route(
      "/episodes/{episodeId}/subtitles",
      get(subtitles::list).post(subtitles::add).layer(DefaultBodyLimit::disable()),
    )
    .route("/episodes/{episodeId}/grants", get(grants::list).post(grants::grant))
    .route("/episodes/{episodeId}/grants/{user}", put(grants::change).delete(grants::end))
    .route("/episodes/{episodeId}/burns", get(episodes::burns).post(episodes::burn))
    .route("/burns/{burnId}", get(episodes::read_burn))
    .route("/subtitles/{subtitleFile}", get(subtitles::read).delete(subtitles::delete))
    .route("/subtitles/{subtitleId}/original", get(subtitles::original))
    .route("/playlists", get(playlists::list).post(playlists::create))
    .route(
      "/playlists/{playlistId}",
      get(playlists::read).patch(playlists::change).delete(playlists::delete),
    )
    .route("/playlists/{playlistId}/items", post(playlists::add))
    .route("/playlists/{playlistId}/progress", get(playlists::progress))
    .route("/shares", get(shares::list).post(shares::create))
    .route("/shares/{token}", get(shares::read).delete(shares::delete))
    .route("/shares/{token}/head", get(shares::head))
    .route("/shares/{token}/playlist", get(shares::playlist))
    .route("/shares/{token}/episodes", get(shares::episodes))
    .route("/shares/{token}/episodes/{episodeId}/stream", get(shares::stream))
    .route("/shares/{token}/episodes/{episodeId}/poster", get(shares::poster))
    .route("/shares/{token}/episodes/{episodeId}/subtitles", get(shares::subtitles))
    .route("/shares/{token}/subtitles/{subtitleFile}", get(shares::vtt))
}

fn query<T: DeserializeOwned>(given: Result<Query<T>, QueryRejection>) -> Answer<T> {
  given.map(|Query(query)| query).map_err(|why| ApiError::bad_request(why.body_text()))
}

fn body<T: DeserializeOwned>(bytes: &Bytes) -> Answer<T> {
  serde_json::from_slice(bytes)
    .map_err(|why| ApiError::bad_request(format!("The body does not read: {why}")))
}

fn created(value: impl serde::Serialize) -> Response {
  (StatusCode::CREATED, Json(value)).into_response()
}

fn no_content() -> Response {
  StatusCode::NO_CONTENT.into_response()
}

/// A page's size, refused where it is outside 1 to 1000.
fn page_size(limit: Option<i64>) -> Answer<i64> {
  let limit = limit.unwrap_or(PAGE);
  if !(1..=MOST).contains(&limit) {
    return Err(ApiError::bad_request("limit is 1 to 1000"));
  }
  Ok(limit)
}

/// A page of the members of a list the caller reads. `read` answers the list's rows after the member named, at
/// most one past `limit`; a page the account service's relations thin reads on past the last row read until it
/// is whole or the rows end.
async fn visible_page<T, F, Rows>(
  app: &App,
  caller: &Caller,
  mut after: Option<i64>,
  limit: i64,
  read: F,
  id: fn(&T) -> i64,
) -> Answer<Page<T>>
where
  F: Fn(Option<i64>) -> Rows,
  Rows: Future<Output = Answer<Vec<(T, Standing)>>>,
{
  let mut items = Vec::new();
  loop {
    let rows = read(after).await?;
    let ended = rows.len() as i64 <= limit;
    after = rows.last().map(|(row, _)| id(row));
    items.extend(app.visible(caller, rows).await?);
    if ended || items.len() as i64 > limit {
      break;
    }
  }
  Ok(paged(items, limit))
}

/// The `ILIKE` pattern of the names holding `part`, where it holds more than spaces.
fn name_pattern(part: Option<&str>) -> Option<String> {
  let part = part.map(str::trim).filter(|part| !part.is_empty())?;
  let escaped = part.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
  Some(format!("%{escaped}%"))
}

/// The first `limit` of rows read one past it, and whether more stand.
fn paged<T>(mut items: Vec<T>, limit: i64) -> Page<T> {
  let more = items.len() as i64 > limit;
  items.truncate(limit as usize);
  Page { items, more }
}

/// A name: one line, not blank.
fn one_line(text: &str, what: &str) -> Answer<String> {
  let text = text.trim();
  if text.is_empty() || text.contains('\n') {
    return Err(ApiError::bad_request(format!("The {what} is blank or more than one line.")));
  }
  Ok(text.to_owned())
}

/// An id a path names, `not-found` where it does not read as one.
fn id_of(text: &str, what: &str) -> Answer<i64> {
  text.parse().map_err(|_| ApiError::not_found(format!("No {what} stands at {text}.")))
}

// ---------------------------------------------------------------------------------------------------------
// Health

async fn health(State(app): Shared, headers: HeaderMap) -> Answer<Json<Health>> {
  credential(&app.settings, &headers)?;
  let reason = app.unready();
  Ok(Json(Health {
    ready: reason.is_none(),
    reason,
    version: crate::VERSION.to_owned(),
  }))
}
