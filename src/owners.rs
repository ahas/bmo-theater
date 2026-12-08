//! The start's pass over the members whose relations the account service does not hold yet (`docs/design.md`,
//! 「Who reads and changes」): each library, title, playlist, subtitle and share link is written owned by the
//! account its rows record — in `mine` its owner, in `organization` its creator, a library's title falling back
//! to its library's — and each grant as its account's relation on the episode. A member with no account behind
//! it is written nothing: it stays out of everyone's reach and is named in the log, so an owner can be set for
//! it, as is one whose account the account service does not hold; any other write that fails is named and tried
//! again at the next start.

use std::sync::Arc;

use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::api::grants::{grant_mark, grant_tuple};
use crate::api::shares::share_object;
use crate::app::App;
use crate::caller::Standing;
use crate::relations;
use crate::wire::{Permission, Realm};

/// What each kind of member is read with: its object, its realm, its owner and its creator, the rows already
/// marked passed over.
const MEMBERS: [(&str, &str); 5] = [
  (
    "library",
    "SELECT 'theater/library:' || l.id AS object, l.realm, l.owner, l.creator FROM libraries l",
  ),
  (
    "title",
    "SELECT 'theater/title:' || t.id AS object, t.realm, \
     CASE WHEN t.owner = '' THEN COALESCE(l.owner, '') ELSE t.owner END AS owner, \
     CASE WHEN t.creator = '' THEN COALESCE(l.creator, '') ELSE t.creator END AS creator \
     FROM titles t LEFT JOIN libraries l ON l.id = t.library_id",
  ),
  (
    "playlist",
    "SELECT 'theater/playlist:' || p.id AS object, p.realm, p.owner, p.creator FROM playlists p",
  ),
  (
    "subtitle",
    "SELECT 'theater/subtitle:' || s.id AS object, 'mine' AS realm, s.creator AS owner, s.creator \
     FROM subtitles s",
  ),
  (
    "share",
    "SELECT s.token AS object, 'mine' AS realm, s.creator AS owner, s.creator FROM shares s",
  ),
];

/// The pass, run once as the service starts, beside its routes.
pub async fn write_missing(app: Arc<App>) {
  let mut unowned = Vec::new();
  for (kind, select) in MEMBERS {
    let rows = match sqlx::query(select).fetch_all(&app.pool).await {
      Ok(rows) => rows,
      Err(why) => {
        eprintln!("bmo-theater: the {kind}s could not be read for their relations: {why}");
        continue;
      }
    };
    for row in &rows {
      let Some(standing) = standing_of(kind, row) else {
        continue;
      };
      if marked(&app, &standing.object).await {
        continue;
      }
      if relations::user(standing.holder()).is_none() {
        unowned.push(standing.object.clone());
        continue;
      }
      match app.own(&standing).await {
        Ok(()) => {}
        // The account it records is not one the account service holds: no owner stands for it.
        Err(why) if why.code == "forbidden" => unowned.push(standing.object.clone()),
        Err(why) => {
          eprintln!("bmo-theater: the relations of {} were not written: {}", standing.object, why.error)
        }
      }
    }
  }
  write_grants(&app, &mut unowned).await;
  if !unowned.is_empty() {
    eprintln!(
      "bmo-theater: {} members have no account recorded to own them and stay unreachable until one is set: {}",
      unowned.len(),
      unowned.join(", ")
    );
  }
}

fn standing_of(kind: &str, row: &PgRow) -> Option<Standing> {
  let object: String = row.try_get("object").ok()?;
  let realm: String = row.try_get("realm").ok()?;
  Some(Standing {
    realm: Realm::of(&realm)?,
    owner: row.try_get("owner").ok()?,
    creator: row.try_get("creator").ok()?,
    object: if kind == "share" { share_object(&object) } else { object },
  })
}

async fn marked(app: &App, mark: &str) -> bool {
  sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM relation_marks WHERE mark = $1)")
    .bind(mark)
    .fetch_one(&app.pool)
    .await
    .unwrap_or(false)
}

async fn write_grants(app: &App, unowned: &mut Vec<String>) {
  let rows = match sqlx::query("SELECT episode_id, account, permission FROM grants")
    .fetch_all(&app.pool)
    .await
  {
    Ok(rows) => rows,
    Err(why) => {
      eprintln!("bmo-theater: the grants could not be read for their relations: {why}");
      return;
    }
  };
  for row in &rows {
    let (Ok(episode), Ok(account), Ok(permission)) = (
      row.try_get::<i64, _>("episode_id"),
      row.try_get::<String, _>("account"),
      row.try_get::<String, _>("permission"),
    ) else {
      continue;
    };
    let mark = grant_mark(episode, &account);
    if marked(app, &mark).await {
      continue;
    }
    let Some(permission) = Permission::of(&permission) else {
      continue;
    };
    if relations::user(&account).is_none() {
      unowned.push(mark);
      continue;
    }
    match app.write_marked(&mark, &[grant_tuple(episode, &account, permission)]).await {
      Ok(()) => {}
      Err(why) if why.code == "forbidden" => unowned.push(mark),
      Err(why) => eprintln!("bmo-theater: the relation of grant {mark} was not written: {}", why.error),
    }
  }
}
