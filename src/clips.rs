//! A clip filed into the file root, an upload's, a path's and a burn's alike: its row, its file moved into the
//! episode's folder, and the row's path and size.

use std::path::{Path, PathBuf};

use sqlx::Row;

use crate::app::{App, modified_ms};
use crate::error::ApiError;
use crate::wire::{BurnedFrom, now_ms};

/// What a clip's row is made with.
pub struct NewClip<'a> {
  pub title_id: i64,
  pub season: Option<i32>,
  pub number: Option<i32>,
  pub name: &'a str,
  pub label: &'a str,
  pub file_name: &'a str,
  pub media_type: &'a str,
  pub creator: &'a str,
  /// What it was burned from, for a burn's.
  pub burned_from: Option<BurnedFrom>,
}

/// The file at `from` filed as a clip: its episode's id and where the file now stands. No row is left where the
/// file could not be moved.
pub async fn file(app: &App, clip: NewClip<'_>, from: &Path) -> Result<(i64, PathBuf), ApiError> {
  let row = sqlx::query(
    "INSERT INTO episodes (title_id, kind, season, number, name, label, path, file_name, media_type, byte_count, \
     modified_at, burned_episode, burned_subtitle, creator, created_at, changed_at) \
     VALUES ($1, 'clip', $2, $3, $4, $5, '', $6, $7, 0, 0, $8, $9, $10, $11, $11) RETURNING id",
  )
  .bind(clip.title_id)
  .bind(clip.season)
  .bind(clip.number)
  .bind(clip.name)
  .bind(clip.label)
  .bind(clip.file_name)
  .bind(clip.media_type)
  .bind(clip.burned_from.as_ref().map(|from| from.episode_id))
  .bind(clip.burned_from.as_ref().map(|from| from.subtitle_id))
  .bind(clip.creator)
  .bind(now_ms())
  .fetch_one(&app.pool)
  .await?;
  let id: i64 = row.try_get("id")?;
  let folder = app.episode_folder(id);
  let path = folder.join(clip.file_name);
  let (size, modified) = match move_to(from, &folder, &path).await {
    Ok(moved) => moved,
    Err(why) => {
      let _ = sqlx::query("DELETE FROM episodes WHERE id = $1").bind(id).execute(&app.pool).await;
      return Err(ApiError::failed(why));
    }
  };
  sqlx::query("UPDATE episodes SET path = $2, byte_count = $3, modified_at = $4 WHERE id = $1")
    .bind(id)
    .bind(path.to_string_lossy().as_ref())
    .bind(size)
    .bind(modified)
    .execute(&app.pool)
    .await?;
  Ok((id, path))
}

/// A file moved to `to` in `folder`: its size and modification time.
async fn move_to(from: &Path, folder: &Path, to: &Path) -> Result<(i64, i64), String> {
  tokio::fs::create_dir_all(folder)
    .await
    .map_err(|why| format!("{} could not be made: {why}", folder.display()))?;
  if tokio::fs::rename(from, to).await.is_err() {
    tokio::fs::copy(from, to)
      .await
      .map_err(|why| format!("{} could not be filed: {why}", to.display()))?;
    let _ = tokio::fs::remove_file(from).await;
  }
  let metadata = tokio::fs::metadata(to).await.map_err(|why| format!("{}: {why}", to.display()))?;
  Ok((metadata.len() as i64, modified_ms(&metadata)))
}
