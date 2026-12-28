//! `plan` and `apply` without a terminal.

#[allow(dead_code)]
mod common;

use std::fs;

use common::{Home, expect, json, text};
use serde_json::Value;

#[test]
fn a_plan_changes_nothing_and_apply_does_it_once() {
    let home = Home::filled();
    let file = home.local_appdata.join("Temp/a.tmp");

    let plan = json(&home.run(&["plan", "run", "--json"]), 0);
    assert_eq!(plan["plan"], "p1");
    assert!(
        plan["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["approval"] == "free")
    );
    assert!(file.exists());

    let run = json(&home.run(&["apply", "p1", "--json"]), 0);
    assert_eq!(run["plan"], "p1");
    assert_eq!(run["freed_bytes"], 100);
    assert!(!file.exists());

    let again = json(&home.run(&["apply", "p1", "--json"]), 2);
    assert_eq!(again["error"]["code"], "usage");
}

#[test]
fn plan_and_apply_print_text() {
    let home = Home::filled();

    let output = home.run(&["plan", "clean", "temp"]);
    expect(&output, 0);
    assert!(text(&output).contains("cclean apply p1"));

    let output = home.run(&["apply", "p1"]);
    expect(&output, 0);
    let report = text(&output);
    assert!(
        report.starts_with("Freed") && report.contains("100 B"),
        "{report}"
    );
}

#[test]
fn a_plan_may_hold_ask_items_but_apply_needs_a_person() {
    let home = Home::filled();
    let model = home.user_profile.join(".cache/torch/model.pt");

    let plan = json(&home.run(&["plan", "clean", "torch", "--json"]), 0);
    assert_eq!(plan["items"][0]["approval"], "ask");

    let doc = json(&home.run(&["apply", "p1", "--json"]), 3);
    assert_eq!(doc["error"]["code"], "needs-yes");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("cclean apply p1"), "{message}");
    let output = home.run_with_input(&["apply", "p1"], "y\n");
    assert_eq!(output.status.code(), Some(3));
    assert!(model.exists());
}

#[test]
fn an_unknown_or_expired_plan_is_a_usage_error() {
    let home = Home::filled();
    let doc = json(&home.run(&["apply", "p9", "--json"]), 2);
    assert_eq!(doc["error"]["code"], "usage");

    json(&home.run(&["plan", "run", "--json"]), 0);
    let path = home.state().join("plans/p1.json");
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    saved["made_at_ms"] = 1.into();
    fs::write(&path, saved.to_string()).unwrap();

    let output = home.run(&["apply", "p1"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("24 hours"));
    assert!(home.local_appdata.join("Temp/a.tmp").exists());
}

#[test]
fn a_failed_apply_is_exit_one() {
    let home = Home::protected_temp();
    home.local("Temp/a.tmp", 100);
    json(&home.run(&["plan", "run", "--json"]), 0);

    let run = json(&home.run(&["apply", "p1", "--json"]), 1);
    assert_eq!(run["state"], "failed");
}

#[test]
fn a_plan_that_cannot_be_saved_is_exit_one() {
    let home = Home::filled();
    fs::create_dir_all(home.state().parent().unwrap()).unwrap();
    fs::write(home.state(), "in the way").unwrap();

    let doc = json(&home.run(&["plan", "run", "--json"]), 1);
    assert_eq!(doc["error"]["code"], "failed");
}
