//! The theater as a project's source (`docs/api.md`, 「As a project's source」): the three reads answer the reader
//! the service-token call names in `Owner-Key`, judged as that reader's own console call, and a title holds no text.

use reqwest::Method;
use serde_json::json;

use crate::support::{CONSOLE, MEMBER_A, MEMBER_B, Service, TOKEN};

#[tokio::test]
async fn a_reader_finds_and_resolves_the_titles_they_read_and_nothing_of_anothers_realm() {
  let service = Service::start().await;
  let (_, mine) = service
    .member(
      MEMBER_A,
      Method::POST,
      "/titles",
      Some(json!({ "realm": "mine", "name": "Launch demo" })),
    )
    .await;
  let (_, shared) = service
    .member(
      MEMBER_A,
      Method::POST,
      "/titles",
      Some(json!({ "realm": "organization", "name": "Launch talk" })),
    )
    .await;
  let mine = mine["id"].as_i64().unwrap().to_string();
  let shared = shared["id"].as_i64().unwrap().to_string();
  let as_reader = |reader: &'static str| [("Owner-Key", reader)];

  let (_, found_a) = service
    .ask(
      Method::GET,
      "/project-source/find?kind=title&q=launch",
      Some(TOKEN),
      &as_reader(MEMBER_A),
      None,
    )
    .await;
  let (_, found_b) = service
    .ask(
      Method::GET,
      "/project-source/find?kind=title&q=launch",
      Some(TOKEN),
      &as_reader(MEMBER_B),
      None,
    )
    .await;
  let (_, resolved) = service
    .ask(
      Method::POST,
      "/project-source/resolve",
      Some(TOKEN),
      &as_reader(MEMBER_B),
      Some(json!({ "refs": [mine, shared] })),
    )
    .await;
  let (read, refusal) = service
    .ask(
      Method::GET,
      &format!("/project-source/read?ref={shared}"),
      Some(TOKEN),
      &as_reader(MEMBER_B),
      None,
    )
    .await;
  let (console, _) = service
    .ask(
      Method::GET,
      "/project-source/find?kind=title",
      Some(CONSOLE),
      &[("Owner-Key", MEMBER_A), ("Owner-Role", "member")],
      None,
    )
    .await;

  assert_eq!(found_a["items"].as_array().map(Vec::len), Some(2), "{found_a}");
  assert_eq!(found_b["items"].as_array().unwrap().len(), 1);
  assert_eq!(found_b["items"][0]["ref"], shared.as_str());
  assert_eq!(resolved["items"][0], json!({ "ref": mine, "state": "refused" }));
  assert_eq!(resolved["items"][1]["state"], "ok");
  assert_eq!(resolved["items"][1]["path"], format!("/theater/titles/{shared}"));
  assert_eq!((read, refusal["code"].as_str()), (422, Some("no-text")));
  assert_eq!(console, 403);
  service.stop().await;
}
