//! What the unit declares to the account service: its own `relations.toml` read, the lines held to the unit's own
//! namespace and to the subjects a declaration may name, the declaration made under its key, asked again while the
//! account service fails and given up where it refuses (`docs/api.md`, 「Who calls」).

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Json;
use axum::routing::put;
use bmo_theater::declared::{declare, lines};
use bmo_theater::settings::Settings;
use serde_json::{Value, json};

use crate::support::{keep_key, scratch};

#[test]
fn every_line_stands_in_the_units_own_namespace_with_a_subject_a_declaration_may_name() {
  let lines = lines().expect("relations.toml reads");

  assert!(!lines.is_empty());

  for line in &lines {
    // What it asks on another's object the account service judges (bmo-app-sdk's docs/attach.md).
    if !line.object.starts_with("theater/") {
      assert_eq!(line.subject, "service:theater", "{}", line.object);
      continue;
    }
    let (namespace, rest) = line.object.split_once('/').expect("an object is <namespace>/<kind>:<id>");
    let (_, id) = rest.split_once(':').expect("an object is <namespace>/<kind>:<id>");
    let subject = line.subject.as_str();
    let service = subject.strip_prefix("service:").is_some_and(|name| !name.is_empty());

    assert_eq!(namespace, "theater", "{}", line.object);
    assert!(!line.why.trim().is_empty(), "{} has no why", line.object);
    assert!(service || ["public:anyone", "user:*", "system:root"].contains(&subject), "{subject}");

    if id == "*" {
      assert!(
        ["viewer", "editor", "member", "act_for"].contains(&line.relation.as_str()),
        "{}",
        line.object
      );
    }
    if line.relation == "act_for" {
      assert!(service && line.object == "theater/user:*", "{subject} {}", line.object);
    }
  }
}

/// Each declaration's bearer, `Caller-Key` and body.
type Declared = Arc<Mutex<Vec<(String, String, Value)>>>;

/// An account service answering each declaration with the next of `statuses`, and 200 past them.
async fn accounts(statuses: Vec<u16>) -> (String, Declared) {
  #[derive(Clone)]
  struct Accounts {
    statuses: Arc<Mutex<std::vec::IntoIter<u16>>>,
    declared: Declared,
  }
  async fn take(
    State(accounts): State<Accounts>,
    headers: HeaderMap,
    Json(body): Json<Value>,
  ) -> (StatusCode, Json<Value>) {
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or_default();
    accounts.declared.lock().unwrap().push((
      header("authorization").to_owned(),
      header("caller-key").to_owned(),
      body,
    ));
    let status = accounts.statuses.lock().unwrap().next().unwrap_or(200);
    (StatusCode::from_u16(status).unwrap(), Json(json!({})))
  }
  let declared = Declared::default();
  let state = Accounts {
    statuses: Arc::new(Mutex::new(statuses.into_iter())),
    declared: declared.clone(),
  };
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = format!("http://{}", listener.local_addr().unwrap());
  let router = Router::new().route("/relations/designed", put(take)).with_state(state);
  tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
  (address, declared)
}

/// The settings of a data root at `folder` whose web env file names the account service at `address`.
fn settings(folder: &Path, address: &str) -> Settings {
  std::fs::create_dir_all(folder.join("env")).unwrap();
  std::fs::write(folder.join("env/web.env"), format!("WEB_ADDRESS={address}\nWEB_TOKEN=web-token\n"))
    .unwrap();
  let mut settings = Settings::read(folder, Some(Default::default())).unwrap();
  settings.server.data_root = folder.to_path_buf();
  settings
}

#[tokio::test]
async fn the_unit_declares_its_lines_under_its_key_asking_again_while_the_account_service_fails() {
  let folder = scratch();
  let (address, declared) = accounts(vec![503, 500]).await;
  let settings = settings(&folder, &address);
  keep_key(&folder, "theater", "key-theater");

  declare(&settings, Duration::ZERO).await.expect("the third ask is taken");

  let calls = declared.lock().unwrap().clone();
  assert_eq!(calls.len(), 3);
  assert_eq!((calls[2].0.as_str(), calls[2].1.as_str()), ("Bearer web-token", "key-theater"));
  assert_eq!(calls[2].2["relations"].as_array().map(Vec::len), Some(lines().unwrap().len()));
  let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test]
async fn a_refused_declaration_and_a_unit_with_no_key_ask_no_further() {
  let folder = scratch();
  let (address, declared) = accounts(vec![400]).await;
  let settings = settings(&folder, &address);

  assert!(declare(&settings, Duration::ZERO).await.is_err_and(|why| why.contains("key")));
  assert!(declared.lock().unwrap().is_empty());

  keep_key(&folder, "theater", "key-theater");

  assert!(declare(&settings, Duration::ZERO).await.is_err_and(|why| why.contains("400")));
  assert_eq!(declared.lock().unwrap().len(), 1);
  let _ = std::fs::remove_dir_all(folder);
}
