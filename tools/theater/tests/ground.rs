//! Whom a call acts for and reaches on this machine, and how the video or subtitle file its `path` names is
//! opened (`docs/api.md`, 「The tool」): the account and the folders the receiver answers as the account's own,
//! and the one sentence for a path beyond that ground, answered before the service is asked.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Path as Route, State};
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use serde_json::{Value, json};
use theater_tool::ground::{Ground, OUTSIDE, UNKNOWN};
use theater_tool::{DATA_ROOT_VARIABLE, Handed, Service, Session, answer};

const ACCOUNT: &str = "60";
const AGENT: &str = "agent-a";
const OWN: &str = "what the account filed";
const PRIVATE: &str = "what the owner filed";

/// One call the stand-in theater service kept: its method, its route and the body it was sent.
type Asked = (String, String, Value);
/// What the stand-in service kept, shared with the test that reads it.
type Calls = Arc<Mutex<Vec<Asked>>>;
/// Every path the stand-in receiver was asked for, with its query.
type Asks = Arc<Mutex<Vec<String>>>;

/// One account's own folder with a file of its own, and a folder of somebody else's with a file of its
/// own.
struct Scratch {
  /// The folder answered as this account's own. It is not named `home` so that a word climbing out of it and
  /// back in, which one test needs, does not read as a home path (PERSONAL-DATA.md).
  own: PathBuf,
  root: PathBuf,
}

impl Scratch {
  /// A folder of the test's own, made fresh so a run leaves nothing for the next.
  fn new(name: &str) -> Self {
    let made = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ground-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&made);
    std::fs::create_dir_all(made.join("own")).unwrap();
    std::fs::create_dir_all(made.join("owner")).unwrap();
    std::fs::write(made.join("own/clip.mp4"), OWN).unwrap();
    std::fs::write(made.join("owner/secret.mp4"), PRIVATE).unwrap();

    Self {
      own: made.join("own").canonicalize().unwrap(),
      root: made.canonicalize().unwrap(),
    }
  }

  fn mine(&self) -> PathBuf {
    self.own.join("clip.mp4")
  }

  fn private(&self) -> PathBuf {
    self.root.join("owner/secret.mp4")
  }

  /// The standing of a call that reaches this account's own folder and nothing else.
  fn own(&self) -> Ground {
    Ground::own(vec![self.own.clone()])
  }

  /// The answer that receiver gives this turn: its account, and its own folder as the only one of its own.
  fn answer(&self) -> Value {
    json!({
      "supervisor": AGENT,
      "account": ACCOUNT,
      "administrator": false,
      "folders": [word(&self.own)],
    })
  }
}

fn word(path: &Path) -> String {
  path.to_string_lossy().into_owned()
}

/// The receiver standing at an address of the test's own, answering one acting-account body and keeping every
/// path it was asked for.
async fn receiver(answer: Value) -> (String, Asks) {
  #[derive(Clone)]
  struct Held {
    answer: Value,
    asked: Arc<Mutex<Vec<String>>>,
  }

  let asked: Asks = Arc::new(Mutex::new(Vec::new()));
  let held = Held {
    answer,
    asked: asked.clone(),
  };
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = format!("http://{}", listener.local_addr().unwrap());

  tokio::spawn(async move {
    axum::serve(
      listener,
      Router::new()
        .route(
          "/acting-account",
          get(|State(held): State<Held>, uri: Uri| async move {
            let asked_for = uri.path_and_query().map(|one| one.as_str().to_owned()).unwrap_or_default();

            held.asked.lock().unwrap().push(asked_for);

            Json(held.answer.clone())
          }),
        )
        .with_state(held),
    )
    .await
    .unwrap();
  });

  (address, asked)
}

