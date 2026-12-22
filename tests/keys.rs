//! A call under a unit's own key (`docs/api.md`, 「Callers」): the account service's word on the key, the person it
//! acts for and what the theater's own design (`relations.toml`) gives it, over the stand-in answering
//! `POST /callers/check` from that design. The tokens stand as they did.

use reqwest::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::support::{
  CONSOLE, KEY_ACTING, KEY_AGENCY, KEY_OTHER, KEY_PROJECT, KEY_TESTBED, KEY_WEB, MEMBER_A, MEMBER_B,
  Service, TOKEN, ids,
};

const KEY_UNKNOWN: &str = "key-unknown";

async fn asked(service: &Service, path: &str, key: &str, headers: &[(&str, &str)]) -> (u16, Value) {
  service.ask(Method::GET, path, Some(key), headers, None).await
}

/// The object a share link opens by.
fn link_object(token: &str) -> String {
  let digest: String = Sha256::digest(token.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
  format!("theater/link:{digest}")
}

#[tokio::test]
async fn the_consoles_key_reaches_the_screens_and_the_face_for_the_person_it_names() {
  let service = Service::start_with(Some(json!({ "en": {} }))).await;
  let title = service.seed_title("mine", MEMBER_A, "Own").await;
  let relayed = [("Owner-Key", MEMBER_A), ("Owner-Role", "member")];

  let (status, page) = asked(&service, "/titles", KEY_WEB, &relayed).await;
  assert_eq!((status, ids(&page)), (200, vec![title]), "{page}");
  assert_eq!(asked(&service, "/titles", KEY_WEB, &[("Owner-Key", MEMBER_A)]).await.0, 403);
  assert_eq!(asked(&service, "/console-manifest", KEY_WEB, &relayed).await.0, 200);
  for key in [KEY_AGENCY, KEY_UNKNOWN, TOKEN] {
    assert_eq!(asked(&service, "/console-manifest", key, &relayed).await.0, 401, "{key}");
  }
  service.stop().await;
}

#[tokio::test]
async fn a_key_with_no_line_on_a_route_or_no_account_named_is_refused() {
  let service = Service::start().await;
  let title = service.seed_title("mine", MEMBER_A, "Own").await;
  let person = [("Owner-Key", MEMBER_A)];

  // Acting for the person is not enough: the unit holds the route's own line, or the call is refused.
  for key in [KEY_PROJECT, KEY_ACTING, KEY_TESTBED, KEY_UNKNOWN] {
    assert_eq!(asked(&service, "/titles", key, &person).await.0, 403, "{key}");
  }
  for headers in [&[][..], &[("Owner-Key", "someone")]] {
    assert_eq!(asked(&service, "/titles", KEY_AGENCY, headers).await.0, 403, "{headers:?}");
  }
  let (status, page) = asked(&service, "/titles", KEY_AGENCY, &person).await;
  assert_eq!((status, ids(&page)), (200, vec![title]), "{page}");

  let (status, found) = asked(&service, "/project-source/find", KEY_PROJECT, &person).await;
  assert_eq!((status, found["items"].as_array().map(Vec::len)), (200, Some(1)), "{found}");
  let body = json!({ "refs": [title.to_string()] });
  let (status, resolved) = service
    .ask(Method::POST, "/project-source/resolve", Some(KEY_PROJECT), &person, Some(body))
    .await;
  assert_eq!((status, resolved["items"][0]["state"].as_str()), (200, Some("ok")), "{resolved}");
  assert_eq!(asked(&service, "/project-source/find", KEY_AGENCY, &person).await.0, 403);
  assert_eq!(asked(&service, "/project-source/find", KEY_PROJECT, &[]).await.0, 403);
  assert_eq!(asked(&service, "/project-source/find", CONSOLE, &person).await.0, 403);
  service.stop().await;
}

#[tokio::test]
async fn a_unit_no_line_names_reads_the_named_readers_linked_titles_and_nothing_else() {
  let service = Service::start().await;
  let title = service.seed_title("mine", MEMBER_A, "Own").await.to_string();
  let kind = bmo_theater::attach::offer().unwrap().links[0].kind.clone();
  let find = format!("/links/find?kind={kind}&q=own");
  let read = format!("/links/read?ref={title}");
  let resolved = |reader: &'static str| {
    let body = json!({ "refs": [title] });
    let service = &service;
    async move {
      let person = [("Owner-Key", reader)];
      service
        .ask(Method::POST, "/links/resolve", Some(KEY_OTHER), &person, Some(body))
        .await
        .1
    }
  };

  for (reader, refs, state, status) in
    [(MEMBER_A, vec![title.as_str()], "ok", 422), (MEMBER_B, vec![], "refused", 404)]
  {
    let person = [("Owner-Key", reader)];
    let (_, found) = asked(&service, &find, KEY_OTHER, &person).await;
    let listed: Vec<&str> = found["items"]
      .as_array()
      .unwrap()
      .iter()
      .filter_map(|item| item["ref"].as_str())
      .collect();
    assert_eq!(listed, refs, "{reader}: {found}");
    assert_eq!(resolved(reader).await["items"][0]["state"], state, "{reader}");
    assert_eq!(asked(&service, &read, KEY_OTHER, &person).await.0, status, "{reader}");
  }

  assert_eq!(asked(&service, &find, KEY_UNKNOWN, &[("Owner-Key", MEMBER_A)]).await.0, 403);
  for headers in [&[][..], &[("Owner-Key", "someone")]] {
    assert_eq!(asked(&service, &find, KEY_OTHER, headers).await.0, 403, "{headers:?}");
  }
  for path in ["/titles", "/project-source/find", "/health", "/shares/some-token"] {
    assert_eq!(asked(&service, path, KEY_OTHER, &[("Owner-Key", MEMBER_A)]).await.0, 403, "{path}");
  }
  service.stop().await;
}

