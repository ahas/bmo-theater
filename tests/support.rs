//! What the tests share: a database of each test's own on the test server, the service started over it in this
//! process with a file root of its own, calls of its routes, rows seeded straight into its tables, stand-ins of
//! the account service (the relations the service writes and checks) and of the agency (a person's own ground),
//! and videos made with ffmpeg where it is installed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::extract::{Path as Route, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bmo_theater::settings::Settings;
use reqwest::Method;
use serde_json::{Value, json};
use sqlx::postgres::{PgConnectOptions, PgConnection};
use sqlx::{Connection, Executor, PgPool};
use tokio::sync::oneshot;

/// The service token.
pub const TOKEN: &str = "service-token";
/// The console's credential.
pub const CONSOLE: &str = "console-token";
/// Two accounts the tests act for; a third is any other key a test names.
pub const MEMBER_A: &str = "2";
pub const MEMBER_B: &str = "3";
/// The company both members stand in.
pub const COMPANY: i64 = 1;
/// The bearer the account service's and the agency's stand-ins take.
const STAND_IN_TOKEN: &str = "stand-in-token";

static COUNT: AtomicU64 = AtomicU64::new(0);

/// The console bundle's project, from the repository's root.
const CLIENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/client");

/// bmo-ui's release file the console bundle vendors, as its package manifest names it.
pub fn vendored_release() -> PathBuf {
  let manifest: Value =
    serde_json::from_slice(&std::fs::read(Path::new(CLIENT).join("package.json")).unwrap()).unwrap();
  let taken = manifest["devDependencies"]["bmo-ui"].as_str().expect("the client takes bmo-ui");
  Path::new(CLIENT).join(taken.strip_prefix("file:").expect("bmo-ui is taken as a file"))
}

/// The layer the vendored release names, as its own layer file in the packed file holds it: the layer a bundle
/// built on it names.
pub fn release_layer() -> &'static str {
  static LAYER: OnceLock<String> = OnceLock::new();
  LAYER.get_or_init(|| {
    let read = Command::new("tar")
      .arg("-xzOf")
      .arg(vendored_release())
      .arg("package/shared/layer.json")
      .output()
      .expect("tar runs");
    assert!(read.status.success(), "{}", String::from_utf8_lossy(&read.stderr));
    let file: Value = serde_json::from_slice(&read.stdout).unwrap();
    file["layer"].as_str().expect("the layer file names the layer").to_owned()
  })
}

/// The test server: the one the run names, and the testbed's own test server where it names none. Panics where
/// neither is there.
pub fn test_address() -> String {
  if let Ok(named) = std::env::var("BMO_TEST_POSTGRES")
    && !named.is_empty()
  {
    return named;
  }

  let directory = std::env::home_dir()
    .expect("a home directory")
    .join(".local/state/bmo-test-postgres/socket");
  let socket = directory.join(".s.PGSQL.5432");

  assert!(
    socket.exists(),
    "no test PostgreSQL server: {} is missing. Running the tests through bmo-testbed stands the server up, \
     or BMO_TEST_POSTGRES names another one.",
    socket.display()
  );

  format!("postgres:///bmo_test?host={}", directory.display())
}

/// The test server's address with another database in place of its own.
pub fn address_of(database: &str) -> String {
  let address = test_address();
  let (head, query) = match address.split_once('?') {
    Some((head, query)) => (head.to_owned(), format!("?{query}")),
    None => (address.clone(), String::new()),
  };
  let base = match head.strip_prefix("postgres://").or_else(|| head.strip_prefix("postgresql://")) {
    Some(rest) => match rest.split_once('/') {
      Some((authority, _)) => format!("postgres://{authority}"),
      None => format!("postgres://{rest}"),
    },
    None => head,
  };
  format!("{base}/{database}{query}")
}

async fn admin() -> PgConnection {
  let options = PgConnectOptions::from_str(&address_of("postgres")).expect("the server's address reads");
  PgConnection::connect_with(&options).await.expect("the test server answers")
}

