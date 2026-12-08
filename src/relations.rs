//! The account service's relation store as the theater reaches it (`docs/api.md`, 「Calls the theater makes」):
//! the one place a standing is read and written. Every member the theater keeps is an object
//! `theater/<kind>:<id>` there, its owner written as `owner` when it is made; who may read it is the store's
//! answer for `viewer`, who may change it its answer for `editor`. The theater keeps no permission rule of its
//! own, and a check the store does not answer refuses the call rather than a rule standing in for it.

use std::collections::BTreeMap;
use std::path::Path;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::error::ApiError;

/// The variables naming the account service's base address and its bearer token, and the env file under the
/// data root the web unit writes them into.
const ADDRESS_VARIABLE: &str = "WEB_ADDRESS";
const TOKEN_VARIABLE: &str = "WEB_TOKEN";
const ENV_FILE: &str = "env/web.env";

/// The relations the theater writes and asks.
pub const OWNER: &str = "owner";
pub const EDITOR: &str = "editor";
pub const VIEWER: &str = "viewer";

/// The account service as the theater reaches it: its base address and its bearer token.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountService {
  pub address: String,
  pub token: String,
}

impl AccountService {
  /// The account service as the data root names it: each variable stands first in the process's own
  /// environment, else in the web unit's env file under the data root.
  pub fn read(data_root: &Path) -> Self {
    let file = env_file(&data_root.join(ENV_FILE));
    let named = |name: &str| {
      std::env::var(name)
        .ok()
        .or_else(|| file.get(name).cloned())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    };

    Self {
      address: named(ADDRESS_VARIABLE).unwrap_or_default().trim_end_matches('/').to_owned(),
      token: named(TOKEN_VARIABLE).unwrap_or_default(),
    }
  }

  /// Whether the account service is named at all; a deployment that names none answers every check unreadable.
  pub fn named(&self) -> bool {
    !self.address.is_empty() && !self.token.is_empty()
  }
}

/// An env file's `NAME=value` lines.
fn env_file(path: &Path) -> BTreeMap<String, String> {
  std::fs::read_to_string(path)
    .unwrap_or_default()
    .lines()
    .filter(|line| !line.trim_start().starts_with('#'))
    .filter_map(|line| {
      let (name, value) = line.split_once('=')?;

      Some((name.trim().to_owned(), value.trim().trim_matches('"').to_owned()))
    })
    .collect()
}

/// One relation: who, which, on what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tuple {
  pub subject: String,
  pub relation: &'static str,
  pub object: String,
}

impl Tuple {
  fn body(&self) -> Value {
    json!({ "subject": self.subject, "relation": self.relation, "object": self.object })
  }
}

/// The subject an account stands as: `user:<id>`, or none where the account is no id.
pub fn user(account: &str) -> Option<String> {
  let id: i64 = account.trim().parse().ok()?;
  (id > 0).then(|| format!("user:{id}"))
}

/// The subject an organisation unit stands as.
pub fn unit(id: i64) -> String {
  format!("unit:{id}")
}

/// The object a member of the theater's stands as.
pub fn object(kind: &str, id: i64) -> String {
  format!("theater/{kind}:{id}")
}

/// The account service's relations, as a route reaches them.
#[derive(Clone, Debug)]
pub struct Relations {
  service: AccountService,
  client: Option<reqwest::Client>,
}

impl Relations {
  pub fn new(service: AccountService) -> Self {
    let client = service
      .named()
      .then(|| bmo_app_transport::apply(reqwest::Client::builder(), &service.address).build().ok())
      .flatten();
    Self { service, client }
  }

