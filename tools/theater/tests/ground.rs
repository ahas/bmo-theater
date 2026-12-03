//! Whom a filing call reaches on this machine, and how the video or subtitle file its `path` names is opened
//! (`docs/api.md`, 「The tool」): the folders the receiver answers as the account's own, the machine whole for the
//! hand that keeps it, and the one sentence for a path beyond that ground, answered before the service is asked.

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

/// The record of a turn of a supervisor of `account`, naming the receiver at `address` in its own variables so
/// nothing of a running deployment is reached and no process environment is touched.
fn record(address: &str, account: Option<&str>) -> Session {
  let variables = BTreeMap::from([
    (DATA_ROOT_VARIABLE.to_owned(), "/no-data-root-for-this-call".to_owned()),
    ("RECEIVER_ADDRESS".to_owned(), address.to_owned()),
    ("RECEIVER_TOKEN".to_owned(), "a-token".to_owned()),
    ("BMO_TURN_AGENT".to_owned(), AGENT.to_owned()),
  ]);

  Session {
    variables,
    owner_account: account.map(str::to_owned),
  }
}

/// One call, as the tool host hands it.
fn call(entry: &str, arguments: Value, session: Session) -> Handed {
  Handed {
    protocol: 1,
    kind: "call".into(),
    entry: format!("bmo/{entry}"),
    arguments,
    session,
  }
}

fn service_at(address: &str) -> Service {
  Service {
    url: address.to_owned(),
    token: "token".into(),
    account: Some("1".into()),
  }
}

fn asked_of(calls: &Calls) -> Vec<Asked> {
  calls.lock().unwrap().clone()
}

/// What the filing entry last asked the service to file: a title is found or made first, so the filing is the
/// last call an answer makes.
fn filing(calls: &Calls) -> Value {
  asked_of(calls).last().expect("the entry called the service").2.clone()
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

  for path in named {
    assert_eq!(ground.handed(&path).expect_err("nothing beyond the ground is filed"), OUTSIDE, "{path}");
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
fn a_hand_keeping_the_machine_whole_hands_the_path_as_it_was_named() {
  let scratch = Scratch::new("machine");
  let ground = Ground::whole_machine();

  // Nothing is opened here for such a hand: the service reads the file with its own reach, so the words are
  // handed on as they came, as they were before this rule stood.
  assert_eq!("/nowhere/at/all.mp4", ground.handed("/nowhere/at/all.mp4").unwrap());
  assert_eq!(word(&scratch.private()), ground.handed(&word(&scratch.private())).unwrap());
}

#[test]
fn the_answer_says_whom_the_call_reaches() {
  let scratch = Scratch::new("standing");

  let administrator = Ground::standing(&json!({ "account": 1, "administrator": true }), AGENT)
    .expect("an administrator's turn keeps the machine");

  assert_eq!("/any/place/at/all", administrator.handed("/any/place/at/all").unwrap());

  let own = Ground::standing(&scratch.answer(), AGENT).expect("a turn's folders are its own");

  assert_eq!(word(&scratch.mine()), own.handed(&word(&scratch.own.join("clip.mp4"))).unwrap());
  assert_eq!(
    own.handed(&word(&scratch.private())).expect_err("the owner's file is beyond them"),
    OUTSIDE
  );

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
      record(&address, Some(ACCOUNT)),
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
      record(&address, Some(ACCOUNT)),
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
      record(&address, Some(ACCOUNT)),
    ),
    &service_at(&theater),
  )
  .await;

  assert_eq!(refused.text(), OUTSIDE, "{}", refused.text());
  assert!(asked_of(&calls).is_empty(), "nothing was filed for a refusal");
  assert_eq!(std::fs::read(scratch.private()).unwrap(), PRIVATE.as_bytes(), "nothing of it was read");
}

#[tokio::test]
async fn a_filing_by_a_hand_acting_for_no_owner_asks_nothing_of_any_receiver() {
  let scratch = Scratch::new("entry-nobody");
  let (address, asked) = receiver(scratch.answer()).await;
  let (theater, calls) = service().await;

  let filed = answer(
    &call(
      "theater_file",
      json!({ "path": word(&scratch.private()), "titleId": 7 }),
      record(&address, None),
    ),
    &service_at(&theater),
  )
  .await;

  assert!(!filed.is_error, "a person's own step files the file it names: {}", filed.text());
  assert!(asked.lock().unwrap().is_empty(), "the machine whole asks nothing of the receiver");
  assert_eq!(
    filing(&calls),
    json!({ "path": word(&scratch.private()) }),
    "the path went as it was named"
  );
}

#[tokio::test]
async fn a_ground_that_cannot_be_read_files_nothing() {
  let scratch = Scratch::new("entry-unknown");
  let (address, _) = receiver(json!({ "account": ACCOUNT, "folders": [] })).await;
  let (theater, calls) = service().await;

  let refused = answer(
    &call(
      "theater_file",
      json!({ "path": word(&scratch.mine()), "titleId": 7 }),
      record(&address, Some(ACCOUNT)),
    ),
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
  let mut session = record(&address, Some(ACCOUNT));

  session.variables.remove("BMO_TURN_AGENT");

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
async fn a_run_the_job_runner_holds_keeps_the_machine_whole() {
  let scratch = Scratch::new("entry-job");
  let (address, asked) = receiver(scratch.answer()).await;
  let (theater, calls) = service().await;
  let mut session = record(&address, Some(ACCOUNT));

  session.variables.insert("BMO_TASK_LOCKED".to_owned(), "1".to_owned());

  let filed = answer(
    &call("theater_file", json!({ "path": word(&scratch.private()), "titleId": 7 }), session),
    &service_at(&theater),
  )
  .await;

  assert!(!filed.is_error, "a job's run is the deployment's own hand: {}", filed.text());
  assert!(asked.lock().unwrap().is_empty(), "a job's run asks nothing of the receiver");
  assert_eq!(filing(&calls), json!({ "path": word(&scratch.private()) }));
}

#[tokio::test]
async fn an_entry_that_names_no_path_asks_nothing_of_any_receiver() {
  let (address, asked) = receiver(json!({ "account": ACCOUNT, "folders": [] })).await;
  let (theater, calls) = service().await;

  let found = answer(
    &call("theater_titles", json!({ "query": "Rep" }), record(&address, Some(ACCOUNT))),
    &service_at(&theater),
  )
  .await;

  assert!(!found.is_error, "{}", found.text());
  assert!(asked.lock().unwrap().is_empty(), "an entry naming no file reaches no receiver");
  assert_eq!(asked_of(&calls).len(), 1, "the entry made its own call");
}
