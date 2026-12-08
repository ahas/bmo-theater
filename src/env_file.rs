//! The env files other units' installs write under the data root, each naming a road the theater takes.

use std::collections::BTreeMap;
use std::path::Path;

/// An env file's variables; none where it does not stand or does not read.
pub fn read(path: &Path) -> BTreeMap<String, String> {
  dotenvy::from_path_iter(path)
    .map(|lines| lines.filter_map(Result::ok).collect())
    .unwrap_or_default()
}
