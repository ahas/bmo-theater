//! Whom one call of the theater tool may open a path of this machine beneath (`docs/api.md`, 「The tool」).
//!
//! A call acting for an account that is not the platform administrator's files a video or a subtitle only from
//! that account's own folders: the path it names is opened beneath one of the folders the receiver answers for
//! it, nothing outward is followed, a link laid inside a folder leads nowhere out and `..` climbs nothing, and
//! what is handed to the service is the place that file stands at. A call that keeps the machine whole names a
//! path the service reads with its own reach, as it always did: the administrator's account, a run the job
//! runner holds, and a record acting for no account, which is a person's own step on their own machine. A
//! registered library folder is the service's own reading of a folder the settings name and stands outside
//! this rule.
//!
//! The opening itself is the base library's, the one every unit taking a caller's path stands on. Held here is
//! only whom a call acts for, where that is answered, and the sentence a path beyond the ground is answered
//! with. The folders are never taken from the call, and a ground that cannot be read refuses the call rather
//! than reaching the machine.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::{Session, data_root, env_file};

/// The turn variable naming the supervisor the turn is, which the receiver answers a ground for.
const AGENT_VARIABLE: &str = "BMO_TURN_AGENT";

/// The job runner's marker: a run carrying it is the deployment's own hand and keeps the machine whole.
const JOB_VARIABLE: &str = "BMO_TASK_LOCKED";

/// Where a call finds the receiver when its record and environment name nothing: this file under the data
/// root, which the receiver writes as it is deployed (the receiver's `docs/chat-mcp.md`, 「How a call runs」).
const RECEIVER_FILE: &str = "env/receiver.env";
const RECEIVER_ADDRESS: &str = "RECEIVER_ADDRESS";
const RECEIVER_TOKEN: &str = "RECEIVER_TOKEN";

/// The one sentence answering every path the caller's ground does not reach. It says nothing of the file, so a
/// file that stands and one that does not are answered alike, and so is a path led out of the caller's own
/// folder by a link.
pub const OUTSIDE: &str = "path-outside: the path is not one of the caller's own";

/// What a call whose ground cannot be read is refused with. It names nothing of any file.
pub const UNKNOWN: &str = "ground-unknown";

/// Whom one call reaches on this machine.
pub struct Ground {
  opening: bmo_app_transport::Ground,
  /// The folders answered for this caller, held beside the opening because the place a path stands at is
  /// checked against them once the disk has said where that is. `None` is the machine whole, which any place
  /// is.
  folders: Option<Vec<PathBuf>>,
}

impl Ground {
  /// The standing of a call whose caller keeps the machine whole: a path is handed to the service as it was
  /// named, and nothing is asked of anybody.
  pub fn whole_machine() -> Self {
    Self {
      opening: bmo_app_transport::Ground::WholeMachine,
      folders: None,
    }
  }

  /// The standing of a call that reaches these folders and nothing else. A folder is answered whether or not it
  /// stands yet; the opening of a path decides by walking beneath it.
  pub fn own(folders: Vec<PathBuf>) -> Self {
    Self {
      opening: bmo_app_transport::Ground::Own(folders.clone()),
      folders: Some(folders),
    }
  }

  /// The standing of the call the session record stands for, read for the call that names a path: the record's
  /// own variables first, then the environment the host handed, then the data root's env file. The receiver is
  /// asked once, for the turn's supervisor.
  pub async fn of(session: &Session) -> Result<Self, String> {
    if account(session).is_none() || variable(session, JOB_VARIABLE).is_some() {
      return Ok(Self::whole_machine());
    }

    let agent = variable(session, AGENT_VARIABLE).ok_or_else(|| {
      refused(
        "the call acts for an account but names no supervisor's turn, so whose folders are its own cannot \
               be read; run it inside a turn or file the path as the account that keeps the machine"
          .to_owned(),
      )
    })?;
    let (address, token) = receiver(session).ok_or_else(|| {
      refused(format!(
        "the receiver is named nowhere this call reads, so whose folders are the caller's own cannot be read; it \
         stands in {RECEIVER_FILE} under the data root, or in {RECEIVER_ADDRESS} and {RECEIVER_TOKEN}"
      ))
    })?;

    Self::standing(&acting_account(&address, &token, &agent).await?, &agent)
  }

