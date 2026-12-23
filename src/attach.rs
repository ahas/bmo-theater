//! What the service tells the account service it offers others to link (bmo-app-sdk's `docs/attach.md`), stated as
//! it serves. The names in each language are the console bundle's words.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bmo_app_attach::{Account, LinkKind, Offer};
use serde_json::Value;

use crate::api::source::{ICON, KIND};
use crate::declared::own_key;
use crate::relations::AccountService;
use crate::settings::Settings;

/// The bundle's words by language.
const PACKS: [(&str, &str); 4] = [
  ("en", include_str!("../client/i18n/en.json")),
  ("ja", include_str!("../client/i18n/ja.json")),
  ("ko", include_str!("../client/i18n/ko.json")),
  ("zh-CN", include_str!("../client/i18n/zh-CN.json")),
];

// The word at `pointer` in every language.
fn named(pointer: &str) -> Result<BTreeMap<String, String>, String> {
  PACKS
    .iter()
    .map(|(language, pack)| {
      let words: Value =
        serde_json::from_str(pack).map_err(|why| format!("the words in {language} do not read: {why}"))?;
      let word = words
        .pointer(pointer)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("the words in {language} hold nothing at {pointer}"))?;

      Ok(((*language).to_owned(), word.to_owned()))
    })
    .collect()
}

/// The attachment: the titles, shown among a holder's linked things with no tab of their own.
pub fn offer() -> Result<Offer, String> {
  Ok(Offer {
    name: named("/theater/title")?,
    icon: "i-material-symbols-theaters-outline".to_owned(),
    links: vec![LinkKind {
      kind: KIND.to_owned(),
      name: named("/theater/label/title")?,
      icon: ICON.to_owned(),
      tab: false,
    }],
    fills: Vec::new(),
    section: None,
    removal: None,
    words: BTreeMap::new(),
  })
}

/// States the attachment of a service listening at `listening`, asking again after `pause` while the account
/// service does not answer.
pub async fn announce(
  settings: &Settings,
  mut listening: SocketAddr,
  pause: Duration,
) -> Result<(), String> {
  let web = AccountService::read(&settings.data_root()?)?;
  if listening.ip().is_unspecified() {
    listening.set_ip(Ipv4Addr::LOCALHOST.into());
  }

  Account::new(&web.address, &web.token, &own_key(settings)?)
    .announce_when_answered(&format!("http://{listening}"), &offer()?, pause)
    .await
    .map_err(|why| why.to_string())
}
