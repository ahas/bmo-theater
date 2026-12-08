//! The account service's relations as the ground of every standing (docs/design.md, 「Who reads and changes」):
//! a member made is written owned, a call is refused while the relations cannot be read, a library stands only
//! inside its creator's own ground, and the start writes what rows made before carry.

use reqwest::Method;
use serde_json::json;

use crate::support::{MEMBER_A, MEMBER_B, Service, scratch};

#[tokio::test]
async fn a_member_route_is_refused_while_the_account_service_does_not_answer() {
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
  let (_, titles) = service.member(MEMBER_A, Method::GET, "/titles", None).await;
  assert_eq!(titles["items"].as_array().map(Vec::len), Some(1), "a title refused unmade left no row");
  service.stop().await;
}

#[tokio::test]
async fn a_library_stands_only_inside_its_creators_own_ground() {
  let service = Service::start().await;
  let home = scratch();
  let inside = home.join("videos");
  std::fs::create_dir_all(&inside).unwrap();
  let outside = scratch();
  service.directory.ground(MEMBER_A, vec![home.clone()]);

  let (status, refused) = service
    .member(
      MEMBER_A,
      Method::POST,
      "/libraries",
      Some(json!({ "path": outside.to_string_lossy(), "realm": "mine" })),
    )
    .await;
  assert_eq!((status, refused["code"].as_str()), (403, Some("forbidden")), "{refused}");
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

  service.restart().await;
  let object = format!("theater/title:{theirs}");
  service.until(async |service| !service.directory.on(&object).is_empty()).await;
  assert_eq!(service.directory.on(&object), [(format!("user:{MEMBER_B}"), "owner".to_owned())]);
  let (status, _) = service.member(MEMBER_B, Method::GET, &format!("/titles/{theirs}"), None).await;
  assert_eq!(status, 200);
  assert!(
    service.directory.on(&format!("theater/title:{traceless}")).is_empty(),
    "a row with no account behind it is written nothing"
  );
  let (status, _) = service.member(MEMBER_A, Method::GET, &format!("/titles/{traceless}"), None).await;
  assert_eq!(status, 404, "and stays out of everyone's reach");
  service.stop().await;
}
