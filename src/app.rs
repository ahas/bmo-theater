//! The service as it runs: its settings, its database, its file root, the events it publishes and the console
//! face it serves.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use bmo_console_face::ConsoleFace;
use serde::Serialize;
use sqlx::PgPool;

use crate::caller::{Caller, Standing};
use crate::error::ApiError;
use crate::events::Events;
use crate::receiver::Receiver;
use crate::relations::{self, AccountService, EDITOR, OWNER, Relations, Tuple, VIEWER};
use crate::settings::Settings;
use crate::wire::Realm;

/// The service's state, shared by every route and task.
pub struct App {
  pub settings: Settings,
  pub pool: PgPool,
  pub events: Events,
  /// The console face, where one is served (`docs/api.md`, 「Console」).
  pub face: Option<ConsoleFace>,
  /// The account service's relation store, the one place who reads and changes a member is answered
  /// (`docs/api.md`, 「Calls the theater makes」).
  pub relations: Relations,
  /// The receiver, asked for a person's own ground.
  pub receiver: Receiver,
}

impl App {
  pub fn new(settings: Settings, pool: PgPool, face: Option<ConsoleFace>) -> Result<Arc<Self>, String> {
    let data_root = settings.data_root()?;
    let relations = Relations::new(AccountService::read(&data_root)?)?.keyed(data_root.clone());
    let receiver = Receiver::new(&settings.receiver, &data_root)?;
    Ok(Arc::new(Self {
      receiver,
      settings,
      pool,
      events: Events::new(),
      face,
      relations,
    }))
  }

  /// Whether the caller holds `relation` on any of `objects`, as the account service answers.
  pub async fn holds(
    &self,
    caller: &Caller,
    relation: &'static str,
    objects: &[&str],
  ) -> Result<bool, ApiError> {
    let subject = caller.subject()?;
    let tuples: Vec<Tuple> = objects
      .iter()
      .map(|object| Tuple {
        subject: subject.clone(),
        relation,
        object: (*object).to_owned(),
      })
      .collect();
    Ok(self.relations.checks(&tuples).await?.into_iter().any(|allowed| allowed))
  }

  /// Whether the caller reads a member standing so: a viewer of its object.
  pub async fn reads(&self, caller: &Caller, standing: &Standing) -> Result<bool, ApiError> {
    self.holds(caller, VIEWER, &[&standing.object]).await
  }

  /// The member read, or `not-found` as if it did not stand.
  pub async fn read<T>(
    &self,
    caller: &Caller,
    found: Option<(T, Standing)>,
    what: &str,
  ) -> Result<(T, Standing), ApiError> {
    match found {
      Some((member, standing)) if self.reads(caller, &standing).await? => Ok((member, standing)),
      Some(_) | None => Err(ApiError::not_found(format!("No {what} stands there."))),
    }
  }

  /// `forbidden` where the caller is no editor of any of `objects`.
  pub async fn may_change_any(
    &self,
    caller: &Caller,
    objects: &[&str],
    what: &str,
  ) -> Result<(), ApiError> {
    if self.holds(caller, EDITOR, objects).await? {
      Ok(())
    } else {
      Err(ApiError::forbidden(format!(
        "The account service names this account no editor of this {what}."
      )))
    }
  }

  /// `forbidden` where the caller is no editor of a member standing so.
  pub async fn may_change(&self, caller: &Caller, standing: &Standing, what: &str) -> Result<(), ApiError> {
    self.may_change_any(caller, &[&standing.object], what).await
  }

  /// The members of a list the caller reads, in their order: one check of the account service for them all.
  pub async fn visible<T>(&self, caller: &Caller, rows: Vec<(T, Standing)>) -> Result<Vec<T>, ApiError> {
    let rows = rows.into_iter().map(|(row, standing)| (row, standing.object)).collect();
    self.visible_objects(caller, rows).await
  }

