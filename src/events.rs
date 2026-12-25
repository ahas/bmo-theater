//! The events the theater publishes (`docs/api.md`, 「Events the theater publishes」): kept since the start, at
//! most the last 1000, numbered upward from the start's moment in milliseconds times 1000, and handed to every
//! open stream as they are published.

use std::ops::Deref;

use bmo_app_events as shared;
use serde::Serialize;

/// The kinds the theater publishes.
pub const KINDS: [&str; 23] = [
  "library.created",
  "library.changed",
  "library.deleted",
  "scan.running",
  "scan.finished",
  "scan.failed",
  "title.created",
  "title.changed",
  "title.deleted",
  "episode.created",
  "episode.changed",
  "episode.deleted",
  "subtitle.created",
  "subtitle.deleted",
  "playlist.created",
  "playlist.changed",
  "playlist.deleted",
  "position.changed",
  "burn.running",
  "burn.finished",
  "burn.failed",
  "share.created",
  "share.deleted",
];

/// Who reads an event: the one account it belongs to, where it is one's own (a position), and the object whose
/// viewers read it, where it tells of a member (`docs/api.md`, 「Events the theater publishes」).
#[derive(Clone, Debug)]
pub struct Audience {
  pub account: Option<String>,
  pub object: Option<String>,
}

/// One kept event and who reads it.
pub type Record = shared::Record<Audience>;

/// The kept events and the live readers.
#[derive(Default)]
pub struct Events(shared::Events<Audience>);

impl Deref for Events {
  type Target = shared::Events<Audience>;

  fn deref(&self) -> &Self::Target {
    &self.0
  }
}

impl Events {
  pub fn new() -> Self {
    Self::default()
  }

  /// One event published.
  pub fn publish(&self, kind: &str, data: impl Serialize, account: Option<String>, object: Option<String>) {
    let data = serde_json::to_value(data).unwrap_or_default();
    self.0.publish(kind, data, Audience { account, object });
  }
}
