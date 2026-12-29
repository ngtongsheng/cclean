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

    assert_eq!(doc["targets"].as_array().unwrap().len(), 22);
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
fn check_text_has_one_line_per_target_biggest_first() {
    let home = Home::filled();

    let output = home.run(&["check"]);

    expect(&output, 0);
    let text = text(&output);
    for part in [
        "free of",
        "Free to clean",
        "Temp files",
        "Needs your yes",
        "Torch cache",
        "Clean the free part: cclean run",
    ] {
        assert!(text.contains(part), "missing {part:?} in:\n{text}");
    }
    // Nothing for targets without files, and no paths.
    assert!(!text.contains("Crash dumps"), "{text}");
    assert!(!text.contains("model.pt"), "{text}");
    assert!(!text.contains('\x1b'), "no colour in a pipe: {text}");
}

#[test]
fn many_build_folders_stay_short_unless_paths_are_asked() {
    let home = Home::new();
    for number in 0..300 {
        home.profile(&format!("projects/app{number}/node_modules/a.js"), 10);
    }

    let output = home.run(&["check"]);
    expect(&output, 0);
    let short = text(&output);
    assert!(short.lines().count() < 30, "{short}");
    assert!(short.contains("300 folders"), "{short}");
    assert!(!short.contains("app299"), "{short}");

    let output = home.run(&["check", "--paths"]);
    expect(&output, 0);
    let long = text(&output);
    assert_eq!(long.matches("node_modules").count(), 301, "{long}");
    assert!(long.contains("app299"), "{long}");

    // Stderr is empty: no progress in the one JSON document of a script.
    json(&home.run(&["check", "--json"]), 0);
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