/// The theater service keeping every call it is asked for, answering a filed work or subtitle for each.
async fn service() -> (String, Calls) {
  #[derive(Clone)]
  struct Filed(Calls);

  let asked: Calls = Arc::new(Mutex::new(Vec::new()));
  let held = Filed(asked.clone());
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = format!("http://{}", listener.local_addr().unwrap());

  async fn kept(
    State(held): State<Filed>,
    method: Method,
    Route(rest): Route<String>,
    body: Bytes,
  ) -> Response {
    let read: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);

    held.0.lock().unwrap().push((method.to_string(), format!("/{rest}"), read));

    // A title is answered as the route names it, so a filing goes under the title the call asked for.
    let answered = match (method.as_str(), rest.strip_prefix("titles/")) {
      ("GET", Some(id)) if !id.contains('/') => {
        json!({ "id": id.parse::<i64>().unwrap_or(3), "name": "Reports", "episodeCount": 1 })
      }
      _ => json!({ "id": 3, "name": "Clip", "cueCount": 2 }),
    };

    (StatusCode::CREATED, Json(answered)).into_response()
  }

  tokio::spawn(async move {
    axum::serve(listener, Router::new().route("/{*rest}", any(kept)).with_state(held))
      .await
      .unwrap();
  });

  (address, asked)
}

/// The record of a turn, naming the receiver at `address` in its own variables so nothing of a running
/// deployment is reached and no process environment is touched.
fn record(address: &str) -> Session {
  Session {
    variables: BTreeMap::from([
      (DATA_ROOT_VARIABLE.to_owned(), "/no-data-root-for-this-call".to_owned()),
      ("RECEIVER_ADDRESS".to_owned(), address.to_owned()),
      ("RECEIVER_TOKEN".to_owned(), "a-token".to_owned()),
      ("BMO_RUN_AGENT".to_owned(), AGENT.to_owned()),
    ]),
    ..Session::default()
  }
}

/// One call, as the tool host hands it.
fn call(entry: &str, arguments: Value, session: Session) -> Handed {
  Handed {
    protocol: 1,
    entry: format!("bmo/{entry}"),
    arguments,
    session,
  }
}

fn service_at(address: &str) -> Service {
  Service {
    url: address.to_owned(),
    token: "token".into(),
    key: None,
  }
}

fn asked_of(calls: &Calls) -> Vec<Asked> {
  calls.lock().unwrap().clone()
}

#[test]
fn a_file_of_somebody_else_is_refused_without_saying_whether_it_stands() {
  let scratch = Scratch::new("outside");
  let ground = scratch.own();
  let link = scratch.own.join("looks-mine.mp4");

  std::os::unix::fs::symlink(scratch.private(), &link).unwrap();

  let named = [
    word(&scratch.private()),
    word(&scratch.root.join("owner/absent.mp4")),
    "/nowhere/at/all.mp4".to_owned(),
    word(&link),
    format!("{}/../../owner/secret.mp4", scratch.own.display()),
  ];

  let beyond = format!("{OUTSIDE}. It may stand in: {}.", scratch.own.display());

  for path in named {
    assert_eq!(ground.handed(&path).expect_err("nothing beyond the ground is filed"), beyond, "{path}");
  }

  assert_eq!(std::fs::read(scratch.private()).unwrap(), PRIVATE.as_bytes(), "nothing of it was read");
}

#[test]
fn a_file_of_the_callers_own_ground_is_handed_as_the_place_it_stands() {
  let scratch = Scratch::new("own");
  let ground = scratch.own();
  let stands = word(&scratch.mine());

  assert_eq!(stands, ground.handed(&word(&scratch.mine())).unwrap());
  assert_eq!(stands, ground.handed(&format!("{}/./clip.mp4", scratch.own.display())).unwrap());
  assert_eq!(
    stands,
    ground.handed(&format!("{}/../own/clip.mp4", scratch.own.display())).unwrap(),
    "a word that climbs back into the same folder is the same place"
  );

  // A folder, and a file simply missing inside the caller's own folder, are the machine's own business: answered
  // by what failed, not by the sentence that hides whether a file stands.
  for named in [word(&scratch.own), word(&scratch.own.join("absent.mp4"))] {
    let refused = ground.handed(&named).expect_err("neither is a file to file");

    assert!(!refused.starts_with(OUTSIDE), "{refused}");
  }
}

