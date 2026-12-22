//! Who calls (`docs/api.md`, 「Callers」, 「Realms」): the service token, the console or a unit's own key, and the
//! account the call acts for. What a caller may read and change is never judged here: the account service's relations answer it
//! (`crate::app`, `crate::relations`).

use axum::http::{HeaderMap, header};
use sqlx::{Postgres, QueryBuilder};

use crate::error::ApiError;
use crate::relations;
use crate::settings::Settings;
use crate::wire::Realm;

/// The longest `Owner-Key` taken.
pub const LONGEST_KEY: usize = 200;

/// The credential a call came in under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credential {
  /// The service token.
  Service,
  /// The console's credential.
  Console,
  /// Neither token: a unit's own key, which the account service answers for (`crate::callers`).
  Key(String),
}

/// Who calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
  /// The account the call acts for.
  pub account: Option<String>,
}

/// Where a member stands: its realm, the account owning it in `mine` (empty in `organization`), who made it, and
/// the object it is in the account service's relations, which alone answer who reads and changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
  pub realm: Realm,
  pub owner: String,
  pub creator: String,
  pub object: String,
}

impl Standing {
  /// Where a member its maker alone owns stands.
  pub fn made_by(creator: &str, object: String) -> Self {
    Self {
      realm: Realm::Mine,
      owner: creator.to_owned(),
      creator: creator.to_owned(),
      object,
    }
  }

  /// The account the member belongs to: its owner in `mine`, its creator in `organization`; empty where no
  /// trace of one stands.
  pub fn holder(&self) -> &str {
    match self.realm {
      Realm::Mine => &self.owner,
      Realm::Organization => &self.creator,
    }
  }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
  headers
    .get(header::AUTHORIZATION)?
    .to_str()
    .ok()?
    .strip_prefix("Bearer ")
    .map(str::trim)
}

/// A header's text, trimmed, where it holds any.
pub fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
  headers.get(name)?.to_str().ok().map(str::trim).filter(|value| !value.is_empty())
}

/// The call's credential; 401 where it carries none.
pub fn credential(settings: &Settings, headers: &HeaderMap) -> Result<Credential, ApiError> {
  let given = bearer(headers).filter(|given| !given.is_empty()).ok_or_else(ApiError::unauthorized)?;
  let server = &settings.server.token;
  let console = &settings.console.token;
  Ok(if !server.is_empty() && given == server {
    Credential::Service
  } else if !console.is_empty() && given == console {
    Credential::Console
  } else {
    Credential::Key(given.to_owned())
  })
}

/// The caller of a route the screens use: the service, or the console or a unit's key with a reader's key. A
/// unit's key was judged before its route (`crate::callers::admit`). The console's `Owner-Role` is not read: a
/// standing is never taken off a header the call carries.
pub fn caller(settings: &Settings, headers: &HeaderMap) -> Result<Caller, ApiError> {
  let service = credential(settings, headers)? == Credential::Service;
  let key = header_text(headers, "owner-key");
  if key.is_some_and(|key| key.chars().count() > LONGEST_KEY) {
    return Err(ApiError::forbidden("The Owner-Key is longer than 200 characters."));
  }
  if service {
    return Ok(Caller {
      account: key.map(str::to_owned),
    });
  }
  let key = key.ok_or_else(|| ApiError::forbidden("The call carries no Owner-Key."))?;
  Ok(Caller {
    account: Some(key.to_owned()),
  })
}

impl Caller {
  /// The account the call acts for, or `no-account`.
  pub fn account(&self) -> Result<&str, ApiError> {
    self.account.as_deref().ok_or_else(ApiError::no_account)
  }

  /// The subject the call stands as in the account service's relations, or `no-account`: a call that names no
  /// account holds no relation, the service's own credential among them.
  pub fn subject(&self) -> Result<String, ApiError> {
    relations::user(self.account()?)
      .ok_or_else(|| ApiError::forbidden("The Owner-Key names no account of the deployment."))
  }

  /// What a member it makes records as its creator: the account it acts for, or `no-account`.
  pub fn creator(&self) -> Result<String, ApiError> {
    self.account().map(str::to_owned)
  }

  /// The owner a member it makes in `realm` takes: its account in `mine`, none in `organization`.
  pub fn owner_in(&self, realm: Realm) -> Result<String, ApiError> {
    match realm {
      Realm::Mine => self.account().map(str::to_owned),
      Realm::Organization => Ok(String::new()),
    }
  }

  /// The rows a list holds before the relations answer for each: the realm asked for, where it is given, and
  /// otherwise the organisation's with the caller's own `mine`. This only bounds the list; every row on it is
  /// still checked against the account service's relations. A list naming no account is `no-account`.
  pub fn push_listed(
    &self,
    query: &mut QueryBuilder<'_, Postgres>,
    alias: &str,
    realm: Option<Realm>,
  ) -> Result<(), ApiError> {
    let account = self.account()?.to_owned();
    match realm {
      Some(Realm::Mine) => {
        query.push(format!("{alias}.realm = 'mine' AND {alias}.owner = ")).push_bind(account);
      }
      Some(Realm::Organization) => {
        query.push(format!("{alias}.realm = 'organization'"));
      }
      None => {
        query
          .push(format!(
            "({alias}.realm = 'organization' OR ({alias}.realm = 'mine' AND {alias}.owner = "
          ))
          .push_bind(account)
          .push("))");
      }
    }
    Ok(())
  }
}
