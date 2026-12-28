#[allow(dead_code)]
mod common;

use common::{Home, expect, json, text};
use serde_json::Value;

fn target<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|target| target["id"] == id)
        .unwrap_or_else(|| panic!("missing target {id}"))
}

#[test]
fn check_json_has_targets_items_totals_and_disk() {
    let home = Home::filled();

    let doc = json(&home.run(&["check", "--json"]), 0);

    assert_eq!(doc["targets"].as_array().unwrap().len(), 10);
    assert_eq!(doc["total_bytes"], 700);
    assert_eq!(doc["free_bytes"], 100);
    assert_eq!(doc["skipped_dirs"], 0);
    assert!(doc["disk"]["total"].as_u64().unwrap() > 0);
    assert!(doc["disk"]["available"].is_u64());
    let torch = target(&doc, "torch");
    assert_eq!(torch["effect"], "cannot_undo");
    let item = &torch["items"][0];
    assert_eq!(item["target"], "torch");
    assert_eq!(item["bytes"], 600);
    assert_eq!(item["approval"], "ask");
    assert!(item["reason"].is_string());
    assert!(home.local_appdata.join("Temp/a.tmp").exists());
    assert!(!home.state().exists(), "check writes nothing");
}

#[test]
fn check_text_says_nothing_was_changed() {
    let home = Home::filled();

    let output = home.run(&["check"]);

    expect(&output, 0);
    let text = text(&output);
    for part in ["temp", "100 B", "600 B", "Nothing was changed."] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
}

#[test]
fn list_names_the_targets_without_looking_for_files() {
    let home = Home::filled();

    let doc = json(&home.run(&["--json", "list"]), 0);
    let temp = target(&doc, "temp");
    for field in ["group", "title", "why", "effect", "undo", "admin"] {
        assert!(!temp[field].is_null(), "{field}");
    }
    assert!(temp.get("items").is_none());

    let output = home.run(&["list"]);
    expect(&output, 0);
    assert!(text(&output).contains("cargo-target"));
}

#[test]
fn a_missing_folder_variable_is_a_failure() {
    let home = Home::new();

    let output = home
        .command(&["check", "--json"])
        .env_remove("USERPROFILE")
        .output()
        .unwrap();

    assert_eq!(json(&output, 1)["error"]["code"], "failed");
}
