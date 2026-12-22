//! Each entry of the tool as the calls of theater routes it makes, and the lines its answer reads as.

use reqwest::Method;
use serde::Serialize;
use serde_json::{Value, json};

use super::ground::Acting;
use super::{Answer, Reach, call};

/// `theater_titles`: the titles a realm, a kind and a part of the name leave.
pub(super) async fn titles(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let mut query = Vec::new();
  if let Some(realm) = text(arguments, "realm") {
    query.push(("realm", realm.to_owned()));
  }
  if let Some(kind) = text(arguments, "kind") {
    query.push(("kind", kind.to_owned()));
  }
  if let Some(part) = text(arguments, "query") {
    query.push(("q", part.to_owned()));
  }
  let page = call(service, Method::GET, "/titles", &query, None).await?;
  let lines = page["items"]
    .as_array()
    .map(|items| items.iter().map(title_line).collect())
    .unwrap_or_default();
  Ok(Answer::reading(lines, page))
}

/// `theater_show`: a title with its episodes, or an episode with its subtitles.
pub(super) async fn show(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  if let Some(id) = number(arguments, "titleId") {
    let title = call(service, Method::GET, &format!("/titles/{id}"), &[], None).await?;
    let episodes = call(service, Method::GET, &format!("/titles/{id}/episodes"), &[], None).await?;
    let mut lines = vec![title_line(&title)];
    if let Some(description) = title["description"].as_str().filter(|text| !text.is_empty()) {
      lines.push(description.to_owned());
    }
    lines.extend(episodes["items"].as_array().into_iter().flatten().map(episode_line));
    let mut structured = title.clone();
    structured["episodes"] = episodes["items"].clone();
    return Ok(Answer::reading(lines, structured));
  }
  let id =
    needed(arguments, "episodeId").map_err(|_| "titleId or episodeId names what to show".to_owned())?;
  let episode = call(service, Method::GET, &format!("/episodes/{id}"), &[], None).await?;
  let subtitles = call(service, Method::GET, &format!("/episodes/{id}/subtitles"), &[], None).await?;
  let mut lines = vec![episode_line(&episode)];
  for subtitle in subtitles["items"].as_array().into_iter().flatten() {
    lines.push(format!(
      "subtitle {} · {} · {} · {} cues",
      subtitle["id"],
      subtitle["language"].as_str().unwrap_or(""),
      subtitle["format"].as_str().unwrap_or(""),
      subtitle["cueCount"]
    ));
  }
  let mut structured = episode.clone();
  structured["subtitles"] = subtitles["items"].clone();
  Ok(Answer::reading(lines, structured))
}

/// `theater_file`: a local video filed under a title, shared where asked.
pub(super) async fn file(
  service: &Reach<'_>,
  acting: &Acting,
  arguments: &Value,
) -> Result<Answer, String> {
  let path = text(arguments, "path").ok_or("path is the local video file")?;
  // The video is opened beneath the caller's own ground before anything is asked of the service, so a path
  // beyond it neither makes a title nor reaches the service (`ground`).
  let video = acting.ground()?.handed(path)?;
  let title = title_for(service, arguments).await?;
  let id = title["id"].as_i64().ok_or("the title has no id")?;
  let body = filed_body(video, arguments, ["name", "label"]);
  let episode = call(service, Method::POST, &format!("/titles/{id}/episodes"), &[], Some(&body)).await?;
  let mut lines = vec![format!("Filed under {}.", title_line(&title)), episode_line(&episode)];
  let mut structured = episode.clone();
  if arguments["share"] == true {
    let share =
      call(service, Method::POST, "/shares", &[], Some(&json!({ "episodeId": episode["id"] }))).await?;
    match share["url"].as_str() {
      Some(url) => lines.push(format!("Share link: {url}")),
      None => lines.push(format!("Share token: {}", share["token"].as_str().unwrap_or(""))),
    }
    structured["share"] = share;
  }
  Ok(Answer::reading(lines, structured))
}

/// `theater_work_rename`: a work's name, and its label where one is given.
pub(super) async fn work_rename(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let id = needed(arguments, "episodeId")?;
  let name = text(arguments, "name").ok_or("name is the work's new name")?;
  let mut body = json!({ "name": name });
  if let Some(label) = text(arguments, "label") {
    body["label"] = json!(label);
  }
  let episode = call(service, Method::PATCH, &format!("/episodes/{id}"), &[], Some(&body)).await?;
  Ok(Answer::reading(vec![format!("Renamed work {id}."), episode_line(&episode)], episode))
}

/// `theater_work_move`: a work moved under a title, or added to a playlist.
pub(super) async fn work_move(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let id = needed(arguments, "episodeId")?;
  match (number(arguments, "titleId"), number(arguments, "playlistId")) {
    (Some(title_id), None) => {
      let body = json!({ "titleId": title_id });
      let episode = call(service, Method::PATCH, &format!("/episodes/{id}"), &[], Some(&body)).await?;
      Ok(Answer::reading(
        vec![format!("Moved work {id} under title {title_id}."), episode_line(&episode)],
        episode,
      ))
    }
    (None, Some(playlist_id)) => {
      let body = json!({ "episodeIds": [id] });
      let playlist =
        call(service, Method::POST, &format!("/playlists/{playlist_id}/items"), &[], Some(&body)).await?;
      Ok(Answer::reading(
        vec![format!("Added work {id} to playlist {playlist_id}."), playlist_line(&playlist)],
        playlist,
      ))
    }
    _ => Err("episodeId and exactly one of titleId or playlistId names where the work moves".into()),
  }
}

