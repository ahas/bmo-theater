//! The agency as the theater reaches it (`docs/api.md`, 「Calls the theater makes」): a person's own ground, the
//! folders on this machine that are theirs — their home and the work folder of every agent they own. A library
//! is registered only inside it (`docs/api.md`, 「Libraries」).

use std::path::PathBuf;

use serde_json::Value;

use crate::error::ApiError;
use crate::settings;

/// The agency's control road.
#[derive(Clone, Debug)]
pub struct Agency {
  address: String,
  token: String,
  client: Option<reqwest::Client>,
}

impl Agency {
  pub fn new(named: &settings::Agency) -> Self {
    let address = named.address.trim().trim_end_matches('/').to_owned();
    let token = named.token.trim().to_owned();
    let client = (!address.is_empty() && !token.is_empty())
      .then(|| bmo_app_transport::apply(reqwest::Client::builder(), &address).build().ok())
      .flatten();
    Self {
      address,
      token,
      client,
    }
  }

  /// The folders that are the account's own ground, as the agency answers them. No clock bounds the call.
  pub async fn ground(&self, account: &str) -> Result<Vec<PathBuf>, ApiError> {
    let client = self.client.as_ref().ok_or_else(|| unanswered("no agency is named in the settings"))?;
    let url = format!("{}/person-ground/{account}", self.address);
    let answer = client
      .get(&url)
      .bearer_auth(&self.token)
      .send()
      .await
      .map_err(|why| unanswered(&format!("the agency did not answer: {why}")))?;
    let status = answer.status();
    if !status.is_success() {
      return Err(unanswered(&format!("/person-ground answered {status}")));
    }
    let answered: Value = answer.json().await.unwrap_or(Value::Null);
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
