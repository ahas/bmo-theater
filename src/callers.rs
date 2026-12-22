//! What a unit's own key reaches (`docs/api.md`, 「Callers」): a call under a key is judged before its route, on the
//! relation the account service holds for the unit and, where a person is named, for that person too.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::app::App;
use crate::caller::{Caller, Credential, LONGEST_KEY, credential, header_text};
use crate::error::ApiError;
use crate::relations::{self, EDITOR, VIEWER};

/// Every route of the screens and the tool.
pub const SCREENS: &str = "theater/screen:*";
/// The three reads of a project's source.
pub const SOURCES: &str = "theater/source:*";
/// The three reads of a linked title, judged on the key alone.
pub const LINK_READS: &str = "theater/link-read:root";
/// The reads a share link's holder makes.
pub const LINKS: &str = "theater/link:*";
/// A video or a subtitle filed by a path on this machine.
pub const FILING: &str = "theater/filing:path";
/// The health route.
pub const HEALTH: &str = "theater/health:root";
/// The console's own standing: the key holding it is the console's, whose routes the face guards.
pub const CONSOLE: &str = "theater/console:root";

/// Lets a call under a unit's key on to its route where the unit holds what the route asks; a call under a token,
/// and one with no bearer at all, is the route's own to judge.
pub async fn admit(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
  let (parts, body) = request.into_parts();
  if let Ok(Credential::Key(key)) = credential(&app.settings, &parts.headers)
    && let Err(refused) = judged(&app, &key, &parts).await
  {
    return refused.into_response();
  }

  next.run(Request::from_parts(parts, body)).await
}

async fn judged(app: &App, key: &str, request: &Parts) -> Result<(), ApiError> {
  let path = request.uri.path();
  let reading = matches!(request.method, Method::GET | Method::HEAD);
  let changing = if reading { VIEWER } else { EDITOR };
  let (relation, object, person) = if path == "/health" {
    (VIEWER, HEALTH, None)
  } else if reading && path.starts_with("/shares/") {
    (VIEWER, LINKS, None)
  } else if path.starts_with("/links/") {
    // The reader is named, and the key neither acts for them nor shares the line with them.
    person(&request.headers)?;
    (VIEWER, LINK_READS, None)
  } else if path.starts_with("/project-source/") {
    (VIEWER, SOURCES, Some(person(&request.headers)?))
  } else {
    (changing, SCREENS, Some(person(&request.headers)?))
  };

  if holds(app, key, relation, object, person).await? {
    Ok(())
  } else {
    Err(refused(&format!("{relation} on {object}")))
  }
}

/// The account id `Owner-Key` names; a call naming none, or a key that is none, names no person a unit acts for.
fn person(headers: &HeaderMap) -> Result<&str, ApiError> {
  header_text(headers, "owner-key")
    .filter(|key| key.chars().count() <= LONGEST_KEY && relations::user(key).is_some())
    .ok_or_else(|| refused("a route of a person with no account id in Owner-Key"))
}

/// Whether this call files by a path on this machine: the service token's, or a unit's key whose unit and person
/// both hold the filing.
pub async fn files_by_path(app: &App, headers: &HeaderMap, caller: &Caller) -> Result<bool, ApiError> {
  Ok(match credential(&app.settings, headers)? {
    Credential::Service => true,
    Credential::Console => false,
    Credential::Key(key) => holds(app, &key, EDITOR, FILING, Some(caller.account()?)).await?,
  })
}

/// Whether the unit behind `key` holds `relation` on `object`; where a person is named, the unit holds it of its
/// own, acts for them, and they hold it. A service that does not answer is the request's fault, and never a yes.
async fn holds(
  app: &App,
  key: &str,
  relation: &str,
  object: &str,
  person: Option<&str>,
) -> Result<bool, ApiError> {
  let accounts = &app.relations;
  let Some(person) = person.and_then(relations::user) else {
    return accounts.caller_holds(key, relation, object, None).await;
  };
  // The person's own check never reads the unit's line, so the unit's is asked beside it.
  let (own, theirs) = tokio::join!(
    accounts.caller_holds(key, relation, object, None),
    accounts.caller_holds(key, relation, object, Some(&person))
  );

  own.and_then(|own| Ok(theirs? && own))
}

fn refused(what: &str) -> ApiError {
  ApiError::forbidden(format!("The call's key does not hold {what}."))
}
