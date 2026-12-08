//! The account service's relation store as the theater reaches it (`docs/api.md`, 「Calls the theater makes」):
//! the one place a standing is read. A platform administrator is the account the store answers `admin` on
//! `platform:root` for; the theater writes none of those tuples and keeps no permission rule of its own — a
//! check the store does not answer refuses the call rather than a rule standing in for it.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::error::ApiError;

/// How long one relation call waits on the account service before the call is refused.
const ASK_SECONDS: u64 = 10;

/// The variables naming the account service's base address and its bearer token, and the env file under the
/// data root the web unit writes them into.
const ADDRESS_VARIABLE: &str = "WEB_ADDRESS";
const TOKEN_VARIABLE: &str = "WEB_TOKEN";
const ENV_FILE: &str = "env/web.env";

/// The object a platform administrator's standing is a relation on, and the relation itself.
const PLATFORM: &str = "platform:root";
const ADMIN: &str = "admin";

/// The account service as the theater reaches it: its base address and its bearer token.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountService {
  pub address: String,
  pub token: String,
}

impl AccountService {
  /// The account service the data root and the process name: each variable stands first in the process's own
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

/// The account service's relations, as a route reaches them.
#[derive(Clone, Debug)]
pub struct Relations {
  service: AccountService,
}

impl Relations {
  pub fn new(service: AccountService) -> Self {
    Self { service }
  }

  /// Whether the account the call names stands as a platform administrator: the store's answer for `admin` on
  /// `platform:root`. Nothing is allowed on a check the store does not answer: the call is refused instead.
  pub async fn platform_admin(&self, account: &str) -> Result<bool, ApiError> {
    if !self.service.named() {
      return Err(unanswered("no account service is named"));
    }

    let asked = json!({ "subject": format!("user:{account}"), "relation": ADMIN, "object": PLATFORM });
    let url = format!("{}{}", self.service.address, "/relations/check");
    let client = bmo_app_transport::apply(reqwest::Client::builder(), &url)
      .timeout(Duration::from_secs(ASK_SECONDS))
      .build()
      .map_err(|why| unanswered(&format!("the road to the account service does not build: {why}")))?;
    let answer = client
      .post(&url)
      .bearer_auth(&self.service.token)
      .json(&asked)
      .send()
      .await
      .map_err(|why| unanswered(&format!("the account service did not answer: {why}")))?;
    let status = answer.status();
    let answered: Value = answer
      .json()
      .await
      .unwrap_or(Value::Null);

    if !status.is_success() {
      return Err(unanswered(&format!("/relations/check answered {status}")));
    }

    answered.get("allowed").and_then(Value::as_bool).ok_or_else(|| {
      unanswered("the account service answered no standing that reads")
    })
  }
}

/// The refusal of a call whose standing could not be read: nothing is allowed on it, and the caller is not at
/// fault for it.
fn unanswered(why: &str) -> ApiError {
  ApiError::of(
    "access-unchecked",
    format!("Whether the caller stands as a platform administrator could not be checked: {why}."),
  )
}
