//! A subtitle written into an episode's picture (`docs/api.md`, 「Burns」): ffmpeg run in the background with no
//! clock bound, its output filed as a `clip` episode under the same title.

use std::path::Path;
use std::sync::Arc;

use sqlx::Row;

use crate::app::{App, remove_folder};
use crate::clips::{self, NewClip};
use crate::error::ApiError;
use crate::scan::{read_file, write_read};
use crate::store;
use crate::subtitles::decode;
use crate::wire::{Burn, BurnedFrom, SubtitleFormat, now_ms};

/// The file a subtitle's original is kept as, in its folder.
pub fn original_name(format: SubtitleFormat) -> String {
  format!("original.{}", format.word())
}

/// A burn started: its row made and its work run in the background.
pub async fn start(app: &Arc<App>, episode: i64, subtitle: i64, creator: String) -> Result<Burn, ApiError> {
  let row = sqlx::query(
    "INSERT INTO burns (episode_id, subtitle_id, state, creator, started_at) VALUES ($1, $2, 'running', $3, $4) \
     RETURNING id",
  )
  .bind(episode)
  .bind(subtitle)
  .bind(&creator)
  .bind(now_ms())
  .fetch_one(&app.pool)
  .await?;
  let id: i64 = row.try_get("id")?;
  let burn = store::burn(&app.pool, id)
    .await?
    .ok_or_else(|| ApiError::failed("the burn was not kept"))?;
  let standing = store::episode(&app.pool, episode, None)
    .await?
    .map(|stored| stored.standing)
    .ok_or_else(|| ApiError::not_found("No episode stands there."))?;
  app.publish("burn.running", &burn, &standing);
  let app = Arc::clone(app);
  tokio::spawn(async move {
    let ended = run(&app, id, episode, subtitle, &creator).await;
    let (state, clip, error) = match ended {
      Ok(clip) => ("finished", Some(clip), None),
      Err(why) => {
        eprintln!("bmo-theater: the burn {id} failed: {why}");
        ("failed", None, Some(why))
      }
    };
    remove_folder(&app.burn_folder(id)).await;
    let _ =
      sqlx::query("UPDATE burns SET state = $2, clip_id = $3, error = $4, ended_at = $5 WHERE id = $1")
        .bind(id)
        .bind(state)
        .bind(clip)
        .bind(error)
        .bind(now_ms())
        .execute(&app.pool)
        .await;
    if let Ok(Some(burn)) = store::burn(&app.pool, id).await {
      app.publish(&format!("burn.{state}"), &burn, &standing);
    }
  });
  Ok(burn)
}

/// The subtitle the burn reads, written in its work folder in UTF-8: the ASS original, which keeps its styles,
/// or the WebVTT. Its file name in the folder.
async fn subtitle_file(
  app: &App,
  work: &Path,
  subtitle: i64,
  format: SubtitleFormat,
) -> Result<String, String> {
  let folder = app.subtitle_folder(subtitle);
  let (from, name) = match format {
    SubtitleFormat::Ass => (folder.join(original_name(format)), "subtitle.ass"),
    _ => (app.vtt_path(subtitle), "subtitle.vtt"),
  };
  let bytes = tokio::fs::read(&from)
    .await
    .map_err(|why| format!("{} could not be read: {why}", from.display()))?;
  tokio::fs::write(work.join(name), decode(&bytes))
    .await
    .map_err(|why| format!("the burn's subtitle could not be written: {why}"))?;
  Ok(name.to_owned())
}

/// One burn run to its end: the clip it filed.
async fn run(app: &Arc<App>, id: i64, episode: i64, subtitle: i64, creator: &str) -> Result<i64, String> {
  let fault = |why: sqlx::Error| format!("the database failed: {why}");
  let source = store::episode(&app.pool, episode, None)
    .await
    .map_err(fault)?
    .ok_or("the episode is gone")?;
  let subtitle_row = store::subtitle(&app.pool, subtitle)
    .await
    .map_err(fault)?
    .ok_or("the subtitle is gone")?;
  let work = app.burn_folder(id);
  tokio::fs::create_dir_all(&work)
    .await
    .map_err(|why| format!("{} could not be made: {why}", work.display()))?;
  let name = subtitle_file(app, &work, subtitle, subtitle_row.format).await?;
  crate::media::burn(&app.settings.media, Path::new(&source.path), &work, &name).await?;

  let label = if subtitle_row.label.is_empty() { &subtitle_row.language } else { &subtitle_row.label };
  let stem = crate::names::stem(&source.episode.file_name);
  let file_name = format!("{stem}.mp4");
  let new = NewClip {
    title_id: source.episode.title_id,
    season: None,
    number: None,
    name: &source.episode.name,
    label: &format!("burned: {label}"),
    file_name: &file_name,
    media_type: "video/mp4",
    creator,
    burned_from: Some(BurnedFrom {
      episode_id: episode,
      subtitle_id: subtitle,
    }),
  };
  let (clip, path) = clips::file(app, new, &work.join("output.mp4")).await.map_err(|why| why.error)?;
  let (probe, poster) = read_file(app, clip, &path).await;
  write_read(app, clip, &probe, poster).await.map_err(fault)?;
  if let Ok(Some(stored)) = store::episode(&app.pool, clip, None).await {
    app.publish("episode.created", &stored.episode, &stored.standing);
  }
  Ok(clip)
}
