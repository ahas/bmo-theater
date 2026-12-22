//! The theater tool (`docs/api.md`, 「The tool」): what the tool host hands a call and what it answers
//! (bmo-pocket's `docs/mcp-host.md`, 「A call」), and each entry as one or a few calls of theater routes, made under
//! the tool host's key (the data root's `env/identity/agency.token`), else with the service token the deployment
//! writes into `env/theater.env`, and, as the Owner-Key, the account the receiver answers the turn acts as
//! (`ground`).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod entries;
pub mod ground;

/// The protocol version every manifest and every handed object names.
pub const PROTOCOL: u32 = 1;

/// The entries this executable answers, as its manifest declares them.
pub const ENTRIES: [&str; 12] = [
  "theater_titles",
  "theater_show",
  "theater_file",
  "theater_work_rename",
  "theater_work_move",
  "theater_work_delete",
  "theater_playlist_remove",
  "theater_subtitle_add",
  "theater_playlist_make",
  "theater_playlist_add",
  "theater_progress",
  "theater_burn",
];

/// The data root handed in the record's variables.
pub const DATA_ROOT_VARIABLE: &str = "BMO_DATA_DIR";
/// The env file under the data root the service's address and token are read from.
pub const ENV_FILE: &str = "env/theater.env";
/// The tool host's key under the data root, one for every agency process.
pub const IDENTITY_FILE: &str = "env/identity/agency.token";

/// One session's record, as much of it as the tool reads. The record's account is not among them: whom a
/// call acts for, and which folders are its own, is the receiver's answer for the turn the call names
/// (`ground`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
  #[serde(default)]
  pub variables: BTreeMap<String, String>,
  #[serde(default)]
  pub labels: Labels,
}

/// The session's labels, as much of them as the tool reads.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Labels {
  /// The folder of the place the session runs in, whose `run.json` names the current run's variables.
  #[serde(default)]
  pub place: Option<PathBuf>,
}

/// One call handed by the host.
#[derive(Clone, Debug, Deserialize)]
pub struct Handed {
  pub protocol: u32,
  #[serde(default)]
  pub entry: String,
  #[serde(default)]
  pub arguments: Value,
  #[serde(default)]
  pub session: Session,
}

/// The host's tool result.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Answer {
  pub content: Vec<Value>,
  #[serde(rename = "isError")]
  pub is_error: bool,
  #[serde(rename = "structuredContent", skip_serializing_if = "Option::is_none")]
  pub structured: Option<Value>,
}

impl Answer {
  /// Lines a person reads, and the value a program reads beside them.
  pub fn reading(lines: Vec<String>, structured: Value) -> Self {
    let text = if lines.is_empty() { "Nothing stands there.".to_owned() } else { lines.join("\n") };
    Self {
      content: vec![json!({ "type": "text", "text": text })],
      is_error: false,
      structured: Some(structured),
    }
  }

  /// A failure saying why in English.
  pub fn refusal(why: impl Into<String>) -> Self {
    Self {
      content: vec![json!({ "type": "text", "text": why.into() })],
      is_error: true,
      structured: None,
    }
  }

  /// The text the answer carries.
  pub fn text(&self) -> String {
    self
      .content
      .iter()
      .filter_map(|piece| piece["text"].as_str())
      .collect::<Vec<_>>()
      .join("\n")
  }
}

/// The theater service as the tool reaches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
  pub url: String,
  pub token: String,
  /// The tool host's key, sent ahead of the token where the deployment made one.
  pub key: Option<String>,
}

/// The service as one call reaches it: acting as the account the receiver answered.
struct Reach<'a> {
  service: &'a Service,
  account: &'a str,
}

/// The data root: the record's, else this process's, else the deployment's conventional one under the home; an
/// error where none is named and no home stands.
pub fn data_root(session: &Session) -> Result<PathBuf, String> {
  session
    .variables
    .get(DATA_ROOT_VARIABLE)
    .map(PathBuf::from)
    .or_else(|| std::env::var(DATA_ROOT_VARIABLE).ok().map(PathBuf::from))
    .or_else(|| {
      std::env::var("HOME")
        .ok()
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join(".local/share/bmo/data"))
    })
    .ok_or_else(|| {
      format!("no data root is named: set {DATA_ROOT_VARIABLE}, or HOME for the conventional one")
    })
}

/// An env file's variables; none where it does not stand, an error naming the file where it stands and does not
/// read.
pub(crate) fn env_file(path: &Path) -> Result<BTreeMap<String, String>, String> {
  if !path.exists() {
    return Ok(BTreeMap::new());
  }
  dotenvy::from_path_iter(path)
    .and_then(|lines| lines.collect())
    .map_err(|why| format!("{} could not be read: {why}", path.display()))
}

/// The tool host's key, where the call's data root holds one.
pub(crate) fn tool_key(session: &Session) -> Option<String> {
  let root = data_root(session).ok()?;
  std::fs::read_to_string(root.join(IDENTITY_FILE))
    .ok()
    .map(|key| key.trim().to_owned())
    .filter(|key| !key.is_empty())
}

/// `request` sent under the tool host's key where one stands, and under `token` where none does or the key is
/// refused.
pub(crate) async fn under_key(
  request: reqwest::RequestBuilder,
  key: Option<&str>,
  token: &str,
) -> reqwest::Result<reqwest::Response> {
  if let Some(key) = key
    && let Some(keyed) = request.try_clone()
  {
    let response = keyed.bearer_auth(key).send().await?;
    if !matches!(response.status().as_u16(), 401 | 403) {
      return Ok(response);
    }
  }
  request.bearer_auth(token).send().await
}