#[tokio::test]
async fn a_path_is_filed_by_the_token_or_by_a_key_holding_the_filing() {
  let service = Service::start().await;
  let title = service.seed_title("mine", MEMBER_A, "Own").await;
  let episode = service.seed_episode(title, 1, 60_000, 10).await;
  service.directory.ground(MEMBER_A, vec![service.folder.clone()]);
  let video = service.folder.join("notes.txt");
  std::fs::write(&video, "no video").unwrap();
  let subtitle = service.folder.join("a.srt");
  std::fs::write(&subtitle, "1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap();
  let person = [("Owner-Key", MEMBER_A), ("Owner-Role", "member")];
  let filing = |bearer: &'static str, path: String, named: &std::path::Path| {
    let body = json!({ "path": named.to_string_lossy() });
    let service = &service;
    async move { service.ask(Method::POST, &path, Some(bearer), &person, Some(body)).await }
  };

  let episodes = format!("/titles/{title}/episodes");
  let subtitles = format!("/episodes/{episode}/subtitles");
  for bearer in [KEY_WEB, CONSOLE] {
    for (path, named) in [(&episodes, &video), (&subtitles, &subtitle)] {
      let (status, refused) = filing(bearer, path.clone(), named).await;
      assert_eq!(
        (status, refused["code"].as_str()),
        (403, Some("forbidden")),
        "{bearer} {path}: {refused}"
      );
    }
  }
  for bearer in [KEY_AGENCY, TOKEN] {
    let (status, passed) = filing(bearer, episodes.clone(), &video).await;
    assert_eq!((status, passed["code"].as_str()), (422, Some("not-a-video")), "{bearer}: {passed}");
  }
  assert_eq!(filing(KEY_AGENCY, subtitles, &subtitle).await.0, 201);
  service.stop().await;
}

#[tokio::test]
async fn health_opens_to_the_key_holding_it() {
  let service = Service::start().await;

  for (bearer, expected) in [(KEY_TESTBED, 200), (KEY_WEB, 403), (TOKEN, 200), (CONSOLE, 200)] {
    assert_eq!(asked(&service, "/health", bearer, &[]).await.0, expected, "{bearer}");
  }
  service.stop().await;
}

#[tokio::test]
async fn a_share_link_opens_by_the_relation_written_for_it() {
  let service = Service::start().await;
  let title = service.seed_title("organization", "", "Team").await;
  let episode = service.seed_episode(title, 1, 60_000, 10).await;
  let expires = 4_000_000_000_000_i64;
  let body = json!({ "episodeId": episode, "expiresAt": expires });
  let (status, link) = service.member(MEMBER_A, Method::POST, "/shares", Some(body)).await;
  assert_eq!(status, 201, "{link}");
  let token = link["token"].as_str().unwrap().to_owned();
  let object = link_object(&token);
  let subject = object.replace("theater/link:", "link:");

  assert_eq!(service.directory.on(&object), [(subject, "viewer".to_owned())]);
  assert_eq!(service.directory.ends_of(&object), Some(expires));
  let read = format!("/shares/{token}");
  assert_eq!(asked(&service, &read, KEY_WEB, &[]).await.0, 200);
  assert_eq!(asked(&service, &read, KEY_AGENCY, &[]).await.0, 403);

  service.directory.revoke(&object);
  assert_eq!(service.shared(&read, &[]).await.status().as_u16(), 404);
  let (status, _) = service.member(MEMBER_A, Method::DELETE, &read, None).await;
  assert_eq!((status, service.directory.on(&object).len()), (204, 0));
  service.stop().await;
}

#[tokio::test]
async fn a_link_made_before_relations_is_written_at_its_first_opening_and_taken_off_with_it() {
  let service = Service::start().await;
  let title = service.seed_title("organization", "", "Team").await;
  let episode = service.seed_episode(title, 1, 60_000, 10).await;
  let token = "abcdefghijklmnopqrstuvwxyz012345";
  sqlx::query("INSERT INTO shares (token, episode_id, creator, created_at) VALUES ($1, $2, $3, 1)")
    .bind(token)
    .bind(episode)
    .bind(MEMBER_A)
    .execute(&service.pool)
    .await
    .unwrap();
  service
    .directory
    .grant(&format!("user:{MEMBER_A}"), "editor", &format!("theater/title:{title}"));
  let object = link_object(token);

  assert_eq!(service.shared(&format!("/shares/{token}"), &[]).await.status().as_u16(), 200);
  assert_eq!(service.directory.on(&object).len(), 1);
  let (status, _) = service.member(MEMBER_A, Method::DELETE, &format!("/shares/{token}"), None).await;
  assert_eq!((status, service.directory.on(&object).len()), (204, 0));
  service.stop().await;
}

#[tokio::test]
async fn a_key_is_refused_where_the_account_service_answers_no_check() {
  let service = Service::start().await;
  service.directory.set_down(true);

  let (status, refused) = asked(&service, "/titles", KEY_AGENCY, &[("Owner-Key", MEMBER_A)]).await;
  assert_eq!((status, refused["code"].as_str()), (502, Some("access-unchecked")), "{refused}");
  service.stop().await;
}