  /// The rows the caller reads, each named by its object, in their order.
  pub async fn visible_objects<T>(
    &self,
    caller: &Caller,
    rows: Vec<(T, String)>,
  ) -> Result<Vec<T>, ApiError> {
    let subject = caller.subject()?;
    let tuples: Vec<Tuple> = rows
      .iter()
      .map(|(_, object)| Tuple {
        subject: subject.clone(),
        relation: VIEWER,
        object: object.clone(),
      })
      .collect();
    let allowed = self.relations.checks(&tuples).await?;
    Ok(
      rows
        .into_iter()
        .zip(allowed)
        .filter(|(_, allowed)| *allowed)
        .map(|((row, _), _)| row)
        .collect(),
    )
  }

  /// The relations a member standing so is written with: in `mine` its owner owns it; in `organization` its
  /// creator owns it and the creator's company views it. A member with no account behind it has none, and
  /// stays out of everyone's reach until one is named.
  pub async fn tuples_of(&self, standing: &Standing) -> Result<Vec<Tuple>, ApiError> {
    let Some(holder) = relations::user(standing.holder()) else {
      return Ok(Vec::new());
    };
    let mut tuples = vec![Tuple {
      subject: holder,
      relation: OWNER,
      object: standing.object.clone(),
    }];
    if standing.realm == Realm::Organization
      && let Some(company) = self.relations.company(standing.holder()).await?
    {
      tuples.push(Tuple {
        subject: relations::unit(company),
        relation: VIEWER,
        object: standing.object.clone(),
      });
    }
    Ok(tuples)
  }

  /// A new member's relations written, and marked written; `access-unchecked` where the account service does
  /// not take them, and `failed` where the member has no account behind it to own it.
  pub async fn own(&self, standing: &Standing) -> Result<(), ApiError> {
    let tuples = self.tuples_of(standing).await?;
    if tuples.is_empty() {
      return Err(ApiError::failed("the member has no account to own it"));
    }
    self.write_marked(&standing.object, &tuples).await
  }

  /// Relations written, then marked under `mark` so the start's pass passes them over.
  pub async fn write_marked(&self, mark: &str, tuples: &[Tuple]) -> Result<(), ApiError> {
    for tuple in tuples {
      self.relations.write(tuple).await?;
    }
    sqlx::query("INSERT INTO relation_marks (mark) VALUES ($1) ON CONFLICT DO NOTHING")
      .bind(mark)
      .execute(&self.pool)
      .await?;
    Ok(())
  }

  /// Whether `mark` stands, its relations written.
  pub async fn marked(&self, mark: &str) -> Result<bool, ApiError> {
    Ok(
      sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM relation_marks WHERE mark = $1)")
        .bind(mark)
        .fetch_one(&self.pool)
        .await?,
    )
  }

  /// A share link's relation written where it has not been yet, ending where the link ends, and marked so: once,
  /// so that one taken away in the account service stays away.
  pub async fn relate(&self, link: &Tuple, ends: Option<i64>) -> Result<(), ApiError> {
    if self.marked(&link.object).await? {
      return Ok(());
    }
    self.relations.write_until(link, ends).await?;
    self.write_marked(&link.object, &[]).await
  }

  /// The own ground of `account`, as the receiver answers it. An account with no trace stands on no ground.
  pub async fn ground(&self, account: &str) -> Result<Vec<PathBuf>, ApiError> {
    if relations::user(account).is_none() {
      return Ok(Vec::new());
    }
    self.receiver.ground(account.trim()).await
  }

  /// The file root.
  pub fn root(&self) -> &Path {
    &self.settings.files.root
  }

  /// Where an episode's poster frame stands.
  pub fn poster_path(&self, episode: i64) -> PathBuf {
    self.root().join("posters").join(format!("{episode}.jpg"))
  }

  /// The folder a filed or burned episode's file stands in.
  pub fn episode_folder(&self, episode: i64) -> PathBuf {
    self.root().join("episodes").join(episode.to_string())
  }

  /// The folder a subtitle's original and WebVTT stand in.
  pub fn subtitle_folder(&self, subtitle: i64) -> PathBuf {
    self.root().join("subtitles").join(subtitle.to_string())
  }

  /// A subtitle's WebVTT.
  pub fn vtt_path(&self, subtitle: i64) -> PathBuf {
    self.subtitle_folder(subtitle).join("subtitle.vtt")
  }

  /// The folder a burn works in while it runs.
  pub fn burn_folder(&self, burn: i64) -> PathBuf {
    self.root().join("burns").join(burn.to_string())
  }

  /// What was derived for an episode removed: its poster, the folders of its subtitles, and its own folder
  /// where its video was filed there.
  pub async fn remove_derived(&self, episode: i64, filed: bool, subtitles: impl IntoIterator<Item = i64>) {
    if filed {
      remove_folder(&self.episode_folder(episode)).await;
    }
    remove_file(&self.poster_path(episode)).await;
    for subtitle in subtitles {
      remove_folder(&self.subtitle_folder(subtitle)).await;
    }
  }

  /// The folder uploads arrive in.
  pub fn uploads(&self) -> PathBuf {
    self.root().join("uploads")
  }

  /// Why the file root cannot be written, or none.
  pub fn unready(&self) -> Option<String> {
    let probe = self.uploads().join(".ready");
    match std::fs::create_dir_all(self.uploads()).and_then(|()| std::fs::write(&probe, b"")) {
      Ok(()) => {
        let _ = std::fs::remove_file(probe);
        None
      }
      Err(why) => Some(format!("the file root {} cannot be written: {why}", self.root().display())),
    }
  }

  /// One event published for the viewers of the member standing so.
  pub fn publish(&self, kind: &str, data: impl Serialize, standing: &Standing) {
    self.events.publish(kind, data, None, Some(standing.object.clone()));
  }

  /// One event published for one account alone.
  pub fn publish_for(&self, kind: &str, data: impl Serialize, account: &str) {
    self.events.publish(kind, data, Some(account.to_owned()), None);
  }
}

