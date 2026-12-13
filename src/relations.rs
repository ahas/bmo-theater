//! The account service's relation store as the theater reaches it (`docs/api.md`, 「Calls the theater makes」):
//! the one place a standing is read and written. Every member the theater keeps is an object
//! `theater/<kind>:<id>` there, its owner written as `owner` when it is made; who may read it is the store's
//! answer for `viewer`, who may change it its answer for `editor`. The theater keeps no permission rule of its
//! own, and a check the store does not answer refuses the call rather than a rule standing in for it.

use std::path::{Path, PathBuf};

use bmo_chain::CALLER_KEY;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::env_file;
use crate::error::ApiError;
use crate::outgoing;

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountService {
  pub address: String,
  pub token: String,
}

impl AccountService {
  /// The account service as the data root names it: each variable stands first in the process's own
  /// environment, else in the web unit's env file under the data root. A variable that stands in neither is an
  /// error naming it and the file.
  pub fn read(data_root: &Path) -> Result<Self, String> {
    let path = data_root.join(ENV_FILE);
    let file = env_file::read(&path)?;
    let named = |name: &str| {
      std::env::var(name)
        .ok()
        .or_else(|| file.get(name).cloned())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
          format!(
            "the account service is not named: set {name} in the environment or in {}",
            path.display()
          )
        })
    };

    Ok(Self {
      address: named(ADDRESS_VARIABLE)?.trim_end_matches('/').to_owned(),
      token: named(TOKEN_VARIABLE)?,
    })
  }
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
  client: reqwest::Client,
  /// Where the unit's own key stands, sent beside the token as `Caller-Key`.
  keys: Option<PathBuf>,
}

impl Relations {
  pub fn new(service: AccountService) -> Result<Self, String> {
    let client =
      bmo_app_transport::apply(reqwest::Client::builder(), &service.address)
        .build()
        .map_err(|why| {
          format!("the road to the account service {} does not build: {why}", service.address)
        })?;
    Ok(Self {
      service,
      client,
      keys: None,
    })
  }

  /// The account service called with the unit's key under `data_root` beside the token.
  pub fn keyed(mut self, data_root: PathBuf) -> Self {
    self.keys = Some(data_root);
    self
  }

  /// One call to the account service, its status and its JSON body. No clock bounds it: a call the service
  /// never answers waits, and one it cannot reach is refused.
  async fn ask(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
  ) -> Result<(StatusCode, Value), ApiError> {
    let url = format!("{}{path}", self.service.address);
    let sent = |key: Option<&str>| {
      let mut request = self.client.request(method.clone(), &url).bearer_auth(&self.service.token);
      if let Some(key) = key {
        request = request.header(CALLER_KEY, key);
      }
      if let Some(body) = &body {
        request = request.json(body);
      }
      request.send()
    };
    let unreached = |why: reqwest::Error| unanswered(&format!("the account service did not answer: {why}"));
    let key = self.keys.as_deref().and_then(outgoing::key);
    let mut answer = sent(key.as_deref()).await.map_err(unreached)?;
    if key.is_some() && outgoing::refused(answer.status()) {
      outgoing::say_refused(&self.service.address);
      answer = sent(None).await.map_err(unreached)?;
    }
    let status = answer.status();
    let answered = read_body(answer, path).await?;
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
    self.write_until(tuple, None).await
  }

  /// One relation written that ends at `ends`, in epoch milliseconds, where one is given.
  pub async fn write_until(&self, tuple: &Tuple, ends: Option<i64>) -> Result<(), ApiError> {
    let mut body = tuple.body();
    if let Some(ends) = ends {
      body["expiresAt"] = json!(ends);
    }
    let (status, _) = self.ask(Method::PUT, "/relations", Some(body)).await?;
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

  /// Whether the unit behind `key` holds `relation` on `object`, or, for a person `user:<id>`, whether it acts for
  /// them and they hold it.
  pub async fn caller_holds(
    &self,
    key: &str,
    relation: &str,
    object: &str,
    acting_for: Option<&str>,
  ) -> Result<bool, ApiError> {
    let mut body = json!({ "key": key, "relation": relation, "object": object });
    if let Some(person) = acting_for {
      body["for"] = json!(person);
    }
    let (status, answered) = self.ask(Method::POST, "/callers/check", Some(body)).await?;
    if !status.is_success() {
      return Err(unanswered(&format!("/callers/check answered {status}")));
    }
    answered
      .get("holds")
      .and_then(Value::as_bool)
      .ok_or_else(|| unanswered("/callers/check answered no holds"))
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

/// An answer's JSON body: none where the body is empty, an error where it is there and does not read. A refusal's
/// body is read only for what it adds; the status says the refusal.
async fn read_body(answer: reqwest::Response, path: &str) -> Result<Value, ApiError> {
  let refused = !answer.status().is_success();
  let bytes = answer
    .bytes()
    .await
    .map_err(|why| unanswered(&format!("the account service's answer to {path} did not read: {why}")))?;
  if bytes.is_empty() {
    return Ok(Value::Null);
  }
  match serde_json::from_slice(&bytes) {
    Ok(body) => Ok(body),
    Err(_) if refused => Ok(Value::Null),
    Err(why) => Err(unanswered(&format!("the account service's answer to {path} is not JSON: {why}"))),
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
