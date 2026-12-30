//! The account service's relations as the ground of every standing (docs/design.md, 「Who reads and changes」):
//! a member made is written owned, a call is refused while the relations cannot be read, a library stands only
//! inside its creator's own ground, and the start writes what rows made before carry.

use reqwest::Method;
use serde_json::json;

use bmo_theater::receiver::Receiver;
use bmo_theater::relations::AccountService;
use bmo_theater::settings::Settings;

use crate::support::{COMPANY, MEMBER_A, MEMBER_B, Service, scratch};

/// An account the account service holds no user for.
const GONE: &str = "9";

#[tokio::test]
async fn a_member_route_is_refused_while_the_account_service_does_not_answer_or_answers_no_json() {
  let service = Service::start().await;
  let title = service.seed_title("mine", MEMBER_A, "Own").await;
  service.directory.set_down(true);
  for (method, path, body) in [
    (Method::GET, format!("/titles/{title}"), None),
    (Method::GET, "/titles".to_owned(), None),
    (Method::POST, "/titles".to_owned(), Some(json!({ "realm": "mine", "name": "New" }))),
  ] {
    let (status, refused) = service.member(MEMBER_A, method.clone(), &path, body).await;
    assert_eq!((status, refused["code"].as_str()), (502, Some("access-unchecked")), "{method} {path}");
  }
  let (_, titles) = service.service(Method::GET, "/health", None).await;
  assert_eq!(titles["ready"], true, "the service itself stands");
  service.directory.set_down(false);
  service.directory.set_garbled(true);
  let (status, refused) = service.member(MEMBER_A, Method::GET, &format!("/titles/{title}"), None).await;
  assert_eq!((status, refused["code"].as_str()), (502, Some("access-unchecked")), "{refused}");
  service.directory.set_garbled(false);
  let (_, titles) = service.member(MEMBER_A, Method::GET, "/titles", None).await;
  assert_eq!(titles["items"].as_array().map(Vec::len), Some(1), "a title refused unmade left no row");
  service.stop().await;
}

#[tokio::test]
async fn a_folder_or_a_file_is_refused_while_the_receiver_does_not_answer_or_answers_no_json() {
  let service = Service::start().await;
  let home = scratch();
  let file = home.join("filed.mp4");
  std::fs::write(&file, b"not read").unwrap();
  service.directory.ground(MEMBER_A, vec![home.clone()]);
  let title = service.seed_title("mine", MEMBER_A, "Own").await;
  service.directory.set_receiver_down(true);
  let (status, refused) = service
    .member(
      MEMBER_A,
      Method::POST,
      "/libraries",
      Some(json!({ "path": home.to_string_lossy(), "realm": "mine" })),
    )
    .await;
  assert_eq!((status, refused["code"].as_str()), (502, Some("access-unchecked")), "{refused}");
  let (status, refused) = service
    .ask(
      Method::POST,
      &format!("/titles/{title}/episodes"),
      Some(crate::support::TOKEN),
      &[("Owner-Key", MEMBER_A)],
      Some(json!({ "path": file.to_string_lossy() })),
    )
    .await;
  assert_eq!((status, refused["code"].as_str()), (502, Some("access-unchecked")), "{refused}");
  service.directory.set_receiver_down(false);
  service.directory.set_garbled(true);
  let (status, refused) = service
    .member(
      MEMBER_A,
      Method::POST,
      "/libraries",
      Some(json!({ "path": home.to_string_lossy(), "realm": "mine" })),
    )
    .await;
  assert_ne!(status, 201, "{refused}");
  assert_eq!(refused["code"].as_str(), Some("access-unchecked"), "{refused}");
  service.stop().await;
  let _ = std::fs::remove_dir_all(home);
}

