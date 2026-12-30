//! The theater's calls of other units under its own key (`docs/api.md`, 「Calls the theater makes」): the key beside
//! the token at the account service and as the bearer at the receiver, each call refused with it made once more under the
//! token, and the token alone where the theater has no key.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::any;
use bmo_theater::receiver::Receiver;
use bmo_theater::relations::{AccountService, Relations, Tuple, VIEWER};
use bmo_theater::settings;
use serde_json::json;

use crate::support::{keep_key, scratch};

const KEY: &str = "key-theater";

/// How one call was sent: its bearer and its `Caller-Key`.
type Sent = (String, String);

#[derive(Clone, Default)]
struct Stand {
  heard: Arc<Mutex<Vec<Sent>>>,
  refuses_key: Arc<Mutex<bool>>,
}

async fn answered(State(stand): State<Stand>, request: Request) -> Response {
  let header = |name: &str| {
    request
      .headers()
      .get(name)
      .and_then(|value| value.to_str().ok())
      .unwrap_or_default()
      .to_owned()
  };
  let sent = (header("authorization").trim_start_matches("Bearer ").to_owned(), header("caller-key"));
  let keyed = sent.0 == KEY || sent.1 == KEY;
  stand.heard.lock().unwrap().push(sent);
  if keyed && *stand.refuses_key.lock().unwrap() {
    return StatusCode::FORBIDDEN.into_response();
  }
  Json(json!({ "allowed": true, "folders": [] })).into_response()
}

#[tokio::test]
async fn every_call_goes_under_the_key_first_and_once_more_under_the_token_where_it_is_refused() {
  let stand = Stand::default();
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = format!("http://{}", listener.local_addr().unwrap());
  let router = Router::new().route("/{*rest}", any(answered)).with_state(stand.clone());
  tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
  let folder = scratch();
  let accounts = Relations::new(AccountService {
    address: address.clone(),
    token: "web-token".into(),
  })
  .unwrap()
  .keyed(folder.clone());
  let named = settings::Receiver {
    address,
    token: "receiver-token".into(),
  };
  let receiver = Receiver::new(&named, &folder).unwrap();
  let tuple = Tuple {
    subject: "user:2".into(),
    relation: VIEWER,
    object: "theater/title:1".into(),
  };
  let taken = || std::mem::take(&mut *stand.heard.lock().unwrap());
  let sent = |bearer: &str, key: &str| (bearer.to_owned(), key.to_owned());

  accounts.check(&tuple).await.unwrap();
  receiver.ground("2").await.unwrap();
  assert_eq!(taken(), [sent("web-token", ""), sent("receiver-token", "")], "with no key");

  keep_key(&folder, "theater", KEY);
  accounts.check(&tuple).await.unwrap();
  accounts.write(&tuple).await.unwrap();
  receiver.ground("2").await.unwrap();
  assert_eq!(taken(), [sent("web-token", KEY), sent("web-token", KEY), sent(KEY, "")]);

  *stand.refuses_key.lock().unwrap() = true;
  accounts.check(&tuple).await.unwrap();
  receiver.ground("2").await.unwrap();
  assert_eq!(
    taken(),
    [sent("web-token", KEY), sent("web-token", ""), sent(KEY, ""), sent("receiver-token", "")],
    "refused"
  );
  let _ = std::fs::remove_dir_all(folder);
}