#[test]
fn the_answer_says_whom_the_call_reaches() {
  let scratch = Scratch::new("standing");

  // No standing of its own is read here: an answer that names the account a platform administrator and holds
  // no folders is no ground, and the call is refused rather than reaching the machine.
  let administrator = Ground::standing(&json!({ "account": 1, "administrator": true }), AGENT)
    .expect_err("an answer naming no folder is no ground, whatever standing it names");

  assert!(administrator.starts_with(UNKNOWN), "{administrator}");

  let own = Ground::standing(&scratch.answer(), AGENT).expect("a turn's folders are its own");

  assert_eq!(word(&scratch.mine()), own.handed(&word(&scratch.own.join("clip.mp4"))).unwrap());
  let beyond = own.handed(&word(&scratch.private())).expect_err("the owner's file is beyond them");

  assert!(beyond.starts_with(OUTSIDE), "{beyond}");

  let empty = Ground::standing(&json!({ "account": ACCOUNT, "folders": [] }), AGENT)
    .expect_err("no folder is no ground");

  assert!(empty.starts_with(UNKNOWN) && empty.contains("no folder"), "{empty}");
}

#[tokio::test]
async fn a_filing_of_the_turns_own_folder_reaches_the_service_at_the_place_it_stands() {
  let scratch = Scratch::new("entry-own");
  let (address, asked) = receiver(scratch.answer()).await;
  let (theater, calls) = service().await;

  let filed = answer(
    &call(
      "theater_file",
      json!({ "path": word(&scratch.own.join("./clip.mp4")), "titleId": 7 }),
      record(&address),
    ),
    &service_at(&theater),
  )
  .await;

  assert!(!filed.is_error, "{}", filed.text());
  assert_eq!(
    *asked.lock().unwrap(),
    [format!("/acting-account?supervisor={AGENT}")],
    "the ground is asked once, for the turn's supervisor"
  );
  assert_eq!(
    asked_of(&calls),
    vec![
      ("GET".to_owned(), "/titles/7".to_owned(), Value::Null),
      (
        "POST".to_owned(),
        "/titles/7/episodes".to_owned(),
        json!({ "path": word(&scratch.mine()) })
      ),
    ],
    "the service is handed the place the judged file stands at, and nothing was asked before the ground was read"
  );
}

#[tokio::test]
async fn a_filing_of_a_file_of_somebody_else_is_refused_before_the_service_is_asked() {
  let scratch = Scratch::new("entry-outside");
  let (address, _) = receiver(scratch.answer()).await;
  let (theater, calls) = service().await;

  let refused = answer(
    &call(
      "theater_file",
      json!({ "path": word(&scratch.private()), "title": "Fresh" }),
      record(&address),
    ),
    &service_at(&theater),
  )
  .await;

  assert!(refused.is_error, "a file beyond the answered folders is refused");
  assert_eq!(
    refused.text().matches(OUTSIDE).count(),
    1,
    "the refusal says the one sentence and nothing of the file: {}",
    refused.text()
  );
  assert!(asked_of(&calls).is_empty(), "the service was never told of the path, nor a title made");

  // The subtitle entry is judged by the same opening.
  let refused = answer(
    &call(
      "theater_subtitle_add",
      json!({ "episodeId": 3, "path": word(&scratch.private()) }),
      record(&address),
    ),
    &service_at(&theater),
  )
  .await;

  assert!(refused.text().starts_with(OUTSIDE), "{}", refused.text());
  assert!(asked_of(&calls).is_empty(), "nothing was filed for a refusal");
  assert_eq!(std::fs::read(scratch.private()).unwrap(), PRIVATE.as_bytes(), "nothing of it was read");
}

#[tokio::test]
async fn a_ground_that_cannot_be_read_files_nothing() {
  let scratch = Scratch::new("entry-unknown");
  let (address, _) = receiver(json!({ "account": ACCOUNT, "folders": [] })).await;
  let (theater, calls) = service().await;

  let refused = answer(
    &call("theater_file", json!({ "path": word(&scratch.mine()), "titleId": 7 }), record(&address)),
    &service_at(&theater),
  )
  .await;

  assert!(refused.is_error, "a ground that cannot be read files nothing");
  assert!(refused.text().starts_with(UNKNOWN), "{}", refused.text());
  assert!(asked_of(&calls).is_empty(), "nothing was asked of the service");
}