#[tokio::test]
async fn a_library_stands_only_inside_its_creators_own_ground() {
  let service = Service::start().await;
  let home = scratch();
  let inside = home.join("videos");
  std::fs::create_dir_all(&inside).unwrap();
  let outside = scratch();
  let rooms: Vec<_> = (1..=6).map(|room| home.join(format!("room-{room}"))).collect();
  for room in &rooms {
    std::fs::create_dir_all(room).unwrap();
  }
  let mut ground = vec![home.join("not-made"), home.clone()];
  ground.extend(rooms.clone());
  service.directory.ground(MEMBER_A, ground);

  let (status, refused) = service
    .member(
      MEMBER_A,
      Method::POST,
      "/libraries",
      Some(json!({ "path": outside.to_string_lossy(), "realm": "mine" })),
    )
    .await;
  assert_eq!((status, refused["code"].as_str()), (403, Some("forbidden")), "{refused}");
  let said = refused["error"].as_str().unwrap_or_default();
  assert!(
    said.contains(&*home.to_string_lossy()) && said.contains("room-4 and 2 more"),
    "{refused}"
  );
  assert!(!said.contains("room-5") && !said.contains("not-made"), "{refused}");
  let (status, refused) = service
    .member(
      MEMBER_B,
      Method::POST,
      "/libraries",
      Some(json!({ "path": inside.to_string_lossy(), "realm": "mine" })),
    )
    .await;
  assert_eq!(
    (status, refused["code"].as_str()),
    (403, Some("forbidden")),
    "another's ground: {refused}"
  );
  assert!(
    !refused.to_string().contains("room-"),
    "no folder of another account is named: {refused}"
  );

  let (status, made) = service
    .member(
      MEMBER_A,
      Method::POST,
      "/libraries",
      Some(json!({ "path": inside.to_string_lossy(), "realm": "mine" })),
    )
    .await;
  assert_eq!(status, 201, "{made}");
  let id = made["id"].as_i64().unwrap();
  let object = format!("theater/library:{id}");
  assert_eq!(service.directory.on(&object), [(format!("user:{MEMBER_A}"), "owner".to_owned())]);

  let path = format!("/libraries/{id}");
  let (status, _) = service.member(MEMBER_B, Method::PATCH, &path, Some(json!({ "name": "Taken" }))).await;
  assert_eq!(status, 404, "another account reads no library of mine");
  service.directory.grant(&format!("user:{MEMBER_B}"), "viewer", &object);
  let (status, _) = service.member(MEMBER_B, Method::PATCH, &path, Some(json!({ "name": "Taken" }))).await;
  assert_eq!(status, 403, "a viewer changes nothing");
  service.directory.grant(&format!("user:{MEMBER_B}"), "editor", &object);
  service.directory.ground(MEMBER_A, vec![outside.clone()]);
  let scan = format!("{path}/scans");
  let (status, refused) = service.member(MEMBER_B, Method::POST, &scan, None).await;
  assert_eq!(status, 403, "{refused}");
  assert!(
    !refused.to_string().contains(&*outside.to_string_lossy()),
    "not the owner's folders: {refused}"
  );
  let (status, refused) = service.member(MEMBER_A, Method::POST, &scan, None).await;
  assert_eq!(status, 403, "{refused}");
  assert!(refused.to_string().contains(&*outside.to_string_lossy()), "{refused}");
  let (status, _) = service.member(MEMBER_A, Method::DELETE, &path, None).await;
  assert_eq!(status, 204);
  service.stop().await;
  let _ = std::fs::remove_dir_all(home);
  let _ = std::fs::remove_dir_all(outside);
}

