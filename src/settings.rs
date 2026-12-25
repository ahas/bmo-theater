//! The settings (`docs/api.md`, 「Settings」): the defaults built in from `settings.toml`, then the settings
//! folder's `settings.toml` and `settings.local.toml` where they stand, then the environment.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use bmo_app_settings as shared;
use serde::Deserialize;

/// The defaults, as the repository's own settings file states them.
const DEFAULTS: &str = include_str!("../settings.toml");
/// The environment variable naming the settings folder.
pub const SETTINGS_FOLDER: &str = "BMO_THEATER_SETTINGS";
/// What every environment variable that sets a key begins with.
pub const ENVIRONMENT_PREFIX: &str = "BMO_THEATER";

/// Everything the service and its command are started with.
#[derive(Clone, Debug, Deserialize)]
pub struct Settings {
  pub server: Server,
  pub console: Console,
  pub database: Database,
  pub files: Files,
  pub media: Media,
  pub share: Share,
  pub agency: Agency,
}

/// The HTTP server.
#[derive(Clone, Debug, Deserialize)]
pub struct Server {
  /// Where the service answers.
  pub listen: SocketAddr,
  /// The service token, taken beside each unit's own key; an empty one lets no caller in by it.
  pub token: String,
  /// The data root; the deployment's conventional one under the home where empty.
  pub data_root: PathBuf,
}

/// The console bundle and the console's credential.
#[derive(Clone, Debug, Deserialize)]
pub struct Console {
  /// The console's credential; an empty one reaches nothing.
  pub token: String,
  /// The bundle's built folder; a relative one is read from where the process starts.
  pub folder: PathBuf,
}

/// The database the theater's tables stand in.
#[derive(Clone, Debug, Deserialize)]
pub struct Database {
  pub url: String,
}

/// The file root.
#[derive(Clone, Debug, Deserialize)]
pub struct Files {
  pub root: PathBuf,
}

/// The commands the theater runs.
#[derive(Clone, Debug, Deserialize)]
pub struct Media {
  pub ffmpeg: String,
  pub ffprobe: String,
}

/// Where a share link's address stands.
#[derive(Clone, Debug, Deserialize)]
pub struct Share {
  pub address: String,
}

/// The agency, asked for a person's own ground.
#[derive(Clone, Debug, Deserialize)]
pub struct Agency {
  /// Its control address.
  pub address: String,
  /// Its control token.
  pub token: String,
}

impl Settings {
  /// The settings of this process: its settings folder, then its environment.
  pub fn load() -> Result<Self, String> {
    Self::read(&folder()?, None)
  }

  /// The settings read from `dir`, then from `environment` where it is given and from the process's own
  /// environment where it is not.
  pub fn read(dir: &Path, environment: Option<HashMap<String, String>>) -> Result<Self, String> {
    shared::read(DEFAULTS, ENVIRONMENT_PREFIX, dir, environment)
  }

  /// The data root: the settings', else the deployment's conventional one under the home; an error where the
  /// settings name none and no home stands.
  pub fn data_root(&self) -> Result<PathBuf, String> {
    self.data_root_in(std::env::var_os("HOME"))
  }

  /// The data root where the home is `home`.
  pub fn data_root_in(&self, home: Option<std::ffi::OsString>) -> Result<PathBuf, String> {
    shared::data_root_of(&self.server.data_root, home).map_err(|_| {
      "no data root is named: set [server] data_root, or HOME so the conventional one under it stands"
        .to_owned()
    })
  }

  /// The service's own base address, as a caller on this machine reaches it.
  pub fn base_address(&self) -> String {
    shared::base_address(self.server.listen)
  }
}

/// The settings folder: the one the environment names, else the folder above the one holding the binary, a
/// deployment's root; an error where the binary's own place cannot be read.
fn folder() -> Result<PathBuf, String> {
  shared::folder(SETTINGS_FOLDER).map_err(|_| format!("no settings folder is named: set {SETTINGS_FOLDER}"))
}
