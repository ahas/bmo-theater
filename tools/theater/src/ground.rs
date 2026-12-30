//! Whom one call of the theater tool acts for, and what path of this machine it may open (`docs/api.md`,
//! 「The tool」).
//!
//! Every call names the turn's supervisor, and the receiver answers whose account the turn acts as and which
//! folders are that account's own. The account is the Owner-Key of every call of the service, which judges it by
//! the account service's relations; no account of the tool's own stands anywhere. A call that names a path files
//! it from those folders: the path is opened beneath one of them — nothing outward is followed, a link laid
//! inside a folder leads nowhere out and `..` climbs nothing — and what is handed to the service is the place
//! that file stands at.
//!
//! The opening itself is the base library's, the one every unit taking a caller's path stands on. Held here is
//! only whom a call acts for, where that is answered, and the sentence a path beyond the ground is answered
//! with. Neither the account nor the folders are taken from the call, and an answer that cannot be read refuses
//! the call rather than acting for anyone.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::{Session, data_root, env_file, tool_key, under_key};

/// The run variable naming the supervisor the run is, which the receiver answers a ground for.
const AGENT_VARIABLE: &str = "BMO_RUN_AGENT";

/// Where a call finds the receiver when its record and environment name nothing: this file under the data
/// root, which the receiver writes as it is deployed (the receiver's `docs/chat-mcp.md`, 「How a call runs」).
const RECEIVER_FILE: &str = "env/receiver.env";
const RECEIVER_ADDRESS: &str = "RECEIVER_ADDRESS";
const RECEIVER_TOKEN: &str = "RECEIVER_TOKEN";

/// How every path the caller's ground does not reach is answered, before the folders it does reach. It says
/// nothing of the file, so a file that stands and one that does not are answered alike, and so is a path led out of the caller's own
/// folder by a link.
pub const OUTSIDE: &str = "path-outside: the path is not one of the caller's own";

/// What a call whose ground cannot be read is refused with. It names nothing of any file.
pub const UNKNOWN: &str = "ground-unknown";

/// Whom one call acts for, as the receiver answered it for the turn's supervisor.
pub struct Acting {
  /// The account the turn acts as, sent as the Owner-Key of every call of the service.
  pub account: String,
  answered: Value,
  agent: String,
}

impl Acting {
  /// The standing of the call the session record stands for. The supervisor is named by the run of the record's
  /// place, else by the record's own variables, else by the environment the host handed; the receiver is named
  /// by the last two, else by the data root's env file, and is asked once.
  pub async fn of(session: &Session) -> Result<Self, String> {
    let agent = placed(session, AGENT_VARIABLE).or_else(|| variable(session, AGENT_VARIABLE)).ok_or_else(|| {
      refused(
        "the call names no supervisor's turn, so whom it acts for cannot be read; a call runs inside a turn, \
         where the receiver answers it"
          .to_owned(),
      )
    })?;
    let (address, token) = receiver(session).map_err(refused)?.ok_or_else(|| {
      refused(format!(
        "the receiver is named nowhere this call reads, so whom the call acts for cannot be read; it stands in \
         {RECEIVER_FILE} under the data root, or in {RECEIVER_ADDRESS} and {RECEIVER_TOKEN}"
      ))
    })?;

    let key = tool_key(session);
    Self::answered(acting_account(&address, key.as_deref(), &token, &agent).await?, &agent)
  }

  /// The standing one receiver's answer gives: its account, or a refusal where it names none.
  pub fn answered(answered: Value, agent: &str) -> Result<Self, String> {
    let account = match answered.get("account") {
      Some(Value::Number(number)) => number.to_string(),
      Some(Value::String(word)) => word.trim().to_owned(),
      _ => String::new(),
    };

    if account.is_empty() {
      return Err(refused(format!(
        "the receiver answered no account {agent} acts as, so nothing is asked for anyone"
      )));
    }

    Ok(Self {
      account,
      answered,
      agent: agent.to_owned(),
    })
  }

  /// The folders a path of this call is opened beneath.
  pub fn ground(&self) -> Result<Ground, String> {
    Ground::standing(&self.answered, &self.agent)
  }
}

/// Whom one call reaches on this machine.
pub struct Ground {
  opening: bmo_app_transport::Ground,
  /// The folders answered for this caller, held beside the opening because the place a path stands at is
  /// checked against them once the disk has said where that is.
  folders: Vec<PathBuf>,
}