#[tokio::test]
async fn the_start_writes_the_relations_rows_made_before_carry() {
  let mut service = Service::start().await;
  let insert = "INSERT INTO titles (realm, owner, creator, name, kind, created_at, changed_at) \
                VALUES ($1, $2, $3, $4, 'show', 1, 1) RETURNING id";
  let theirs: i64 = sqlx::query_scalar(insert)
    .bind("mine")
    .bind(MEMBER_B)
    .bind(MEMBER_B)
    .bind("Theirs")
    .fetch_one(&service.pool)
    .await
    .unwrap();
  let traceless: i64 = sqlx::query_scalar(insert)
    .bind("organization")
    .bind("")
    .bind("")
    .bind("Nobody's")
    .fetch_one(&service.pool)
    .await
    .unwrap();

  // One row of every other kind, each recording its account as the rows of an install from before carry it.
  let episode = service.seed_episode(theirs, 1, 1000, 10).await;
  let library: i64 = sqlx::query_scalar(
    "INSERT INTO libraries (realm, owner, creator, name, path, created_at) \
     VALUES ('organization', '', $1, 'Shelf', '/a-library-folder', 1) RETURNING id",
  )
  .bind(MEMBER_A)
  .fetch_one(&service.pool)
  .await
  .unwrap();
  let indexed: i64 = sqlx::query_scalar(
    "INSERT INTO titles (realm, owner, creator, name, kind, created_at, changed_at, library_id) \
     VALUES ('organization', '', '', 'Indexed', 'show', 1, 1, $1) RETURNING id",
  )
  .bind(library)
  .fetch_one(&service.pool)
  .await
  .unwrap();
  let playlist: i64 = sqlx::query_scalar(
    "INSERT INTO playlists (realm, owner, creator, name, created_at, changed_at) \
     VALUES ('mine', $1, $1, 'Run', 1, 1) RETURNING id",
  )
  .bind(MEMBER_A)
  .fetch_one(&service.pool)
  .await
  .unwrap();
  let subtitle: i64 = sqlx::query_scalar(
    "INSERT INTO subtitles (episode_id, language, format, file_name, cue_count, creator, created_at) \
     VALUES ($1, 'en', 'srt', 'a.srt', 1, $2, 1) RETURNING id",
  )
  .bind(episode)
  .bind(MEMBER_B)
  .fetch_one(&service.pool)
  .await
  .unwrap();
  sqlx::query("INSERT INTO shares (token, episode_id, creator, created_at) VALUES ('abc', $1, $2, 1)")
    .bind(episode)
    .bind(MEMBER_B)
    .execute(&service.pool)
    .await
    .unwrap();
  // An account the account service holds no user for: its row stays unowned, unmarked, and is tried again.
  service.directory.forget(GONE);
  let gone: i64 = sqlx::query_scalar(
    "INSERT INTO playlists (realm, owner, creator, name, created_at, changed_at) \
     VALUES ('mine', $1, $1, 'Left', 1, 1) RETURNING id",
  )
  .bind(GONE)
  .fetch_one(&service.pool)
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO grants (episode_id, account, permission, grantor, granted_at) VALUES ($1, $2, 'read', $3, 1)",
  )
  .bind(episode)
  .bind(MEMBER_A)
  .bind(MEMBER_B)
  .execute(&service.pool)
  .await
  .unwrap();

  service.restart().await;
  let object = format!("theater/title:{theirs}");
  let grant = format!("theater/episode:{episode}");
  service.until(async |service| !service.directory.on(&grant).is_empty()).await;
  assert_eq!(service.directory.on(&object), [(format!("user:{MEMBER_B}"), "owner".to_owned())]);
  let held_by_a = [
    (format!("unit:{COMPANY}"), "viewer".to_owned()),
    (format!("user:{MEMBER_A}"), "owner".to_owned()),
  ];
  assert_eq!(service.directory.on(&format!("theater/library:{library}")), held_by_a);
  assert_eq!(
    service.directory.on(&format!("theater/title:{indexed}")),
    held_by_a,
    "a library's title that records no account is owned as its library is"
  );
  assert_eq!(
    service.directory.on(&format!("theater/playlist:{playlist}")),
    [(format!("user:{MEMBER_A}"), "owner".to_owned())]
  );
  assert_eq!(
    service.directory.on(&format!("theater/subtitle:{subtitle}")),
    [(format!("user:{MEMBER_B}"), "owner".to_owned())]
  );
  assert_eq!(
    service.directory.on("theater/share:616263"),
    [(format!("user:{MEMBER_B}"), "owner".to_owned())],
    "a link stands as its token's bytes in hex"
  );
  assert_eq!(service.directory.on(&grant), [(format!("user:{MEMBER_A}"), "viewer".to_owned())]);
  let (status, _) = service.member(MEMBER_B, Method::GET, &format!("/titles/{theirs}"), None).await;
  assert_eq!(status, 200);
  assert!(
    service.directory.on(&format!("theater/title:{traceless}")).is_empty(),
    "a row with no account behind it is written nothing"
  );
  let (status, _) = service.member(MEMBER_A, Method::GET, &format!("/titles/{traceless}"), None).await;
  assert_eq!(status, 404, "and stays out of everyone's reach");
  let gone = format!("theater/playlist:{gone}");
  assert!(
    service.directory.on(&gone).is_empty(),
    "an account the account service does not hold owns nothing"
  );
  let marked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM relation_marks WHERE mark = $1)")
    .bind(&gone)
    .fetch_one(&service.pool)
    .await
    .unwrap();
  assert!(!marked, "and its row is asked again at the next start");
  service.stop().await;
}

