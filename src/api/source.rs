//! The theater as a project's source (`docs/api.md`, 「As a project's source」): the three reads bmo-project's
//! source contract asks, each for the reader the call under the service token or a unit's key names in
//! `Owner-Key`, judged as that reader's own console call would be: the titles the account service names the reader a viewer of.

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Json;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder};

use super::{Answer, Shared, query};
use crate::caller::{Caller, Credential, credential, header_text};
use crate::error::ApiError;
use crate::store::{self, TITLE, title_of};
use crate::wire::Title;

/// The one kind of thing the theater lets a project link.
const KIND: &str = "title";
/// The most a find answers.
const FIND_MOST: i64 = 50;

/// The reader a source call names: the service token or a unit's key, and `Owner-Key`, judged as the reader's own
/// console call would be.
fn reader(app: &crate::app::App, headers: &HeaderMap) -> Answer<Caller> {
  if credential(&app.settings, headers)? == Credential::Console {
    return Err(ApiError::forbidden("A project source read takes the service token or a unit's key."));
  }
  let key = header_text(headers, "owner-key")
    .filter(|key| key.chars().count() <= crate::caller::LONGEST_KEY)
    .ok_or_else(|| ApiError::forbidden("The call names no reader in Owner-Key."))?;
  Ok(Caller {
    service: false,
    account: Some(key.to_owned()),
  })
}

fn summary(title: &Title) -> String {
  if title.description.is_empty() {
    format!("{} episodes", title.episode_count)
  } else {
    title.description.lines().next().unwrap_or_default().to_owned()
  }
}

#[derive(Debug, Deserialize)]
pub struct FindQuery {
  kind: Option<String>,
  q: Option<String>,
  limit: Option<i64>,
}

/// `GET /project-source/find`: the reader's titles whose names hold the words, the newest first.
pub async fn find(
  State(app): Shared,
  headers: HeaderMap,
  given: Result<Query<FindQuery>, QueryRejection>,
) -> Answer<Json<Value>> {
  let caller = reader(&app, &headers)?;
  let given = query(given)?;
  if given.kind.as_deref().is_some_and(|kind| kind != KIND) {
    return Ok(Json(json!({ "items": [] })));
  }
  let limit = given.limit.unwrap_or(20).clamp(1, FIND_MOST);
  // Bounded by the query, then checked against the account service's relations, reading on until the answer
  // holds `limit` titles or the rows end.
  let mut found = Vec::new();
  let mut before = i64::MAX;
  loop {
    let mut select = QueryBuilder::<Postgres>::new(format!("{TITLE} AND "));
    caller.push_listed(&mut select, "t", None)?;
    if let Some(part) = given.q.as_deref().map(str::trim).filter(|part| !part.is_empty()) {
      let escaped = part.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
      select.push(" AND t.name ILIKE ").push_bind(format!("%{escaped}%"));
    }
    select.push(" AND t.id < ").push_bind(before);
    select.push(" ORDER BY t.id DESC LIMIT ").push_bind(limit);
    let rows = select.build().fetch_all(&app.pool).await?;
    let read = rows.iter().map(title_of).collect::<Result<Vec<_>, _>>()?;
    let ended = (read.len() as i64) < limit;
    before = read.last().map_or(before, |(title, _)| title.id);
    found.extend(app.visible(&caller, read).await?);
    if ended || found.len() as i64 >= limit {
      break;
    }
  }
  found.truncate(limit as usize);
  let items: Vec<Value> = found
    .iter()
    .map(|title| json!({ "ref": title.id.to_string(), "title": title.name, "summary": summary(title) }))
    .collect();
  Ok(Json(json!({ "items": items })))
}

#[derive(Debug, Deserialize)]
pub struct Resolving {
  refs: Vec<String>,
}

/// `POST /project-source/resolve`: each title as the reader reads it, or `refused` where the reader reads none
/// of that id, so a title of another's realm is not told.
pub async fn resolve(
  State(app): Shared,
  headers: HeaderMap,
  Json(body): Json<Resolving>,
) -> Answer<Json<Value>> {
  let caller = reader(&app, &headers)?;
  let mut items = Vec::new();
  for reference in body.refs.iter().take(200) {
    let found = match reference.parse::<i64>() {
      Ok(id) => match app.read(&caller, store::title(&app.pool, id).await?, "title").await {
        Ok(found) => Some(found),
        Err(why) if why.code == "not-found" => None,
        Err(why) => return Err(why),
      },
      Err(_) => None,
    };
    items.push(match found {
      Some((title, _)) => json!({
        "ref": reference,
        "state": "ok",
        "title": title.name,
        "icon": "i-material-symbols-movie-outline",
        "summary": summary(&title),
        "changedAt": title.changed_at,
        "path": format!("/theater/titles/{}", title.id),
      }),
      None => json!({ "ref": reference, "state": "refused" }),
    });
  }
  Ok(Json(json!({ "items": items })))
}

#[derive(Debug, Deserialize)]
pub struct ReadQuery {
  #[serde(rename = "ref")]
  reference: String,
}

/// `GET /project-source/read`: a title holds videos, no text: 422 `no-text` for one the reader reads.
pub async fn read(
  State(app): Shared,
  headers: HeaderMap,
  given: Result<Query<ReadQuery>, QueryRejection>,
) -> Answer<Json<Value>> {
  let caller = reader(&app, &headers)?;
  let given = query(given)?;
  let id = given
    .reference
    .parse::<i64>()
    .map_err(|_| ApiError::not_found("No title stands there."))?;
  app.read(&caller, store::title(&app.pool, id).await?, "title").await?;
  Err(ApiError::no_text())
}