/// The service: `THEATER_ADDRESS` and `THEATER_TOKEN` of the call's environment, else of the data root's
/// `env/theater.env`.
pub fn service(session: &Session) -> Result<Service, String> {
  let file = env_file(&data_root(session)?.join(ENV_FILE))?;
  let variable = |name: &str| {
    std::env::var(name)
      .ok()
      .or_else(|| file.get(name).cloned())
      .map(|value| value.trim().to_owned())
      .filter(|value| !value.is_empty())
  };
  match (variable("THEATER_ADDRESS"), variable("THEATER_TOKEN")) {
    (Some(url), Some(token)) => Ok(Service {
      url: url.trim_end_matches('/').to_owned(),
      token,
      key: tool_key(session),
    }),
    _ => Err(format!(
      "the theater's address or token is set nowhere: no THEATER_ADDRESS and THEATER_TOKEN in {ENV_FILE}"
    )),
  }
}

/// The last part of a full name, `<namespace>/<name>`.
pub fn entry_name(entry: &str) -> &str {
  entry.rsplit('/').next().unwrap_or(entry)
}

/// One call of a route: its answer as JSON, or the service's refusal in words.
async fn call(
  reach: &Reach<'_>,
  method: reqwest::Method,
  path: &str,
  query: &[(&str, String)],
  body: Option<&Value>,
) -> Result<Value, String> {
  // The road is the base's: the service's socket where one answers beside the port of its address
  // on this machine, the address itself everywhere else. Built per call, so a service that stands
  // again under a new socket is reached by it on the next call.
  let service = reach.service;
  let mut request = bmo_app_transport::apply(reqwest::Client::builder().no_proxy(), &service.url)
    .build()
    .map_err(|why| format!("no HTTP client: {why}"))?
    .request(method, format!("{}{path}", service.url))
    .header("Owner-Key", reach.account)
    .query(query);
  if let Some(body) = body {
    request = request.json(body);
  }
  let response = under_key(request, service.key.as_deref(), &service.token)
    .await
    .map_err(|why| format!("the theater could not be reached: {why}"))?;
  let status = response.status();
  let text = response
    .text()
    .await
    .map_err(|why| format!("the theater's answer could not be read: {why}"))?;
  if !status.is_success() {
    let said: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let code = said["code"].as_str().unwrap_or("error");
    let error = said["error"].as_str().unwrap_or(text.as_str());
    return Err(format!("{error} ({code})"));
  }
  if text.trim().is_empty() {
    return Ok(Value::Null);
  }
  serde_json::from_str(&text).map_err(|why| format!("the theater's answer does not read: {why}"))
}

/// One answer for every entry: run against the service.
pub async fn answer(handed: &Handed, service: &Service) -> Answer {
  match answered(handed, service).await {
    Ok(answer) => answer,
    Err(why) => Answer::refusal(why),
  }
}

async fn answered(handed: &Handed, service: &Service) -> Result<Answer, String> {
  // Whom the call acts for is asked before anything else, so no route is reached for nobody (`ground`).
  let acting = ground::Acting::of(&handed.session).await?;
  let service = &Reach {
    service,
    account: &acting.account,
  };

  let arguments = &handed.arguments;
  match entry_name(&handed.entry) {
    "theater_titles" => entries::titles(service, arguments).await,
    "theater_show" => entries::show(service, arguments).await,
    "theater_file" => entries::file(service, &acting, arguments).await,
    "theater_work_rename" => entries::work_rename(service, arguments).await,
    "theater_work_move" => entries::work_move(service, arguments).await,
    "theater_work_delete" => entries::work_delete(service, arguments).await,
    "theater_playlist_remove" => entries::playlist_remove(service, arguments).await,
    "theater_subtitle_add" => entries::subtitle_add(service, &acting, arguments).await,
    "theater_playlist_make" => entries::playlist_make(service, arguments).await,
    "theater_playlist_add" => entries::playlist_add(service, arguments).await,
    "theater_progress" => entries::progress(service, arguments).await,
    "theater_burn" => entries::burn(service, arguments).await,
    other => Err(format!("the theater tool answers no entry {other}")),
  }
}

/// The one call this process was handed, answered on standard output.
pub async fn run() -> std::process::ExitCode {
  let mut text = String::new();
  let handed: Result<Handed, String> = std::io::stdin()
    .lock()
    .read_to_string(&mut text)
    .map_err(|why| format!("the call could not be read: {why}"))
    .and_then(|_| serde_json::from_str(&text).map_err(|why| format!("the call does not read: {why}")));
  let answer = match handed {
    Ok(handed) if handed.protocol != PROTOCOL => {
      Answer::refusal(format!("protocol {} is not spoken", handed.protocol))
    }
    Ok(handed) => match service(&handed.session) {
      Ok(service) => answer(&handed, &service).await,
      Err(why) => Answer::refusal(why),
    },
    Err(why) => Answer::refusal(why),
  };
  let text = serde_json::to_string(&answer).unwrap_or_default();
  match std::io::stdout().lock().write_all(text.as_bytes()) {
    Ok(()) => std::process::ExitCode::SUCCESS,
    Err(why) => {
      eprintln!("the answer could not be written: {why}");
      std::process::ExitCode::FAILURE
    }
  }
}