/// `theater_work_delete`.
pub(super) async fn work_delete(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let id = needed(arguments, "episodeId")?;
  call(service, Method::DELETE, &format!("/episodes/{id}"), &[], None).await?;
  Ok(Answer::reading(vec![format!("Deleted work {id}.")], json!({ "id": id })))
}

/// `theater_playlist_remove`: a work taken out of a playlist, at the place named where one is.
pub(super) async fn playlist_remove(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let playlist_id = needed(arguments, "playlistId")?;
  let episode_id = needed(arguments, "episodeId")?;
  let playlist = call(service, Method::GET, &format!("/playlists/{playlist_id}"), &[], None).await?;
  let order = playlist["episodeIds"].as_array().cloned().unwrap_or_default();
  let at = match number(arguments, "at") {
    Some(at) if at >= 0 => {
      let at = at as usize;
      if order.get(at).and_then(Value::as_i64) != Some(episode_id) {
        return Err(format!("No work {episode_id} stands at place {at} in playlist {playlist_id}."));
      }
      at
    }
    Some(_) => return Err("at is a place from 0".to_owned()),
    None => order
      .iter()
      .position(|one| one.as_i64() == Some(episode_id))
      .ok_or_else(|| format!("Playlist {playlist_id} does not hold work {episode_id}."))?,
  };
  let mut remaining = order;
  remaining.remove(at);
  let changed = call(
    service,
    Method::PATCH,
    &format!("/playlists/{playlist_id}"),
    &[],
    Some(&json!({ "episodeIds": remaining })),
  )
  .await?;
  Ok(Answer::reading(
    vec![
      format!("Removed work {episode_id} from playlist {playlist_id}."),
      playlist_line(&changed),
    ],
    changed,
  ))
}

/// `theater_subtitle_add`: a local subtitle file added to an episode.
pub(super) async fn subtitle_add(
  service: &Reach<'_>,
  acting: &Acting,
  arguments: &Value,
) -> Result<Answer, String> {
  let id = needed(arguments, "episodeId")?;
  let path = text(arguments, "path").ok_or("path is the local subtitle file")?;
  // The subtitle file is opened beneath the caller's own ground before anything is asked of the service
  // (`ground`).
  let subtitle = acting.ground()?.handed(path)?;
  let body = filed_body(subtitle, arguments, ["language", "label"]);
  let subtitle =
    call(service, Method::POST, &format!("/episodes/{id}/subtitles"), &[], Some(&body)).await?;
  let line = format!(
    "Added subtitle {} ({}, {} cues) to episode {id}.",
    subtitle["id"],
    subtitle["language"].as_str().unwrap_or(""),
    subtitle["cueCount"]
  );
  Ok(Answer::reading(vec![line], subtitle))
}

/// `theater_playlist_make`.
pub(super) async fn playlist_make(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let name = text(arguments, "name").ok_or("name is the playlist's name")?;
  let body = json!({
    "realm": realm_of(arguments)?,
    "name": name,
    "episodeIds": arguments.get("episodeIds").cloned().unwrap_or(json!([])),
  });
  let playlist = call(service, Method::POST, "/playlists", &[], Some(&body)).await?;
  Ok(Answer::reading(vec![playlist_line(&playlist)], playlist))
}

/// `theater_playlist_add`.
pub(super) async fn playlist_add(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let id = needed(arguments, "playlistId")?;
  let mut body = json!({ "episodeIds": arguments.get("episodeIds").cloned().unwrap_or(json!([])) });
  if let Some(at) = number(arguments, "at") {
    body["at"] = json!(at);
  }
  let playlist = call(service, Method::POST, &format!("/playlists/{id}/items"), &[], Some(&body)).await?;
  Ok(Answer::reading(vec![playlist_line(&playlist)], playlist))
}

/// `theater_progress`: how far a playlist or a title is watched.
pub(super) async fn progress(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let path = match (number(arguments, "playlistId"), number(arguments, "titleId")) {
    (Some(id), _) => format!("/playlists/{id}/progress"),
    (None, Some(id)) => format!("/titles/{id}/progress"),
    _ => return Err("playlistId or titleId names what to read".into()),
  };
  let progress = call(service, Method::GET, &path, &[], None).await?;
  let items = progress["items"].as_array().cloned().unwrap_or_default();
  let mut lines = vec![format!("{} of {} watched.", progress["doneCount"], items.len())];
  match progress["next"].as_i64() {
    Some(next) => lines.push(format!(
      "Next: episode {next}, from {}.",
      clock(progress["nextSeconds"].as_f64().map(|seconds| (seconds * 1000.0) as i64))
    )),
    None => lines.push("Nothing is left to watch.".to_owned()),
  }
  for item in &items {
    let state = if item["done"] == true {
      "watched".to_owned()
    } else {
      format!("at {}", clock(item["seconds"].as_f64().map(|seconds| (seconds * 1000.0) as i64)))
    };
    lines.push(format!(
      "episode {} · {state} of {}",
      item["episodeId"],
      clock(item["durationMs"].as_i64())
    ));
  }
  Ok(Answer::reading(lines, progress))
}