  /// The standing the receiver's answer gives a call: the machine whole where the account answered is the one
  /// that keeps it, these folders where the answer holds folders of its own, and a refusal otherwise. Nothing
  /// here guesses: an answer naming no folder and an answer that is no answer refuse the call.
  pub fn standing(answered: &Value, agent: &str) -> Result<Self, String> {
    if answered.get("administrator").and_then(Value::as_bool) == Some(true) {
      return Ok(Self::whole_machine());
    }

    let folders: Vec<PathBuf> = answered
      .get("folders")
      .and_then(Value::as_array)
      .map(|held| held.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
      .unwrap_or_default();

    if folders.is_empty() {
      return Err(refused(format!(
        "the receiver answered no folder of {agent}'s own, so no file is filed rather than reaching the whole \
         machine"
      )));
    }

    Ok(Self::own(folders))
  }

  /// The path a filing call hands to the service, judged before anything is asked of it.
  ///
  /// A call keeping the machine whole names a path the service reads with its own reach, so the words are
  /// handed as they came and no file is touched here. A call that reaches its own folders alone has the path
  /// opened beneath them by the one opening, and what is handed is the place that opened file stands at, so
  /// the file the service copies is the file that was judged. A folder, a path beyond the ground and a path led
  /// out of it by a link are each answered without saying whether anything stands there.
  pub fn handed(&self, path: &str) -> Result<String, String> {
    let Some(folders) = self.folders.as_ref() else {
      return Ok(path.to_owned());
    };

    let named = absolute(path);
    let said = format!("the file {path} could not be read");
    let opened = self.opening.open_read(&named).map_err(|why| refusing(&why, &said))?;

    if !opened.metadata().map_err(|why| refusing(&why, &said))?.is_file() {
      return Err(format!("{said}: a folder is no file to file"));
    }

    let stands = std::fs::canonicalize(&named).map_err(|why| refusing(&why, &said))?;

    if !under(folders, &stands) {
      return Err(OUTSIDE.to_owned());
    }

    Ok(stands.to_string_lossy().into_owned())
  }
}

impl std::fmt::Debug for Ground {
  fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match &self.folders {
      None => out.write_str("the machine whole"),
      Some(folders) => out.debug_tuple("own").field(folders).finish(),
    }
  }
}

/// The account the record acts for, as the tool host hands it: a decimal number above zero, and none where the
/// record names none or names one that is no number.
fn account(session: &Session) -> Option<String> {
  session
    .owner_account
    .as_deref()
    .map(str::trim)
    .filter(|account| !account.is_empty() && account.parse::<u64>().is_ok_and(|number| number > 0))
    .map(str::to_owned)
}

/// One variable of the call: the record's own variables name it first, then the environment the host handed,
/// the same order the data root is read in.
fn variable(session: &Session, name: &str) -> Option<String> {
  session
    .variables
    .get(name)
    .cloned()
    .or_else(|| std::env::var(name).ok())
    .map(|value| value.trim().to_owned())
    .filter(|value| !value.is_empty())
}

/// The receiver's boundary, as a placed tool finds it: the record's variables, then the environment, then this
/// file under the call's data root.
fn receiver(session: &Session) -> Option<(String, String)> {
  let kept = env_file(&data_root(session));
  let named = |name: &str| {
    variable(session, name)
      .or_else(|| kept.get(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()))
  };

  Some((named(RECEIVER_ADDRESS)?, named(RECEIVER_TOKEN)?))
}

/// The receiver's answer for one supervisor: whose account it acts as and which folders are that account's own,
/// on the road the transport gives a unit standing on this machine.
async fn acting_account(address: &str, token: &str, agent: &str) -> Result<Value, String> {
  let client = bmo_app_transport::client(address)
    .map_err(|why| refused(format!("the road to the receiver does not build: {why}")))?;
  let answer = client
    .get(format!("{address}/acting-account?supervisor={}", url_escape(agent)))
    .bearer_auth(token)
    .send()
    .await
    .map_err(|why| refused(format!("the receiver did not answer: {why}")))?;
  let status = answer.status();
  let answered: Value = answer
    .json()
    .await
    .map_err(|why| refused(format!("the receiver answered no answer that reads: {why}")))?;

  if status.is_success() {
    return Ok(answered);
  }

  let reason = answered
    .get("error")
    .and_then(Value::as_str)
    .unwrap_or_else(|| answered.as_str().unwrap_or("no sentence"));

  Err(refused(format!("the receiver answered {status}: {reason}")))
}

/// Where the place a path stands at is beneath one of the answered folders. Each folder is taken at the place
/// it itself stands at, so a home reached through a link of the machine's own still warrants its own files.
fn under(folders: &[PathBuf], stands: &Path) -> bool {
  folders.iter().any(|folder| {
    let place = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.clone());

    stands.starts_with(&place)
  })
}

/// A path of this machine as far as its own words carry it, with every `.` dropped and every `..` taken off the
/// name before it. Nothing of the disk is asked, so no link is followed here and the opening judges every step
/// as it walks. A relative word stands where the call was made.
fn absolute(path: &str) -> PathBuf {
  let named = Path::new(path);
  let whole = if named.is_absolute() {
    named.to_path_buf()
  } else {
    std::env::current_dir()
      .map(|here| here.join(named))
      .unwrap_or_else(|_| named.to_path_buf())
  };
  let mut held: Vec<Component<'_>> = Vec::new();

  for part in whole.components() {
    match part {
      Component::CurDir => continue,
      Component::ParentDir => {
        held.pop();
      }
      other => held.push(other),
    }
  }

  held.iter().collect()
}

/// The supervisor's name as one segment of a query's value.
fn url_escape(name: &str) -> String {
  let mut out = String::with_capacity(name.len());

  for byte in name.bytes() {
    match byte {
      b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
      other => out.push_str(&format!("%{other:02X}")),
    }
  }

  out
}

/// The refusal of a call whose ground cannot be read, with the reason.
fn refused(why: String) -> String {
  format!("{UNKNOWN}: {why}")
}

/// Why an opening failed, in the one sentence that tells nothing of the file where the caller's ground does not
/// reach it, and the machine's own reason where it reaches it and the file would not open.
fn refusing(why: &std::io::Error, said: &str) -> String {
  if why.kind() == std::io::ErrorKind::PermissionDenied {
    return OUTSIDE.to_owned();
  }

  format!("{said}: {why}")
}
