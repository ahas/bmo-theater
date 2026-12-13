//! The agency as the theater reaches it (`docs/api.md`, 「Calls the theater makes」): a person's own ground, the
//! folders on this machine that are theirs — their home and the work folder of every agent they own. A library
//! is registered only inside it (`docs/api.md`, 「Libraries」).

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::env_file;
use crate::error::ApiError;
use crate::outgoing;
use crate::settings;

/// The env file under the data root the theater's install writes the agency's road into, and its variables.
pub const ENV_FILE: &str = "env/theater-agency.env";
const ADDRESS_VARIABLE: &str = "AGENCY_ADDRESS";
const TOKEN_VARIABLE: &str = "AGENCY_TOKEN";

/// The agency's control road.
#[derive(Clone, Debug)]
pub struct Agency {
  address: String,
  token: String,
  client: Option<reqwest::Client>,
  /// Where the unit's own key stands.
  data_root: PathBuf,
}

impl Agency {
  /// The agency as the settings' `[agency]` names it, else as the env file under the data root does: an install
  /// made before the theater asked the agency gains the file, never a table in its settings file.
  pub fn new(named: &settings::Agency, data_root: &Path) -> Result<Self, String> {
    let file = env_file::read(&data_root.join(ENV_FILE))?;
    let either = |set: &str, variable: &str| {
      Some(set.trim().to_owned())
        .filter(|value| !value.is_empty())
        .or_else(|| file.get(variable).map(|value| value.trim().to_owned()))
        .unwrap_or_default()
    };
    let address = either(&named.address, ADDRESS_VARIABLE).trim_end_matches('/').to_owned();
    let token = either(&named.token, TOKEN_VARIABLE);
    let client = if address.is_empty() || token.is_empty() {
      None
    } else {
      Some(
        bmo_app_transport::apply(reqwest::Client::builder(), &address)
          .build()
          .map_err(|why| format!("the road to the agency {address} does not build: {why}"))?,
      )
    };
    Ok(Self {
      address,
      token,
      client,
      data_root: data_root.to_path_buf(),
    })
  }

  /// The folders that are the account's own ground, as the agency answers them. No clock bounds the call.
  pub async fn ground(&self, account: &str) -> Result<Vec<PathBuf>, ApiError> {
    let client = self.client.as_ref().ok_or_else(|| unanswered("no agency is named in the settings"))?;
    let url = format!("{}/person-ground/{account}", self.address);
    let sent = |bearer: &str| client.get(&url).bearer_auth(bearer).send();
    let unreached = |why: reqwest::Error| unanswered(&format!("the agency did not answer: {why}"));
    let key = outgoing::key(&self.data_root);
    let mut answer = sent(key.as_deref().unwrap_or(&self.token)).await.map_err(unreached)?;
    if key.is_some() && outgoing::refused(answer.status()) {
      outgoing::say_refused(&self.address);
      answer = sent(&self.token).await.map_err(unreached)?;
    }
    let status = answer.status();
    if !status.is_success() {
      return Err(unanswered(&format!("/person-ground answered {status}")));
    }
    let answered: Value = answer
      .json()
      .await
      .map_err(|why| unanswered(&format!("/person-ground answered a body that did not read: {why}")))?;
    let folders = answered
      .get("folders")
      .and_then(Value::as_array)
      .ok_or_else(|| unanswered("/person-ground answered no folders"))?;
    Ok(folders.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
  }
}

fn unanswered(why: &str) -> ApiError {
  ApiError::of(
    "access-unchecked",
    format!("The account's own ground could not be read from the agency: {why}."),
  )
}
