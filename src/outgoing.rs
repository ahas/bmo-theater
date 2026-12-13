//! The theater's own key on the calls it makes (`docs/api.md`, 「Calls the theater makes」): sent first, and the call
//! made once more under the token alone where it is refused.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;

use reqwest::StatusCode;

use crate::declared::NAMESPACE;

/// The unit's own key under `data_root`, read afresh for each call; none where no key stands.
pub fn key(data_root: &Path) -> Option<String> {
  bmo_chain::identity_key(data_root, NAMESPACE).ok()
}

/// Whether a call under the key is made again under the token.
pub fn refused(status: StatusCode) -> bool {
  matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
}

/// Says once for each address that it refused the unit's key.
pub fn say_refused(address: &str) {
  static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

  if SAID.lock().is_ok_and(|mut said| said.insert(address.to_owned())) {
    eprintln!("bmo-theater: {address} refused the unit's key; asked under the token");
  }
}