/// An empty database of the test's own, named and reached by its pool; `dropped` takes it away.
pub async fn blank() -> (String, PgPool) {
  let database = format!("bmo_rs_copy_{}_{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
  let mut admin = admin().await;
  admin
    .execute(format!("DROP DATABASE IF EXISTS \"{database}\" WITH (FORCE)").as_str())
    .await
    .unwrap();
  admin
    .execute(format!("CREATE DATABASE \"{database}\" TEMPLATE template0 ENCODING 'UTF8'").as_str())
    .await
    .unwrap();
  admin.close().await.unwrap();
  let pool = PgPool::connect(&address_of(&database)).await.unwrap();
  (database, pool)
}

/// A database `blank` made, its pool closed and the database dropped.
pub async fn dropped(database: &str, pool: PgPool) {
  pool.close().await;
  let mut admin = admin().await;
  admin
    .execute(format!("DROP DATABASE IF EXISTS \"{database}\" WITH (FORCE)").as_str())
    .await
    .unwrap();
  admin.close().await.unwrap();
}

/// A fresh folder of the test's own.
pub fn scratch() -> PathBuf {
  let folder = std::env::temp_dir().join(format!(
    "bmo-theater-test-{}-{}",
    std::process::id(),
    COUNT.fetch_add(1, Ordering::Relaxed)
  ));
  let _ = std::fs::remove_dir_all(&folder);
  std::fs::create_dir_all(&folder).unwrap();
  folder
}

/// A unit's key written under the data root `folder`, as the install's `identity` step leaves it.
pub fn keep_key(folder: &Path, namespace: &str, key: &str) {
  let identity = folder.join("env/identity");
  std::fs::create_dir_all(&identity).unwrap();
  std::fs::write(identity.join(format!("{namespace}.token")), format!("{key}\n")).unwrap();
}

/// Whether ffmpeg and ffprobe run here.
pub fn ffmpeg_here() -> bool {
  ["ffmpeg", "ffprobe"].iter().all(|command| {
    Command::new(command)
      .arg("-version")
      .output()
      .is_ok_and(|output| output.status.success())
  })
}

/// A one-second test video with sound, written by ffmpeg.
pub fn make_video(path: &Path) {
  if let Some(folder) = path.parent() {
    std::fs::create_dir_all(folder).unwrap();
  }
  let output = Command::new("ffmpeg")
    .args([
      "-nostdin",
      "-v",
      "error",
      "-f",
      "lavfi",
      "-i",
      "testsrc=duration=1:size=160x120:rate=10",
    ])
    .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
    .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", "-y"])
    .arg(path)
    .output()
    .expect("ffmpeg runs");
  assert!(
    output.status.success(),
    "ffmpeg made no video: {}",
    String::from_utf8_lossy(&output.stderr)
  );
}

/// The units' keys the stand-in knows, each naming its unit. `acting` holds `act_for` and no line of its own.
pub const KEY_WEB: &str = "key-web";
pub const KEY_AGENCY: &str = "key-agency";
pub const KEY_PROJECT: &str = "key-project";
pub const KEY_TESTBED: &str = "key-testbed";
pub const KEY_ACTING: &str = "key-acting";
/// A unit the account service knows and the theater's design names in no line.
pub const KEY_OTHER: &str = "key-other";

fn unit_of(key: &str) -> Option<&'static str> {
  [KEY_WEB, KEY_AGENCY, KEY_PROJECT, KEY_TESTBED, KEY_ACTING, KEY_OTHER]
    .into_iter()
    .find(|known| *known == key)
    .and_then(|known| known.strip_prefix("key-"))
}

