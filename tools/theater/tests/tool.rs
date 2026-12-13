//! The tool's manifest and its entries, each called against a stand-in theater service that records what it was
//! asked.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path as Route, RawQuery, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::any;
use serde_json::{Value, json};
use theater_tool::{DATA_ROOT_VARIABLE, ENTRIES, Handed, Service, Session, answer, episode_line};

const DIR: &str = env!("CARGO_MANIFEST_DIR");
/// The folder the stand-in receiver answers as the turn's own, holding the files the filing entries name.
const FILES: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/tool-files");
const VIDEO: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/tool-files/intro.mp4");
const SUBTITLE: &str = concat!(env!("CARGO_TARGET_TMPDIR"), "/tool-files/a.srt");
/// The account the stand-in receiver answers the turn acts as.
const ACCOUNT: &str = "41";

/// One request the stand-in was asked: method, path, query, its Owner-Key and its body.
type Asked = (String, String, String, String, Value);

#[derive(Clone, Default)]
struct Stand {
  asked: Arc<Mutex<Vec<Asked>>>,
  /// The `Authorization` of every request, those refused included.
  bearers: Arc<Mutex<Vec<String>>>,
  address: String,
}

impl Stand {
  /// One call, as the tool host hands it inside a turn whose receiver is this stand-in.
  fn handed(&self, entry: &str, arguments: Value) -> Handed {
    Handed {
      protocol: 1,
      kind: "call".into(),
      entry: format!("bmo/{entry}"),
      arguments,
      session: Session {
        variables: [
          (DATA_ROOT_VARIABLE, "/no-data-root-for-this-call"),
          ("RECEIVER_ADDRESS", self.address.as_str()),
          ("RECEIVER_TOKEN", "a-token"),
          ("BMO_TURN_AGENT", "agent-a"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect(),
      },
    }
  }
}

fn title(id: i64, name: &str) -> Value {
  json!({ "id": id, "name": name, "kind": "clip", "realm": "mine", "episodeCount": 1, "description": "" })
}

fn episode(id: i64) -> Value {
  json!({ "id": id, "name": "Clip", "season": null, "number": null, "durationMs": 61_000, "label": "",
    "available": true, "position": null })
}

async fn answer_for(
  State(stand): State<Stand>,
  method: Method,
  headers: HeaderMap,
  Route(rest): Route<String>,
  RawQuery(query): RawQuery,
  body: Bytes,
) -> Response {
  let bearer = headers.get("authorization").and_then(|value| value.to_str().ok()).unwrap_or_default();
  stand.bearers.lock().unwrap().push(bearer.to_owned());
  if bearer == "Bearer unknown-key" {
    return (StatusCode::UNAUTHORIZED, Json(json!({ "code": "unauthorized", "error": "no" })))
      .into_response();
  }
  // The receiver's answer for the turn: whom it acts as, and its own folder.
  if rest == "acting-account" {
    return Json(json!({ "account": ACCOUNT, "folders": [FILES] })).into_response();
  }
  let query = query.unwrap_or_default();
  let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
  let key = headers.get("owner-key").and_then(|value| value.to_str().ok()).unwrap_or("").to_owned();
  stand.asked.lock().unwrap().push((
    method.to_string(),
    format!("/{rest}"),
    query.clone(),
    key,
    body.clone(),
  ));
  let parts: Vec<&str> = rest.split('/').collect();
  match (method.as_str(), parts.as_slice()) {
    ("GET", ["titles"]) => {
      let items = if query.contains("q=Reports") { vec![title(7, "Reports")] } else { Vec::new() };
      Json(json!({ "items": items, "more": false })).into_response()
    }
    ("POST", ["titles"]) => {
      (StatusCode::CREATED, Json(title(9, body["name"].as_str().unwrap_or("")))).into_response()
    }
    ("GET", ["titles", id]) => Json(title(id.parse().unwrap(), "Reports")).into_response(),
    ("GET", ["titles", _, "episodes"]) => {
      Json(json!({ "items": [episode(3)], "more": false })).into_response()
    }
    ("POST", ["titles", _, "episodes"]) => (StatusCode::CREATED, Json(episode(3))).into_response(),
    ("POST", ["shares"]) => (
      StatusCode::CREATED,
      Json(json!({ "token": "t", "url": "https://console.test/theater/share/t" })),
    )
      .into_response(),
    ("GET", ["episodes", id]) => Json(episode(id.parse().unwrap())).into_response(),
    ("PATCH", ["episodes", "2"]) | ("DELETE", ["episodes", "2"]) => (
      StatusCode::FORBIDDEN,
      Json(json!({
        "code": "forbidden",
        "error": "Only its owner or creator changes this episode.",
      })),
    )
      .into_response(),
    ("PATCH", ["episodes", id]) => {
      let mut episode = episode(id.parse().unwrap());
      for key in ["name", "label", "titleId"] {
        if let Some(value) = body.get(key) {
          episode[key] = value.clone();
        }
      }
      Json(episode).into_response()
    }
    ("DELETE", ["episodes", _]) => StatusCode::NO_CONTENT.into_response(),
    ("GET", ["playlists", id]) => Json(json!({
      "id": id.parse::<i64>().unwrap(),
      "name": "Run",
      "realm": "mine",
      "episodeIds": [3],
      "durationMs": 61_000,
    }))
    .into_response(),
    ("PATCH", ["playlists", id]) => Json(json!({
      "id": id.parse::<i64>().unwrap(),
      "name": "Run",
      "realm": "mine",
      "episodeIds": body["episodeIds"].clone(),
      "durationMs": 61_000,
    }))
    .into_response(),
    ("GET", ["episodes", _, "subtitles"]) => Json(
      json!({ "items": [{ "id": 4, "language": "en", "format": "srt", "cueCount": 2 }], "more": false }),
    )
    .into_response(),
    ("POST", ["episodes", _, "subtitles"]) => {
      (StatusCode::CREATED, Json(json!({ "id": 4, "language": "en", "cueCount": 2 }))).into_response()
    }
    ("POST", ["episodes", _, "burns"]) => {
      (StatusCode::CREATED, Json(json!({ "id": 5, "state": "running" }))).into_response()
    }
    ("POST", ["playlists"]) | ("POST", ["playlists", _, "items"]) => (
      StatusCode::CREATED,
      Json(json!({ "id": 6, "name": "Run", "realm": "mine", "episodeIds": [3], "durationMs": 61_000 })),
    )
      .into_response(),
    ("GET", [_, _, "progress"]) => Json(json!({
      "items": [{ "episodeId": 3, "durationMs": 61_000, "seconds": 61.0, "done": true },
                { "episodeId": 8, "durationMs": 61_000, "seconds": 12.0, "done": false }],
      "doneCount": 1, "next": 8, "nextSeconds": 12.0,
    }))
    .into_response(),
    _ => (StatusCode::NOT_FOUND, Json(json!({ "code": "no-route", "error": "No route." }))).into_response(),
  }
}

/// The stand-in theater service and receiver at one address of the test's own, with the files a filing names.
async fn stand() -> (Stand, Service) {
  std::fs::create_dir_all(FILES).unwrap();
  std::fs::write(VIDEO, "a video").unwrap();
  std::fs::write(SUBTITLE, "1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap();
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = format!("http://{}", listener.local_addr().unwrap());
  let stand = Stand {
    address: address.clone(),
    ..Stand::default()
  };
  let app = Router::new().route("/{*rest}", any(answer_for)).with_state(stand.clone());
  tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
  let service = Service {
    url: address,
    token: "token".into(),
    key: None,
  };
  (stand, service)
}

fn stands(path: &str) -> String {
  std::fs::canonicalize(path).unwrap().to_string_lossy().into_owned()
}

#[test]
fn the_manifest_declares_every_entry_this_executable_answers() {
  let manifest: toml::Table = std::fs::read_to_string(format!("{DIR}/tool.toml")).unwrap().parse().unwrap();
  let entries: Vec<&str> = manifest["entry"]
    .as_array()
    .unwrap()
    .iter()
    .map(|entry| entry["name"].as_str().unwrap())
    .collect();
  assert_eq!(entries, ENTRIES);
  for entry in manifest["entry"].as_array().unwrap() {
    let input = entry["input"].as_str().unwrap();
    let schema: Value =
      serde_json::from_str(&std::fs::read_to_string(format!("{DIR}/{input}")).unwrap()).unwrap();
    assert_eq!(schema["type"], "object", "{input}");
    assert_eq!(entry["capabilities"].as_array().unwrap()[0].as_str(), Some("room.tools"));
  }
}

#[tokio::test]
async fn filing_finds_or_makes_the_title_and_answers_a_link() {
  let (stand, service) = stand().await;
  let filed = answer(
    &stand.handed("theater_file", json!({ "path": VIDEO, "title": "Reports", "share": true })),
    &service,
  )
  .await;
  assert!(!filed.is_error, "{}", filed.text());
  assert!(filed.text().contains("https://console.test/theater/share/t"), "{}", filed.text());
  let made =
    answer(&stand.handed("theater_file", json!({ "path": VIDEO, "title": "Fresh" })), &service).await;
  assert!(!made.is_error, "{}", made.text());
  let asked = stand.asked.lock().unwrap().clone();
  let routes: Vec<String> = asked.iter().map(|(method, path, ..)| format!("{method} {path}")).collect();
  assert_eq!(
    routes,
    [
      "GET /titles",
      "POST /titles/7/episodes",
      "POST /shares",
      "GET /titles",
      "POST /titles",
      "POST /titles/9/episodes"
    ]
  );
  assert!(
    asked.iter().all(|(.., key, _)| key == ACCOUNT),
    "every call names the account the receiver answered"
  );
  assert_eq!(asked[1].4, json!({ "path": stands(VIDEO) }));
  assert_eq!(asked[4].4, json!({ "realm": "mine", "name": "Fresh", "kind": "clip" }));
}

#[tokio::test]
async fn every_other_entry_calls_its_route() {
  let (stand, service) = stand().await;
  let calls = [
    ("theater_titles", json!({ "realm": "organization", "query": "Rep" }), "GET /titles"),
    ("theater_show", json!({ "titleId": 7 }), "GET /titles/7/episodes"),
    ("theater_show", json!({ "episodeId": 3 }), "GET /episodes/3/subtitles"),
    (
      "theater_subtitle_add",
      json!({ "episodeId": 3, "path": SUBTITLE, "language": "en" }),
      "POST /episodes/3/subtitles",
    ),
    ("theater_playlist_make", json!({ "name": "Run", "episodeIds": [3] }), "POST /playlists"),
    (
      "theater_playlist_add",
      json!({ "playlistId": 6, "episodeIds": [3], "at": 0 }),
      "POST /playlists/6/items",
    ),
    ("theater_progress", json!({ "playlistId": 6 }), "GET /playlists/6/progress"),
    ("theater_progress", json!({ "titleId": 7 }), "GET /titles/7/progress"),
    ("theater_burn", json!({ "episodeId": 3, "subtitleId": 4 }), "POST /episodes/3/burns"),
  ];
  for (entry, arguments, route) in calls {
    let answered = answer(&stand.handed(entry, arguments), &service).await;
    assert!(!answered.is_error, "{entry}: {}", answered.text());
    let last = stand.asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!(format!("{} {}", last.0, last.1), route, "{entry}");
  }
  let progress = answer(&stand.handed("theater_progress", json!({ "playlistId": 6 })), &service).await;
  assert!(progress.text().contains("Next: episode 8, from 0:12."), "{}", progress.text());
  let asked = stand.asked.lock().unwrap().clone();
  assert!(
    asked[0].2.contains("realm=organization") && asked[0].2.contains("q=Rep"),
    "{}",
    asked[0].2
  );
  let refused = answer(&stand.handed("theater_progress", json!({})), &service).await;
  assert!(refused.is_error);
  let unknown = answer(&stand.handed("theater_nothing", json!({})), &service).await;
  assert!(unknown.is_error);
}

#[tokio::test]
async fn a_work_is_renamed_moved_and_deleted() {
  let (stand, service) = stand().await;
  let renamed = answer(
    &stand.handed(
      "theater_work_rename",
      json!({ "episodeId": 3, "name": "Introduction", "label": "rev.4" }),
    ),
    &service,
  )
  .await;
  assert!(!renamed.is_error, "{}", renamed.text());
  assert!(renamed.text().contains("Introduction"), "{}", renamed.text());
  let moved =
    answer(&stand.handed("theater_work_move", json!({ "episodeId": 3, "titleId": 7 })), &service).await;
  assert!(!moved.is_error, "{}", moved.text());
  assert_eq!(moved.structured.as_ref().unwrap()["titleId"], 7);
  let added =
    answer(&stand.handed("theater_work_move", json!({ "episodeId": 3, "playlistId": 6 })), &service).await;
  assert!(!added.is_error, "{}", added.text());
  let removed = answer(
    &stand.handed("theater_playlist_remove", json!({ "playlistId": 6, "episodeId": 3 })),
    &service,
  )
  .await;
  assert!(!removed.is_error, "{}", removed.text());
  let deleted = answer(&stand.handed("theater_work_delete", json!({ "episodeId": 3 })), &service).await;
  assert!(!deleted.is_error, "{}", deleted.text());
  assert_eq!(deleted.structured.as_ref().unwrap(), &json!({ "id": 3 }));

  let asked = stand.asked.lock().unwrap().clone();
  let routes: Vec<String> = asked.iter().map(|(method, path, ..)| format!("{method} {path}")).collect();
  assert_eq!(
    routes,
    [
      "PATCH /episodes/3",
      "PATCH /episodes/3",
      "POST /playlists/6/items",
      "GET /playlists/6",
      "PATCH /playlists/6",
      "DELETE /episodes/3"
    ]
  );
  assert_eq!(asked[0].4, json!({ "name": "Introduction", "label": "rev.4" }));
  assert_eq!(asked[1].4, json!({ "titleId": 7 }));
  assert_eq!(asked[2].4, json!({ "episodeIds": [3] }));
  assert_eq!(asked[4].4, json!({ "episodeIds": [] }));

  let nowhere = answer(&stand.handed("theater_work_move", json!({ "episodeId": 3 })), &service).await;
  assert!(nowhere.is_error);
  let missing = answer(
    &stand.handed("theater_playlist_remove", json!({ "playlistId": 6, "episodeId": 9 })),
    &service,
  )
  .await;
  assert!(missing.is_error);
  let wrong_place = answer(
    &stand.handed("theater_playlist_remove", json!({ "playlistId": 6, "episodeId": 9, "at": 0 })),
    &service,
  )
  .await;
  assert!(wrong_place.is_error);
}

#[tokio::test]
async fn a_refused_caller_hears_the_service_sentence() {
  let (stand, service) = stand().await;
  for (entry, arguments) in [
    ("theater_work_rename", json!({ "episodeId": 2, "name": "Taken" })),
    ("theater_work_delete", json!({ "episodeId": 2 })),
  ] {
    let refused = answer(&stand.handed(entry, arguments), &service).await;
    assert!(refused.is_error, "{entry}");
    assert!(
      refused.text().contains("Only its owner or creator changes this episode."),
      "{entry}: {}",
      refused.text()
    );
  }
}

#[test]
fn an_episode_reads_as_one_line() {
  let line =
    episode_line(&json!({ "id": 3, "season": 6, "number": 35, "name": "Finale", "durationMs": 661_000,
    "label": "", "available": true, "position": { "seconds": 30.0, "done": false } }));
  assert_eq!(line, "episode 3 · S06E35 Finale · 11:01 · watched to 0:30");
}

#[test]
fn a_service_env_file_that_stands_and_does_not_read_is_refused_naming_the_file() {
  let root =
    std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tool-env-{}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  std::fs::create_dir_all(root.join("env")).unwrap();
  std::fs::write(root.join("env/theater.env"), "THEATER_ADDRESS=http://x\n(not a line\n").unwrap();
  let session = Session {
    variables: [(DATA_ROOT_VARIABLE.to_owned(), root.to_string_lossy().into_owned())].into(),
  };
  let refused = theater_tool::service(&session).unwrap_err();
  assert!(refused.contains("theater.env") && refused.contains("could not be read"), "{refused}");
  let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_call_goes_under_the_tool_hosts_key_first_and_under_the_token_where_it_is_refused() {
  for (name, key) in [("kept", "agency-key"), ("refused", "unknown-key")] {
    let (stand, mut service) = stand().await;
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tool-key-{name}"));
    std::fs::create_dir_all(root.join("env/identity")).unwrap();
    std::fs::write(root.join(theater_tool::IDENTITY_FILE), format!("{key}\n")).unwrap();
    service.key = Some(key.to_owned());
    let mut handed = stand.handed("theater_titles", json!({}));
    handed
      .session
      .variables
      .insert(DATA_ROOT_VARIABLE.to_owned(), root.to_string_lossy().into_owned());

    let answer = answer(&handed, &service).await;

    assert!(!answer.is_error, "{}", answer.text());
    // The receiver is asked first, then the theater.
    let sent: &[&str] = if name == "kept" {
      &["agency-key", "agency-key"]
    } else {
      &["unknown-key", "a-token", "unknown-key", "token"]
    };
    let sent: Vec<String> = sent.iter().map(|bearer| format!("Bearer {bearer}")).collect();
    assert_eq!(*stand.bearers.lock().unwrap(), sent, "{name}");
  }
}

#[test]
fn the_tool_hosts_key_is_read_from_the_data_root_where_one_stands() {
  let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("tool-key-read");
  let _ = std::fs::remove_dir_all(&root);
  std::fs::create_dir_all(root.join("env/identity")).unwrap();
  std::fs::write(
    root.join("env/theater.env"),
    "THEATER_ADDRESS=http://127.0.0.1:1\nTHEATER_TOKEN=secret\n",
  )
  .unwrap();
  let session = Session {
    variables: [(DATA_ROOT_VARIABLE.to_owned(), root.to_string_lossy().into_owned())].into(),
  };

  assert_eq!(theater_tool::service(&session).expect("the service is found").key, None);
  std::fs::write(root.join(theater_tool::IDENTITY_FILE), "agency-key\n").unwrap();
  assert_eq!(
    theater_tool::service(&session).expect("the service is found").key.as_deref(),
    Some("agency-key")
  );
}
