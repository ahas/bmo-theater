//! What the unit's own design allows, declared to the account service (`relations.toml`, `docs/api.md`,
//! 「Who calls」): the unit calls under its own key once it starts, and the whole list replaces what it declared
//! before.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bmo_chain::{Chain, Designed, identity_key, read_designed};

use crate::app::App;
use crate::attach;
use crate::relations::AccountService;
use crate::settings::Settings;

/// The namespace the unit's objects and its key stand under.
pub const NAMESPACE: &str = "theater";

/// The unit's relations, as the file at the repository's root states them.
pub const RELATIONS: &str = include_str!("../relations.toml");

/// How long the account service has to answer one declaration.
const WAIT: Duration = Duration::from_secs(30);
/// How long a declaration the account service did not take waits before it is made again.
pub const PAUSE: Duration = Duration::from_secs(5);

/// The lines of the unit's own `relations.toml`.
pub fn lines() -> Result<Vec<Designed>, String> {
  read_designed(RELATIONS)
}

/// The unit's own key, where the settings' data root holds one.
pub fn own_key(settings: &Settings) -> Result<String, String> {
  identity_key(&settings.data_root()?, NAMESPACE)
}

/// The relations declared as soon as the account service answers, asked again after `pause` while it does not. An
/// account service named nowhere, a missing key or a refusal is the error.
pub async fn declare(settings: &Settings, pause: Duration) -> Result<(), String> {
  let web = AccountService::read(&settings.data_root()?)?;
  let key = own_key(settings)?;
  let chain = Chain::new(&web.address, &web.token, NAMESPACE, WAIT).with_road(bmo_app_transport::apply);

  chain.declare_when_answered(&key, &lines()?, pause).await.map_err(|why| why.to_string())
}

/// The declaration made beside the serving, and the attachment stated after it, so no unit links a read it is not
/// yet let through to: a failure is said once in the journal and the unit serves all the same.
pub async fn keep_declared(app: Arc<App>, listening: SocketAddr, pause: Duration) {
  if let Err(why) = declare(&app.settings, pause).await {
    eprintln!("bmo-theater: the relations were not declared: {why}");
  }
  if let Err(why) = attach::announce(&app.settings, listening, pause).await {
    eprintln!("bmo-theater: the attachment was not stated: {why}");
  }
}