/// Whether the unit's `relations.toml` gives `subject` `relation` on `object`, a kind's line covering its objects.
fn designed(subject: &str, relation: &str, object: &str) -> bool {
  let acting = subject == "service:acting" && relation == "act_for" && object.starts_with("theater/user:");
  acting
    || bmo_theater::declared::lines().unwrap().iter().any(|line| {
      (line.subject == subject
        || (line.subject == "user:*" && subject.starts_with("user:"))
        || (line.subject == "service:*" && subject.starts_with("service:") && relation != "act_for"))
        && Directory::granting(relation)
          .iter()
          .chain([&relation])
          .any(|granted| *granted == line.relation)
        && (line.object == object
          || line
            .object
            .strip_suffix(":*")
            .is_some_and(|kind| object.starts_with(&format!("{kind}:"))))
    })
}

/// One relation the stand-in holds: subject, relation, object.
pub type Held = (String, String, String);

/// The account service and the agency as the service reaches them, standing in this process: the relations the
/// service writes, the web unit's unions over them (`editor` is held by an editor or the owner, `viewer` by
/// those or a viewer, each by a unit's relation for the people of that unit too, and every relation by a
/// superuser), the company each account stands in, and each account's own ground.
#[derive(Clone, Default)]
pub struct Directory {
  held: Arc<Mutex<BTreeSet<Held>>>,
  companies: Arc<Mutex<BTreeMap<String, i64>>>,
  /// The end each relation written with one carries, by its object.
  ends: Arc<Mutex<BTreeMap<String, i64>>>,
  superusers: Arc<Mutex<BTreeSet<String>>>,
  grounds: Arc<Mutex<BTreeMap<String, Vec<PathBuf>>>>,
  /// The subjects it holds no user or unit for, whose writes it answers 404.
  absent: Arc<Mutex<BTreeSet<String>>>,
  /// Whether the account service answers 503 to every call, as one that is down.
  down: Arc<AtomicBool>,
  /// Whether the agency answers 503, as one that is down.
  agency_down: Arc<AtomicBool>,
  /// Whether the checks and the agency answer 200 with a body that is no JSON.
  garbled: Arc<AtomicBool>,
}