/// `theater_burn`: a burn started.
pub(super) async fn burn(service: &Reach<'_>, arguments: &Value) -> Result<Answer, String> {
  let id = needed(arguments, "episodeId")?;
  let subtitle = needed(arguments, "subtitleId")?;
  let burn = call(
    service,
    Method::POST,
    &format!("/episodes/{id}/burns"),
    &[],
    Some(&json!({ "subtitleId": subtitle })),
  )
  .await?;
  let line = format!(
    "Burn {} started; the burned video is filed as a clip under the same title when it ends.",
    burn["id"]
  );
  Ok(Answer::reading(vec![line], burn))
}

/// The body a path is filed with: the path, and each of `fields` the arguments hold words for.
fn filed_body(path: impl Serialize, arguments: &Value, fields: [&str; 2]) -> Value {
  let mut body = json!({ "path": path });
  for field in fields {
    if let Some(value) = text(arguments, field) {
      body[field] = json!(value);
    }
  }
  body
}

fn text<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
  arguments[name].as_str().map(str::trim).filter(|value| !value.is_empty())
}

fn number(arguments: &Value, name: &str) -> Option<i64> {
  arguments[name].as_i64()
}

fn needed(arguments: &Value, name: &str) -> Result<i64, String> {
  number(arguments, name).ok_or_else(|| format!("{name} is required"))
}

/// A duration in milliseconds as minutes and seconds.
fn clock(ms: Option<i64>) -> String {
  match ms {
    Some(ms) => format!("{}:{:02}", ms / 60_000, ms / 1000 % 60),
    None => "?".to_owned(),
  }
}

/// One title as one line.
fn title_line(title: &Value) -> String {
  format!(
    "title {} · {} · {} · {} · {} episodes",
    title["id"],
    title["name"].as_str().unwrap_or(""),
    title["kind"].as_str().unwrap_or(""),
    title["realm"].as_str().unwrap_or(""),
    title["episodeCount"],
  )
}

/// One episode as one line.
fn episode_line(episode: &Value) -> String {
  let numbers = match (episode["season"].as_i64(), episode["number"].as_i64()) {
    (Some(season), Some(number)) => format!("S{season:02}E{number:02} "),
    (None, Some(number)) => format!("E{number:02} "),
    _ => String::new(),
  };
  let mut line = format!(
    "episode {} · {numbers}{} · {}",
    episode["id"],
    episode["name"].as_str().unwrap_or(""),
    clock(episode["durationMs"].as_i64())
  );
  if let Some(label) = episode["label"].as_str().filter(|label| !label.is_empty()) {
    line.push_str(&format!(" · {label}"));
  }
  if episode["position"]["done"] == true {
    line.push_str(" · watched");
  } else if let Some(seconds) = episode["position"]["seconds"].as_f64() {
    line.push_str(&format!(" · watched to {}", clock(Some((seconds * 1000.0) as i64))));
  }
  if episode["available"] == false {
    line.push_str(" · file missing");
  }
  line
}

fn realm_of(arguments: &Value) -> Result<&str, String> {
  match text(arguments, "realm").unwrap_or("mine") {
    realm @ ("mine" | "organization") => Ok(realm),
    _ => Err("realm is mine or organization".into()),
  }
}

/// The title a filing names: by id, else by its exact name in the realm, made as a clip title where none bears it.
async fn title_for(service: &Reach<'_>, arguments: &Value) -> Result<Value, String> {
  if let Some(id) = number(arguments, "titleId") {
    return call(service, Method::GET, &format!("/titles/{id}"), &[], None).await;
  }
  let name = text(arguments, "title").ok_or("titleId or title names the title")?;
  let realm = realm_of(arguments)?;
  let query = [("realm", realm.to_owned()), ("q", name.to_owned()), ("limit", "1000".to_owned())];
  let page = call(service, Method::GET, "/titles", &query, None).await?;
  if let Some(found) = page["items"]
    .as_array()
    .and_then(|items| items.iter().find(|title| title["name"].as_str() == Some(name)))
  {
    return Ok(found.clone());
  }
  call(
    service,
    Method::POST,
    "/titles",
    &[],
    Some(&json!({ "realm": realm, "name": name, "kind": "clip" })),
  )
  .await
}

fn playlist_line(playlist: &Value) -> String {
  format!(
    "playlist {} · {} · {} · {} episodes · {}",
    playlist["id"],
    playlist["name"].as_str().unwrap_or(""),
    playlist["realm"].as_str().unwrap_or(""),
    playlist["episodeIds"].as_array().map(Vec::len).unwrap_or_default(),
    clock(playlist["durationMs"].as_i64())
  )
}
