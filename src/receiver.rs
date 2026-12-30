//! The receiver as the theater reaches it (`docs/api.md`, 「Calls the theater makes」): a person's own ground, the
//! folders on this machine that are theirs. A library is registered, and a file filed by path, only inside it
//! (`docs/api.md`, 「Libraries」).

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::env_file;
use crate::error::ApiError;
use crate::outgoing;
use crate::settings;

/// The env file under the data root the receiver writes its road into, and its variables.
pub const ENV_FILE: &str = "env/receiver.env";
const ADDRESS_VARIABLE: &str = "RECEIVER_ADDRESS";
const TOKEN_VARIABLE: &str = "RECEIVER_TOKEN";

/// The receiver's boundary.
#[derive(Clone, Debug)]
pub struct Receiver {
  address: String,
  token: String,
  client: reqwest::Client,
  /// Where the unit's own key stands.
  data_root: PathBuf,
}

impl Receiver {
  /// The receiver as the settings' `[receiver]` names it, else as the env file under the data root does. A name
  /// that stands in neither is an error naming it and the file.
  pub fn new(named: &settings::Receiver, data_root: &Path) -> Result<Self, String> {
    let path = data_root.join(ENV_FILE);
    let file = env_file::read(&path)?;
    let either = |set: &str, key: &str, variable: &str| {
      Some(set.trim())
        .filter(|value| !value.is_empty())
        .or_else(|| file.get(variable).map(|value| value.trim()).filter(|value| !value.is_empty()))
        .map(str::to_owned)
        .ok_or_else(|| {
          format!("the receiver is not named: set {variable} in {} or [receiver] {key}", path.display())
        })
    };
    let address = either(&named.address, "address", ADDRESS_VARIABLE)?.trim_end_matches('/').to_owned();
    let token = either(&named.token, "token", TOKEN_VARIABLE)?;
    let client = bmo_app_transport::apply(reqwest::Client::builder(), &address)
      .build()
      .map_err(|why| format!("the road to the receiver {address} does not build: {why}"))?;
    Ok(Self {
      address,
      token,
      client,
      data_root: data_root.to_path_buf(),
    })
  }

  /// The folders that are the account's own ground, as the receiver answers them. No clock bounds the call.
  pub async fn ground(&self, account: &str) -> Result<Vec<PathBuf>, ApiError> {
    let url = format!("{}/accounts/{account}/ground", self.address);
    let sent = |bearer: &str| self.client.get(&url).bearer_auth(bearer).send();
    let unreached = |why: reqwest::Error| unanswered(&format!("the receiver did not answer: {why}"));
    let key = outgoing::key(&self.data_root);
    let mut answer = sent(key.as_deref().unwrap_or(&self.token)).await.map_err(unreached)?;
    if key.is_some() && outgoing::refused(answer.status()) {
      outgoing::say_refused(&self.address);
      answer = sent(&self.token).await.map_err(unreached)?;
    }
    let status = answer.status();
    if !status.is_success() {
      return Err(unanswered(&format!("the ground route answered {status}")));
    }
    let answered: Value = answer
      .json()
      .await
      .map_err(|why| unanswered(&format!("the ground route answered a body that did not read: {why}")))?;
    let folders = answered
      .get("folders")
      .and_then(Value::as_array)
      .ok_or_else(|| unanswered("the ground route answered no folders"))?;
    Ok(folders.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
  }
}

fn unanswered(why: &str) -> ApiError {
  ApiError::of(
    "access-unchecked",
    format!("The account's own ground could not be read from the receiver: {why}."),
  )
}