impl Directory {
  /// The relations that grant `relation`.
  fn granting(relation: &str) -> &'static [&'static str] {
    match relation {
      "viewer" => &["viewer", "editor", "owner"],
      "editor" => &["editor", "owner"],
      "owner" => &["owner"],
      _ => &[],
    }
  }

  /// Whether `subject` holds `relation` on `object`.
  pub fn holds(&self, subject: &str, relation: &str, object: &str) -> bool {
    let account = subject.strip_prefix("user:").unwrap_or_default();
    if self.superusers.lock().unwrap().contains(account) {
      return true;
    }
    let company = self.companies.lock().unwrap().get(account).map(|id| format!("unit:{id}"));
    let held = self.held.lock().unwrap();
    Self::granting(relation).iter().any(|granted| {
      std::iter::once(subject.to_owned())
        .chain(company.clone())
        .any(|who| held.contains(&(who, (*granted).to_owned(), object.to_owned())))
    })
  }

  /// Every relation written on `object`.
  pub fn on(&self, object: &str) -> Vec<(String, String)> {
    self
      .held
      .lock()
      .unwrap()
      .iter()
      .filter(|(_, _, on)| on == object)
      .map(|(subject, relation, _)| (subject.clone(), relation.clone()))
      .collect()
  }

  /// A relation written straight into the stand-in, as another hand of the account service writes one.
  pub fn grant(&self, subject: &str, relation: &str, object: &str) {
    self
      .held
      .lock()
      .unwrap()
      .insert((subject.to_owned(), relation.to_owned(), object.to_owned()));
  }

  /// A relation taken away, as another hand of the account service takes one.
  pub fn revoke(&self, object: &str) {
    self.held.lock().unwrap().retain(|(_, _, on)| on != object);
  }

  /// The end the relation on `object` was written with.
  pub fn ends_of(&self, object: &str) -> Option<i64> {
    self.ends.lock().unwrap().get(object).copied()
  }

  /// The account placed in a company.
  pub fn place(&self, account: &str, company: i64) {
    self.companies.lock().unwrap().insert(account.to_owned(), company);
  }

  /// The account made one that holds every relation, as the platform's superuser does.
  pub fn crown(&self, account: &str) {
    self.superusers.lock().unwrap().insert(account.to_owned());
  }

  /// The folders the agency answers as the account's own ground.
  pub fn ground(&self, account: &str, folders: Vec<PathBuf>) {
    self.grounds.lock().unwrap().insert(account.to_owned(), folders);
  }

  /// The account one the account service holds no user for.
  pub fn forget(&self, account: &str) {
    self.absent.lock().unwrap().insert(format!("user:{account}"));
  }

  /// The agency down, or answering again.
  pub fn set_agency_down(&self, down: bool) {
    self.agency_down.store(down, Ordering::SeqCst);
  }

  /// The checks and the agency answering a body that reads as no JSON, or answering well again.
  pub fn set_garbled(&self, garbled: bool) {
    self.garbled.store(garbled, Ordering::SeqCst);
  }

  /// The account service down, or answering again.
  pub fn set_down(&self, down: bool) {
    self.down.store(down, Ordering::SeqCst);
  }

  fn refused(&self, headers: &HeaderMap) -> Option<Response> {
    let bearer = headers
      .get("authorization")
      .and_then(|value| value.to_str().ok())
      .and_then(|value| value.strip_prefix("Bearer "));
    if bearer != Some(STAND_IN_TOKEN) {
      return Some(StatusCode::UNAUTHORIZED.into_response());
    }
    self
      .down
      .load(Ordering::SeqCst)
      .then(|| StatusCode::SERVICE_UNAVAILABLE.into_response())
  }

  fn tuple(body: &Value) -> Held {
    let word = |name: &str| body[name].as_str().unwrap_or_default().to_owned();
    (word("subject"), word("relation"), word("object"))
  }

  /// Both stand-ins at one address of the test's own.
  async fn serve(&self) -> String {
    async fn check(
      State(directory): State<Directory>,
      headers: HeaderMap,
      Json(body): Json<Value>,
    ) -> Response {
      if let Some(refused) = directory.refused(&headers) {
        return refused;
      }
      if directory.garbled.load(Ordering::SeqCst) {
        return "not json".into_response();
      }
      let (subject, relation, object) = Directory::tuple(&body);
      Json(json!({ "allowed": directory.holds(&subject, &relation, &object) })).into_response()
    }
    async fn checks(
      State(directory): State<Directory>,
      headers: HeaderMap,
      Json(body): Json<Value>,
    ) -> Response {
      if let Some(refused) = directory.refused(&headers) {
        return refused;
      }
      if directory.garbled.load(Ordering::SeqCst) {
        return "not json".into_response();
      }
      let allowed: Vec<bool> = body["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|each| {
          let (subject, relation, object) = Directory::tuple(each);
          directory.holds(&subject, &relation, &object)
        })
        .collect();
      Json(json!({ "allowed": allowed })).into_response()
    }
    async fn write(
      State(directory): State<Directory>,
      headers: HeaderMap,
      Json(body): Json<Value>,
    ) -> Response {
      if let Some(refused) = directory.refused(&headers) {
        return refused;
      }
      let tuple = Directory::tuple(&body);
      if directory.absent.lock().unwrap().contains(&tuple.0) {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "no such subject" }))).into_response();
      }
      if let Some(ends) = body["expiresAt"].as_i64() {
        directory.ends.lock().unwrap().insert(tuple.2.clone(), ends);
      }
      directory.held.lock().unwrap().insert(tuple);
      Json(json!({})).into_response()
    }
    async fn remove(
      State(directory): State<Directory>,
      headers: HeaderMap,
      Json(body): Json<Value>,
    ) -> Response {
      if let Some(refused) = directory.refused(&headers) {
        return refused;
      }
      directory.held.lock().unwrap().remove(&Directory::tuple(&body));
      Json(json!({})).into_response()
    }
    async fn unit(
      State(directory): State<Directory>,
      headers: HeaderMap,
      Route(account): Route<String>,
    ) -> Response {
      if let Some(refused) = directory.refused(&headers) {
        return refused;
      }
      match directory.companies.lock().unwrap().get(&account) {
        Some(company) => Json(json!({ "company": { "id": company } })).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
      }
    }
    async fn ground(State(directory): State<Directory>, Route(account): Route<String>) -> Response {
      if directory.agency_down.load(Ordering::SeqCst) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
      }
      if directory.garbled.load(Ordering::SeqCst) {
        return "not json".into_response();
      }
      let folders = directory.grounds.lock().unwrap().get(&account).cloned().unwrap_or_default();
      Json(json!({ "account": account, "folders": folders })).into_response()
    }

    // `for` asks whether the unit acts for the person and the person may, never the unit's own line.
    async fn caller_check(
      State(directory): State<Directory>,
      headers: HeaderMap,
      Json(body): Json<Value>,
    ) -> Response {
      if let Some(refused) = directory.refused(&headers) {
        return refused;
      }
      let word = |name: &str| body[name].as_str().unwrap_or_default().to_owned();
      let (key, relation, object) = (word("key"), word("relation"), word("object"));
      let unit = unit_of(&key);
      let holds = unit.is_some_and(|unit| {
        let subject = format!("service:{unit}");
        match body["for"].as_str() {
          None => designed(&subject, &relation, &object),
          Some(person) => {
            designed(&subject, "act_for", &format!("theater/{person}"))
              && (designed(person, &relation, &object) || directory.holds(person, &relation, &object))
          }
        }
      });
      Json(json!({ "caller": unit, "holds": holds })).into_response()
    }

    let router = Router::new()
      .route("/callers/check", post(caller_check))
      .route("/relations/check", post(check))
      .route("/relations/checks", post(checks))
      .route("/relations", put(write).delete(remove))
      .route("/users/{account}/unit", get(unit))
      .route("/person-ground/{account}", get(ground))
      .with_state(self.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    address
  }
}