#[test]
fn an_account_service_named_nowhere_stops_the_start_naming_what_is_missing() {
  let root = scratch();
  let refused = AccountService::read(&root).unwrap_err();
  assert!(refused.contains("WEB_ADDRESS") && refused.contains("env/web.env"), "{refused}");
  std::fs::create_dir_all(root.join("env")).unwrap();
  std::fs::write(root.join("env/web.env"), "WEB_ADDRESS=http://127.0.0.1:1\n").unwrap();
  let refused = AccountService::read(&root).unwrap_err();
  assert!(refused.contains("WEB_TOKEN"), "{refused}");
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_env_file_that_stands_and_does_not_read_stops_the_start_naming_the_file() {
  let root = scratch();
  std::fs::create_dir_all(root.join("env")).unwrap();
  std::fs::write(root.join("env/web.env"), "WEB_ADDRESS=http://x\n(not a line\n").unwrap();
  let refused = AccountService::read(&root).unwrap_err();
  assert!(refused.contains("env/web.env") && refused.contains("could not be read"), "{refused}");
  std::fs::write(root.join("env/receiver.env"), "(not a line\n").unwrap();
  let named = Settings::read(&root, Some(Default::default())).unwrap();
  let refused = Receiver::new(&named.receiver, &root).unwrap_err();
  assert!(refused.contains("env/receiver.env"), "{refused}");
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_receiver_named_nowhere_stops_the_start_naming_what_is_missing() {
  let root = scratch();
  std::fs::create_dir_all(root.join("env")).unwrap();
  let named = Settings::read(&root, Some(Default::default())).unwrap();
  let refused = Receiver::new(&named.receiver, &root).unwrap_err();
  assert!(
    refused.contains("RECEIVER_ADDRESS") && refused.contains("env/receiver.env"),
    "{refused}"
  );
  std::fs::write(root.join("env/receiver.env"), "RECEIVER_ADDRESS=http://127.0.0.1:1\n").unwrap();
  let refused = Receiver::new(&named.receiver, &root).unwrap_err();
  assert!(refused.contains("RECEIVER_TOKEN"), "{refused}");
  let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_data_root_the_settings_and_the_home_both_leave_unnamed_is_refused() {
  let root = scratch();
  let mut settings = Settings::read(&root, Some(Default::default())).unwrap();
  settings.server.data_root = root.clone();
  assert_eq!(settings.data_root().unwrap(), root);
  settings.server.data_root = std::path::PathBuf::new();
  let refused = settings.data_root_in(None).unwrap_err();
  assert!(refused.contains("data_root") && refused.contains("HOME"), "{refused}");
  let _ = std::fs::remove_dir_all(root);
}
