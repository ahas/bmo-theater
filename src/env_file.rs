//! The env files other units' installs write under the data root, each naming a road the theater takes.

use std::collections::BTreeMap;
use std::path::Path;

/// An env file's variables; none where it does not stand, an error naming the file where it stands and does not
/// read.
pub fn read(path: &Path) -> Result<BTreeMap<String, String>, String> {
  if !path.exists() {
    return Ok(BTreeMap::new());
  }
  dotenvy::from_path_iter(path)
    .and_then(|lines| lines.collect())
    .map_err(|why| format!("{} could not be read: {why}", path.display()))
}