/// The service running over a database and a file root of its own.
pub struct Service {
  pub address: String,
  pub folder: PathBuf,
  pub pool: PgPool,
  /// The account service and agency it reaches.
  pub directory: Directory,
  database: String,
  settings: Settings,
  stop: Option<oneshot::Sender<()>>,
  ended: Option<std::thread::JoinHandle<Result<(), String>>>,
}

/// The service run over `settings` on a listener of its own: its address, what stops it, and its thread.
fn run(settings: Settings) -> (String, oneshot::Sender<()>, std::thread::JoinHandle<Result<(), String>>) {
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  listener.set_nonblocking(true).unwrap();
  let address = format!("http://{}", listener.local_addr().unwrap());
  let (stop, stopped) = oneshot::channel();
  // The service runs on a runtime of its own, as its binary does, so its future need not be sent between threads.
  let ended = std::thread::spawn(move || {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    runtime.block_on(async move {
      let listener = tokio::net::TcpListener::from_std(listener).unwrap();
      bmo_theater::serve_on(settings, listener, async move {
        let _ = stopped.await;
      })
      .await
    })
  });
  (address, stop, ended)
}

impl Service {
  /// The service started, once it answers ready; `bundle` writes a console bundle into its folder first.
  pub async fn start_with(bundle: Option<Value>) -> Self {
    Self::start_tuned(bundle, |_| ()).await
  }

