//! The OpenAPI document: the committed one is what the code generates, each tool entry calls a route it states,
//! and each entry's input is the schema the tool's folder places.

use bmo_theater::openapi::{openapi, openapi_json};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn the_committed_document_is_the_generated_one() {
  let committed = std::fs::read_to_string(format!("{ROOT}/docs/openapi.json")).unwrap_or_default();
  assert!(
    committed == openapi_json(),
    "docs/openapi.json differs from what the code generates; write it again with `bmo-theater openapi`"
  );
}

#[test]
fn the_document_states_the_version_the_events_and_the_tools() {
  let document = openapi();
  assert_eq!(document["info"]["version"], env!("CARGO_PKG_VERSION"));
  assert_eq!(document["x-events"].as_array().unwrap().len(), bmo_theater::events::KINDS.len());

  let manifest: toml::Table = std::fs::read_to_string(format!("{ROOT}/tools/theater/tool.toml"))
    .unwrap()
    .parse()
    .unwrap();
  let entries = manifest["entry"].as_array().unwrap();
  let tools = document["x-tools"].as_array().unwrap();
  assert_eq!(tools.len(), entries.len());
  for (tool, entry) in tools.iter().zip(entries) {
    assert_eq!(tool["name"].as_str(), entry["name"].as_str());
    assert_eq!(tool["namespace"].as_str(), entry["namespace"].as_str());
    let (method, path) = tool["route"].as_str().unwrap().split_once(' ').unwrap();
    assert!(
      document["paths"][path].get(method.to_lowercase()).is_some(),
      "{} calls no route",
      tool["name"]
    );
    let file = entry["input"].as_str().unwrap();
    let placed: serde_json::Value =
      serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/tools/theater/{file}")).unwrap())
        .unwrap();
    assert_eq!(tool["input"], placed, "{file}");
  }
}