  /// One call to the account service, its status and its JSON body. No clock bounds it: a call the service
  /// never answers waits, and one it cannot reach is refused.
  async fn ask(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
  ) -> Result<(StatusCode, Value), ApiError> {
    let client = self.client.as_ref().ok_or_else(|| unanswered("no account service is named"))?;
    let url = format!("{}{path}", self.service.address);
    let mut request = client.request(method, &url).bearer_auth(&self.service.token);
    if let Some(body) = &body {
      request = request.json(body);
    }
    let answer = request
      .send()
      .await
      .map_err(|why| unanswered(&format!("the account service did not answer: {why}")))?;
    let status = answer.status();
    let answered = answer.json().await.unwrap_or(Value::Null);
    Ok((status, answered))
  }

  /// Whether one relation holds.
  pub async fn check(&self, tuple: &Tuple) -> Result<bool, ApiError> {
    let (status, answered) = self.ask(Method::POST, "/relations/check", Some(tuple.body())).await?;
    if !status.is_success() {
      return Err(unanswered(&format!("/relations/check answered {status}")));
    }
    answered
      .get("allowed")
      .and_then(Value::as_bool)
      .ok_or_else(|| unanswered("/relations/check answered no allowed"))
  }

  /// Whether each of several relations holds, in the order asked.
  pub async fn checks(&self, tuples: &[Tuple]) -> Result<Vec<bool>, ApiError> {
    if tuples.is_empty() {
      return Ok(Vec::new());
    }
    let checks: Vec<Value> = tuples.iter().map(Tuple::body).collect();
    let (status, answered) =
      self.ask(Method::POST, "/relations/checks", Some(json!({ "checks": checks }))).await?;
    if !status.is_success() {
      return Err(unanswered(&format!("/relations/checks answered {status}")));
    }
    let allowed: Option<Vec<bool>> = answered
      .get("allowed")
      .and_then(Value::as_array)
      .and_then(|each| each.iter().map(Value::as_bool).collect());
    match allowed {
      Some(allowed) if allowed.len() == tuples.len() => Ok(allowed),
      _ => Err(unanswered("/relations/checks answered no allowed for each check")),
    }
  }

  /// One relation written; writing one that stands changes nothing. A subject the account service does not
  /// hold is `forbidden`.
  pub async fn write(&self, tuple: &Tuple) -> Result<(), ApiError> {
    let (status, _) = self.ask(Method::PUT, "/relations", Some(tuple.body())).await?;
    if status.is_success() {
      Ok(())
    } else if status == StatusCode::NOT_FOUND {
      Err(ApiError::forbidden(format!(
        "The account service holds no {}, so it owns nothing here.",
        tuple.subject
      )))
    } else {
      Err(unanswered(&format!("PUT /relations answered {status} for {}", tuple.subject)))
    }
  }

  /// One relation removed; removing one that does not stand changes nothing.
  pub async fn remove(&self, tuple: &Tuple) -> Result<(), ApiError> {
    let (status, _) = self.ask(Method::DELETE, "/relations", Some(tuple.body())).await?;
    if status.is_success() {
      Ok(())
    } else {
      Err(unanswered(&format!("DELETE /relations answered {status}")))
    }
  }

  /// The company an account stands in, the unit its organisation's people share; none where the account
  /// stands in none.
  pub async fn company(&self, account: &str) -> Result<Option<i64>, ApiError> {
    let Some(subject) = user(account) else {
      return Ok(None);
    };
    let id = subject.trim_start_matches("user:");
    let (status, answered) = self.ask(Method::GET, &format!("/users/{id}/unit"), None).await?;
    if status == StatusCode::NOT_FOUND {
      return Ok(None);
    }
    if !status.is_success() {
      return Err(unanswered(&format!("/users/{id}/unit answered {status}")));
    }
    Ok(answered.pointer("/company/id").and_then(Value::as_i64))
  }
}

/// The refusal of a call whose standing could not be read: nothing is allowed on it, and the caller is not at
/// fault for it.
pub fn unanswered(why: &str) -> ApiError {
  ApiError::of(
    "access-unchecked",
    format!("The account service's relations could not be read or written: {why}."),
  )
}