  /// The service started as `start_with` starts it, its settings changed by `tune` before it starts.
  pub async fn start_tuned(bundle: Option<Value>, tune: impl FnOnce(&mut Settings)) -> Self {
    let folder = scratch();
    let (database, pool) = blank().await;
    if let Some(words) = bundle {
      let dist = folder.join("bundle");
      std::fs::create_dir_all(&dist).unwrap();
      std::fs::write(dist.join("bundle.js"), "export default [];").unwrap();
      std::fs::write(dist.join("bundle.css"), ".theater {}").unwrap();
      std::fs::write(dist.join("words.json"), words.to_string()).unwrap();
      let layer = serde_json::json!({ "layer": release_layer() });
      std::fs::write(dist.join("layer.json"), layer.to_string()).unwrap();
    }
    // The account service is named in the web unit's env file under the test's own data root, the agency in the
    // theater's own, as a live install names them; both stand in this process.
    // Both members stand in one company, so the organization's members are each one's to read.
    let directory = Directory::default();
    directory.place(MEMBER_A, COMPANY);
    directory.place(MEMBER_B, COMPANY);
    let reached = directory.serve().await;
    std::fs::create_dir_all(folder.join("env")).unwrap();
    std::fs::write(
      folder.join("env/web.env"),
      format!("WEB_ADDRESS={reached}\nWEB_TOKEN={STAND_IN_TOKEN}\n"),
    )
    .unwrap();
    std::fs::write(
      folder.join("env/theater-agency.env"),
      format!("AGENCY_ADDRESS={reached}\nAGENCY_TOKEN={STAND_IN_TOKEN}\n"),
    )
    .unwrap();
    let mut settings = Settings::read(&folder, Some(Default::default())).unwrap();
    settings.server.token = TOKEN.into();
    settings.console.token = CONSOLE.into();
    settings.console.folder = folder.join("bundle");
    settings.database.url = address_of(&database);
    settings.files.root = folder.join("root");
    settings.share.address = "https://console.test/theater/share".into();
    // The data root is the test's own folder, so nothing it reads (the account service's env file among them)
    // stands outside the test.
    settings.server.data_root = folder.clone();
    tune(&mut settings);
    let (address, stop, ended) = run(settings.clone());
    let service = Self {
      address,
      folder,
      pool,
      directory,
      database,
      settings,
      stop: Some(stop),
      ended: Some(ended),
    };
    service.ready().await;
    service
  }