/// Whether `path` stands, or would stand, inside one of the folders of `ground`.
pub fn within(ground: &[PathBuf], path: &Path) -> bool {
  stands_at(path).is_some_and(|stands| {
    ground
      .iter()
      .filter_map(|own| std::fs::canonicalize(own).ok())
      .any(|own| stands.starts_with(own))
  })
}

/// Where `path` stands, its missing end kept as written. None where that end climbs or starts at a link, so a
/// missing file never passes where a standing one is refused.
fn stands_at(path: &Path) -> Option<PathBuf> {
  let (held, resolved) =
    path.ancestors().find_map(|held| Some((held, std::fs::canonicalize(held).ok()?)))?;
  let rest = path.strip_prefix(held).ok()?;
  let linked = rest.components().next().is_some_and(|first| held.join(first).is_symlink());
  let climbs = rest.components().any(|part| part == Component::ParentDir);
  (!linked && !climbs).then(|| resolved.join(rest))
}

/// What a refusal says of the ground: the folders of it that stand, the first few by name.
pub fn may_stand_in(ground: &[PathBuf]) -> String {
  const NAMED: usize = 5;
  let standing: Vec<String> =
    ground.iter().filter(|own| own.is_dir()).map(|own| own.display().to_string()).collect();
  if standing.is_empty() {
    return "No folder of that ground stands yet.".to_owned();
  }
  let named = standing[..standing.len().min(NAMED)].join(", ");
  match standing.len().saturating_sub(NAMED) {
    0 => format!("It may stand in: {named}."),
    more => format!("It may stand in: {named} and {more} more."),
  }
}

/// When a file was last written, in epoch milliseconds; 0 where that is not told.
pub fn modified_ms(metadata: &std::fs::Metadata) -> i64 {
  metadata
    .modified()
    .ok()
    .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
    .map(|at| at.as_millis() as i64)
    .unwrap_or_default()
}

/// A file removed, where it stands; a failure noted and passed over, since what it held is let go of.
pub async fn remove_file(path: &Path) {
  if let Err(why) = tokio::fs::remove_file(path).await
    && why.kind() != std::io::ErrorKind::NotFound
  {
    eprintln!("bmo-theater: {} could not be removed: {why}", path.display());
  }
}

/// A folder removed with what it holds, where it stands.
pub async fn remove_folder(path: &Path) {
  if let Err(why) = tokio::fs::remove_dir_all(path).await
    && why.kind() != std::io::ErrorKind::NotFound
  {
    eprintln!("bmo-theater: {} could not be removed: {why}", path.display());
  }
}
