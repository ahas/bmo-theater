//! The event stream (`docs/api.md`, 「Events the theater publishes」): each reader given its own events and those
//! of the members the account service names it a viewer of.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event as Sent, KeepAlive, Sse};
use axum::response::{IntoResponse, Json, Response};
use futures_util::{StreamExt, stream};

use super::{Answer, Shared, query};
use crate::app::App;
use crate::caller::{caller, header_text};
use crate::error::ApiError;
use crate::events::Record;
use crate::relations::{Tuple, VIEWER};
use crate::wire::{EventsQuery, Page, StreamEvent};

/// How often a comment line keeps a stream open.
const KEEP_OPEN: Duration = Duration::from_secs(15);

fn sent(event: &StreamEvent) -> Sent {
  Sent::default()
    .event(event.kind.clone())
    .id(event.id.to_string())
    .json_data(event)
    .unwrap_or_else(|_| Sent::default().comment("an event that did not render"))
}

/// Who reads the events of one stream or page: the kinds asked for, the account's own events, and the members
/// the account service names the reader a viewer of, each object asked once.
struct EventReader {
  app: Arc<App>,
  subject: String,
  account: Option<String>,
  kinds: Option<Vec<String>>,
  known: Mutex<HashMap<String, bool>>,
}

impl EventReader {
  fn wanted(&self, record: &Record) -> bool {
    self.kinds.as_ref().is_none_or(|kinds| kinds.contains(&record.event.kind))
      && record.account.as_ref().is_none_or(|account| Some(account) == self.account.as_ref())
  }

  /// The objects of `records` not yet asked, asked in one check.
  async fn learn(&self, records: &[Record]) -> Result<(), ApiError> {
    let mut asked: Vec<String> = Vec::new();
    {
      let known = self.known.lock().map_err(|_| ApiError::failed("the event reader broke"))?;
      for record in records.iter().filter(|record| self.wanted(record)) {
        if let Some(object) = &record.object
          && !known.contains_key(object)
          && !asked.contains(object)
        {
          asked.push(object.clone());
        }
      }
    }
    let tuples: Vec<Tuple> = asked
      .iter()
      .map(|object| Tuple {
        subject: self.subject.clone(),
        relation: VIEWER,
        object: object.clone(),
      })
      .collect();
    let allowed = self.app.relations.checks(&tuples).await?;
    let mut known = self.known.lock().map_err(|_| ApiError::failed("the event reader broke"))?;
    known.extend(asked.into_iter().zip(allowed));
    Ok(())
  }

  /// Whether a record already learnt is read.
  fn known(&self, record: &Record) -> bool {
    self.wanted(record)
      && match &record.object {
        None => true,
        Some(object) => self.known.lock().is_ok_and(|known| known.get(object) == Some(&true)),
      }
  }

  /// Whether a record is read, its object asked where it was not; one the account service does not answer is
  /// not handed on.
  async fn sees(&self, record: &Record) -> bool {
    if let Err(why) = self.learn(std::slice::from_ref(record)).await {
      eprintln!("bmo-theater: an event was held back: {}", why.error);
      return false;
    }
    self.known(record)
  }
}

/// `GET /events`: a server-sent stream, or a page to `Accept: application/json`.
pub async fn read(
  State(app): Shared,
  headers: HeaderMap,
  given: Result<Query<EventsQuery>, QueryRejection>,
) -> Answer<Response> {
  let given = query(given)?;
  let caller = caller(&app.settings, &headers)?;
  let resumed = header_text(&headers, "last-event-id").and_then(|id| id.parse::<i64>().ok());
  let after = resumed.or(given.after);
  let kinds: Option<Vec<String>> = given
    .kinds
    .as_deref()
    .map(|kinds| kinds.split(',').map(str::trim).map(str::to_owned).collect());
  // Who reads an event is the account service's answer for its object, asked once per object a stream meets.
  let subject = caller.subject()?;
  let reader = Arc::new(EventReader {
    app: Arc::clone(&app),
    subject,
    account: caller.account.clone(),
    kinds,
    known: Mutex::new(HashMap::new()),
  });
  let gone =
    || ApiError::gone("The events after that number are no longer kept; read the collections again.");
  let paged = header_text(&headers, "accept").is_some_and(|accepted| accepted.contains("application/json"));
  if paged {
    let limit = given.limit.unwrap_or(50);
    if !(1..=500).contains(&limit) {
      return Err(ApiError::bad_request("limit is 1 to 500"));
    }
    let (records, is_gone) = app.events.after(after.unwrap_or(app.events.first()));
    if is_gone && after.is_some() {
      return Err(gone());
    }
    reader.learn(&records).await?;
    let records: Vec<_> = records.into_iter().filter(|record| reader.known(record)).collect();
    let more = records.len() > limit as usize;
    let items = records.into_iter().take(limit as usize).map(|record| record.event).collect();
    return Ok(Json(Page::<StreamEvent> { items, more }).into_response());
  }
  let live = app.events.subscribe();
  let backlog = match after {
    Some(after) => {
      let (records, is_gone) = app.events.after(after);
      if is_gone {
        return Err(gone());
      }
      records
    }
    None => Vec::new(),
  };
  let cursor = backlog
    .last()
    .map(|record| record.event.id)
    .or(after)
    .unwrap_or_else(|| app.events.latest());
  let live = stream::unfold((live, cursor), |(mut live, cursor)| async move {
    loop {
      match live.recv().await {
        Ok(record) if record.event.id > cursor => {
          let id = record.event.id;
          return Some((record, (live, id)));
        }
        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
        Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
      }
    }
  });
  let stream = stream::iter(backlog)
    .chain(live)
    .filter(move |record| {
      let reader = Arc::clone(&reader);
      let record = record.clone();
      async move { reader.sees(&record).await }
    })
    .map(|record| Ok::<_, Infallible>(sent(&record.event)))
    .take_until(app.events.stopped());
  Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_OPEN)).into_response())
}