#[tokio::test]
async fn a_turn_that_names_no_supervisor_files_nothing() {
  let scratch = Scratch::new("entry-unturned");
  let (address, asked) = receiver(scratch.answer()).await;
  let (theater, calls) = service().await;
  let mut session = record(&address);

  // Named empty rather than left out, so the supervisor of the turn running the tests is not read instead.
  session.variables.insert("BMO_RUN_AGENT".to_owned(), String::new());

  let refused = answer(
    &call("theater_file", json!({ "path": word(&scratch.mine()), "titleId": 7 }), session),
    &service_at(&theater),
  )
  .await;

  assert!(refused.text().starts_with(UNKNOWN), "{}", refused.text());
  assert!(
    asked.lock().unwrap().is_empty(),
    "nothing is asked of the receiver without a supervisor"
  );
  assert!(asked_of(&calls).is_empty(), "nothing was filed");
}

#[tokio::test]
async fn the_run_of_the_record_s_place_names_the_supervisor() {
  let scratch = Scratch::new("entry-placed");
  let (address, asked) = receiver(scratch.answer()).await;
  let (theater, _) = service().await;
  let mut variables = record(&address).variables;
  variables.remove("BMO_RUN_AGENT");
  let handed: Handed = serde_json::from_value(json!({
    "protocol": 1,
    "entry": "bmo/theater_titles",
    "session": { "variables": variables, "labels": { "place": scratch.root, "unit": 12 } },
  }))
  .unwrap();
  let run = json!({ "env": { "BMO_RUN_AGENT": "agent-placed" } });
  std::fs::write(scratch.root.join("run.json"), run.to_string()).unwrap();

  let found = answer(&handed, &service_at(&theater)).await;

  assert!(!found.is_error, "{}", found.text());
  assert_eq!(*asked.lock().unwrap(), ["/acting-account?supervisor=agent-placed"]);

  let run = json!({ "person": true, "env": { "BMO_RUN_AGENT": "agent-placed" } });
  std::fs::write(scratch.root.join("run.json"), run.to_string()).unwrap();
  let mut person = handed.clone();
  // Named blank, so the supervisor of the run running the tests is not read instead.
  person.session.variables.insert("BMO_RUN_AGENT".to_owned(), String::new());

  let refused = answer(&person, &service_at(&theater)).await;

  assert!(refused.text().starts_with(UNKNOWN), "{}", refused.text());
}

#[tokio::test]
async fn an_entry_that_names_no_path_acts_as_the_answered_account_without_folders() {
  let (address, asked) = receiver(json!({ "account": ACCOUNT, "folders": [] })).await;
  let (theater, calls) = service().await;

  let found = answer(
    &call("theater_titles", json!({ "query": "Rep" }), record(&address)),
    &service_at(&theater),
  )
  .await;

  assert!(!found.is_error, "{}", found.text());
  assert_eq!(
    *asked.lock().unwrap(),
    [format!("/acting-account?supervisor={AGENT}")],
    "whom the call acts for is asked even where no file is named"
  );
  assert_eq!(asked_of(&calls).len(), 1, "the entry made its own call");
}

#[tokio::test]
async fn an_answer_naming_no_account_asks_nothing_of_the_service() {
  let scratch = Scratch::new("entry-nobody");
  let (address, _) = receiver(json!({ "folders": [word(&scratch.own)] })).await;
  let (theater, calls) = service().await;

  let refused = answer(
    &call("theater_titles", json!({ "query": "Rep" }), record(&address)),
    &service_at(&theater),
  )
  .await;

  assert!(refused.text().starts_with(UNKNOWN), "{}", refused.text());
  assert!(asked_of(&calls).is_empty(), "nothing is asked for nobody");
}
