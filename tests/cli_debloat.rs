//! `debloat`, the list of Windows settings that can go off.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

#[allow(dead_code)]
#[path = "common/apps.rs"]
mod test_apps;

use std::fs;

use cclean::{Hive, SETTINGS, Value, test_key};
use common::{Home, expect, json, text};
use serde_json::Value as Json;
use test_apps::TestApps;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

fn set<T: winreg::types::ToRegValue>(home: &Home, value: &Value, data: &T) {
    let hive = match value.hive {
        Hive::User => "HKCU",
        Hive::Machine => "HKLM",
    };
    let test = test_key(&fs::canonicalize(home.dir.path()).unwrap());
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"{test}\{hive}\{}", value.key))
        .unwrap();
    key.set_value(value.name, data).unwrap();
}

fn values(id: &str) -> &'static [Value] {
    SETTINGS.iter().find(|s| s.id == id).unwrap().values
}

fn state(doc: &Json, id: &str) -> String {
    let items = doc["items"].as_array().unwrap();
    let item = items.iter().find(|item| item["id"] == id).unwrap();
    item["state"].as_str().unwrap().to_owned()
}

fn debloat(home: &Home) -> Json {
    json(&home.run(&["debloat", "--json"]), 0)
}

#[test]
fn with_all_values_missing_every_setting_is_on() {
    let home = Home::new();
    let _key = TestApps::new(&home);

    let doc = debloat(&home);

    let items = doc["items"].as_array().unwrap();
    assert_eq!(items.len(), SETTINGS.len());
    assert!(items.iter().all(|item| item["state"] == "on"), "{doc}");
    assert_eq!(doc["unreadable"], 0);
    assert_eq!(
        items[0],
        serde_json::json!({
            "id": "advertising-id",
            "kind": "setting",
            "title": SETTINGS[0].title,
            "why": SETTINGS[0].why,
            "state": "on",
            "admin": false,
            "undo": true,
        })
    );
}

#[test]
fn a_setting_is_off_only_when_all_its_values_are() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let suggested = values("suggested-apps");
    set(&home, &suggested[0], &0_u32);

    assert_eq!(state(&debloat(&home), "suggested-apps"), "on");

    for value in suggested {
        set(&home, value, &value.off);
    }
    for value in values("typing-data") {
        set(&home, value, &value.off);
    }
    let doc = debloat(&home);
    assert_eq!(state(&doc, "suggested-apps"), "off");
    assert_eq!(state(&doc, "typing-data"), "off");
}

#[test]
fn a_stricter_diagnostic_value_is_off_already() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let value = &values("diagnostic-data")[0];

    for (data, wanted) in [(0_u32, "off"), (1, "off"), (3, "on")] {
        set(&home, value, &data);
        assert_eq!(state(&debloat(&home), "diagnostic-data"), wanted, "{data}");
    }
}

#[test]
fn a_text_where_a_number_belongs_is_not_off() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("advertising-id")[0], &"0");

    let doc = debloat(&home);

    assert_eq!(state(&doc, "advertising-id"), "on");
    assert_eq!(doc["unreadable"], 0);
}

#[test]
fn text_shows_what_is_on_and_names_what_is_off() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    for value in values("recall") {
        set(&home, value, &value.off);
    }

    let output = home.run(&["debloat"]);

    expect(&output, 0);
    let said = text(&output);
    for words in [
        "Ads and tips",
        "Tracking",
        "AI and search",
        "  web-search: ",
    ] {
        assert!(said.contains(words), "{words}: {said}");
    }
    assert!(said.contains("Off already: recall."), "{said}");
    assert!(!said.contains("  recall: "), "{said}");
}

#[test]
fn a_moved_state_folder_has_no_settings() {
    let home = Home::new();

    let mut command = home.command(&["debloat", "--json"]);
    // Inside the fake profile, so it only moves the state.
    let output = command
        .env("CCLEAN_HOME", &home.user_profile)
        .output()
        .unwrap();

    assert_eq!(
        json(&output, 0),
        serde_json::json!({"items": [], "unreadable": 0})
    );
}

#[test]
fn check_and_clean_never_take_a_setting() {
    let home = Home::new();

    for args in [
        &["clean", "recall"][..],
        &["check", "recall"],
        &["plan", "clean", "recall"],
        &["clean", "temp", "advertising-id"],
    ] {
        let mut args = args.to_vec();
        args.push("--json");
        let doc = json(&home.run(&args), 2);
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("cclean debloat"), "{message}");
    }

    let check = json(&home.run(&["check", "--json"]), 0).to_string();
    let list = json(&home.run(&["list", "--json"]), 0).to_string();
    for setting in &SETTINGS {
        let id = format!("\"{}\"", setting.id);
        assert!(!check.contains(&id), "{id}");
        assert!(list.contains(&id), "{id}");
    }
}