  /// Waits until the service answers ready.
  async fn ready(&self) {
    for _ in 0..500 {
      if self.ended.as_ref().is_some_and(|ended| ended.is_finished()) {
        panic!("the service ended as it started");
      }
      if let Ok(response) = reqwest::Client::new()
        .get(format!("{}/health", self.address))
        .bearer_auth(TOKEN)
        .send()
        .await
        && response.json::<Value>().await.is_ok_and(|health| health["ready"] == true)
      {
        return;
      }
      tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the service never answered ready");
  }

  /// The service stopped and started again over the same database and file root, as a restart does.
  pub async fn restart(&mut self) {
    self.halt().await;
    let (address, stop, ended) = run(self.settings.clone());
    self.address = address;
    self.stop = Some(stop);
    self.ended = Some(ended);
    self.ready().await;
  }

  /// The service's process stopped, its database and folder kept.
  async fn halt(&mut self) {
    if let Some(stop) = self.stop.take() {
      let _ = stop.send(());
    }
    if let Some(ended) = self.ended.take() {
      tokio::task::spawn_blocking(move || ended.join()).await.unwrap().unwrap().unwrap();
    }
  }

  pub async fn start() -> Self {
    Self::start_with(None).await
  }

  /// Stops the service, and drops its database.
  pub async fn stop(mut self) {
    self.halt().await;
    dropped(&self.database, self.pool.clone()).await;
    let _ = std::fs::remove_dir_all(&self.folder);
  }

  /// One call with the given bearer and headers: its status, its headers and its body as JSON or as text.
  pub async fn raw(
    &self,
    method: Method,
    path: &str,
    bearer: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<Value>,
  ) -> reqwest::Response {
    let mut request = reqwest::Client::new().request(method, format!("{}{path}", self.address));
    if let Some(bearer) = bearer {
      request = request.bearer_auth(bearer);
    }
    for (name, value) in headers {
      request = request.header(*name, *value);
    }
    if let Some(body) = body {
      request = request.json(&body);
    }
    request.send().await.unwrap()
  }

  pub async fn ask(
    &self,
    method: Method,
    path: &str,
    bearer: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<Value>,
  ) -> (u16, Value) {
    let response = self.raw(method, path, bearer, headers, body).await;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap();
    (status, serde_json::from_str(&text).unwrap_or(Value::String(text)))
  }

  /// A call with the service token, acting for no account.
  pub async fn service(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    self.ask(method, path, Some(TOKEN), &[], body).await
  }

  /// A call through the console for a member: the console's credential and the headers the console relays, the
  /// account's `Owner-Key` and the reader's `Owner-Role`. The role is read only by the console face's own screen
  /// guard (bmo-console-face), never by the theater's routes.
  pub async fn member(&self, key: &str, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    self
      .ask(method, path, Some(CONSOLE), &[("Owner-Key", key), ("Owner-Role", "member")], body)
      .await
  }

  /// A share read: the console's credential with no owner key.
  pub async fn shared(&self, path: &str, headers: &[(&str, &str)]) -> reqwest::Response {
    self.raw(Method::GET, path, Some(CONSOLE), headers, None).await
  }

  /// Waits until a condition on the service's answers holds.
  pub async fn until(&self, mut holds: impl AsyncFnMut(&Self) -> bool) {
    for _ in 0..3000 {
      if holds(self).await {
        return;
      }
      tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the condition never held");
  }

  /// A title seeded straight into the tables, its relations written as the service writes a title's: owned by
  /// its owner, and in `organization` read by the owner's company.
  pub async fn seed_title(&self, realm: &str, owner: &str, name: &str) -> i64 {
    let id: i64 = sqlx::query_scalar(
      "INSERT INTO titles (realm, owner, creator, name, kind, created_at, changed_at) \
       VALUES ($1, $2, $2, $3, 'show', 1, 1) RETURNING id",
    )
    .bind(realm)
    .bind(owner)
    .bind(name)
    .fetch_one(&self.pool)
    .await
    .unwrap();
    let object = format!("theater/title:{id}");
    self.directory.grant(&format!("user:{owner}"), "owner", &object);
    if realm == "organization" {
      self.directory.grant(&format!("unit:{COMPANY}"), "viewer", &object);
    }
    id
  }

  /// An episode seeded straight into the tables, its file a run of `bytes` bytes in the test's folder.
  pub async fn seed_episode(&self, title: i64, number: i32, duration_ms: i64, bytes: usize) -> i64 {
    let path = self.folder.join(format!("seeded-{title}-{number}.mp4"));
    let content: Vec<u8> = (0..bytes).map(|at| (at % 251) as u8).collect();
    std::fs::write(&path, content).unwrap();
    sqlx::query_scalar(
      "INSERT INTO episodes (title_id, kind, season, number, name, path, file_name, media_type, byte_count, \
       modified_at, duration_ms, creator, created_at, changed_at) \
       VALUES ($1, 'clip', 1, $2, $3, $4, $5, 'video/mp4', $6, 1, $7, '', 1, 1) RETURNING id",
    )
    .bind(title)
    .bind(number)
    .bind(format!("Part {number}"))
    .bind(path.to_string_lossy().as_ref())
    .bind(format!("seeded-{title}-{number}.mp4"))
    .bind(bytes as i64)
    .bind(duration_ms)
    .fetch_one(&self.pool)
    .await
    .unwrap()
  }
}

/// The ids of a page's items.
pub fn ids(page: &Value) -> Vec<i64> {
  page["items"]
    .as_array()
    .unwrap()
    .iter()
    .map(|item| item["id"].as_i64().unwrap())
    .collect()
}