impl Ground {
  /// The standing of a call that reaches these folders and nothing else. A folder is answered whether or not it
  /// stands yet; the opening of a path decides by walking beneath it.
  pub fn own(folders: Vec<PathBuf>) -> Self {
    Self {
      opening: bmo_app_transport::Ground::Own(folders.clone()),
      folders,
    }
  }

  /// The standing the receiver's answer gives a call: these folders where the answer holds folders of its own,
  /// and a refusal otherwise. Nothing here guesses: an answer naming no folder and an answer that is no answer
  /// refuse the call.
  pub fn standing(answered: &Value, agent: &str) -> Result<Self, String> {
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
  /// The path is opened beneath the answered folders by the one opening, and what is handed is the place that
  /// opened file stands at, so the file the service copies is the file that was judged. A folder, a path beyond
  /// the ground and a path led out of it by a link are each answered without saying whether anything stands
  /// there.
  pub fn handed(&self, path: &str) -> Result<String, String> {
    let folders = &self.folders;
    let named = absolute(path);
    let said = format!("the file {path} could not be read");
    let opened = self.opening.open_read(&named).map_err(|why| self.refusing(&why, &said))?;

    if !opened.metadata().map_err(|why| self.refusing(&why, &said))?.is_file() {
      return Err(format!("{said}: a folder is no file to file"));
    }

    let stands = std::fs::canonicalize(&named).map_err(|why| self.refusing(&why, &said))?;

    if !under(folders, &stands) {
      return Err(self.outside());
    }

    Ok(stands.to_string_lossy().into_owned())
  }

  /// The refusal of a path beyond the ground: the folders of it that stand, the first few by name.
  fn outside(&self) -> String {
    const NAMED: usize = 5;
    let standing: Vec<String> = self
      .folders
      .iter()
      .filter(|own| own.is_dir())
      .map(|own| own.display().to_string())
      .collect();
    if standing.is_empty() {
      return format!("{OUTSIDE}. No folder of the caller's stands yet.");
    }
    let named = standing[..standing.len().min(NAMED)].join(", ");
    match standing.len().saturating_sub(NAMED) {
      0 => format!("{OUTSIDE}. It may stand in: {named}."),
      more => format!("{OUTSIDE}. It may stand in: {named} and {more} more."),
    }
  }

  /// Why an opening failed: the refusal of a path beyond the ground where the caller's ground does not reach it,
  /// and the machine's own reason where it reaches it and the file would not open.
  fn refusing(&self, why: &std::io::Error, said: &str) -> String {
    if why.kind() == std::io::ErrorKind::PermissionDenied {
      return self.outside();
    }

    format!("{said}: {why}")
  }
}

impl std::fmt::Debug for Ground {
  fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    out.debug_tuple("own").field(&self.folders).finish()
  }
}

/// A variable of the run a place's `run.json` names: none where the record names no place, the file does not
/// read, the run is a person's line or the value is blank.
fn placed(session: &Session, name: &str) -> Option<String> {
  let held = std::fs::read_to_string(session.labels.place.as_ref()?.join("run.json")).ok()?;
  let run: Value = serde_json::from_str(&held).ok()?;

  if run.get("person").and_then(Value::as_bool) == Some(true) {
    return None;
  }

  run
    .get("env")?
    .get(name)?
    .as_str()
    .map(|value| value.trim().to_owned())
    .filter(|value| !value.is_empty())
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
fn receiver(session: &Session) -> Result<Option<(String, String)>, String> {
  let kept = env_file(&data_root(session)?.join(RECEIVER_FILE))?;
  let named = |name: &str| {
    variable(session, name)
      .or_else(|| kept.get(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()))
  };

  Ok(named(RECEIVER_ADDRESS).zip(named(RECEIVER_TOKEN)))
}

/// The receiver's answer for one supervisor: whose account it acts as and which folders are that account's own,
/// on the road the transport gives a unit standing on this machine.
async fn acting_account(
  address: &str,
  key: Option<&str>,
  token: &str,
  agent: &str,
) -> Result<Value, String> {
  let client = bmo_app_transport::client(address)
    .map_err(|why| refused(format!("the road to the receiver does not build: {why}")))?;
  let request = client.get(format!("{address}/acting-account?supervisor={}", url_escape(agent)));
  let answer = under_key(request, key, token)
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
