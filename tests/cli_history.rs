#[allow(dead_code)]
mod common;

use std::fs;

use common::{Home, expect, json, text};

#[test]
fn history_lists_runs_newest_first_and_shows_one() {
    let home = Home::filled();
    json(&home.run(&["run", "--json"]), 0);
    home.local("Temp/b.tmp", 10);
    json(&home.run(&["run", "--json"]), 0);

    let doc = json(&home.run(&["history", "--json"]), 0);
    assert_eq!(doc["runs"][0]["run"], "r2");
    assert_eq!(doc["runs"][1]["run"], "r1");

    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(run["freed_bytes"], 100);
    assert_eq!(run["items"][0]["target"], "temp");

    let output = home.run(&["history"]);
    expect(&output, 0);
    assert!(text(&output).contains("r2"));
    let output = home.run(&["history", "r1"]);
    expect(&output, 0);
    assert!(text(&output).contains("Run r1: done."));
}

#[test]
fn history_without_runs_is_empty() {
    let home = Home::new();

    let doc = json(&home.run(&["history", "--json"]), 0);
    assert_eq!(doc["runs"], serde_json::json!([]));
    let output = home.run(&["history"]);
    expect(&output, 0);
    assert_eq!(text(&output).trim(), "No runs yet.");
}

#[test]
fn an_unknown_run_is_exit_two_and_a_damaged_one_exit_one() {
    let home = Home::new();
    let doc = json(&home.run(&["history", "r7", "--json"]), 2);
    assert_eq!(doc["error"]["code"], "usage");

    fs::create_dir_all(home.state().join("runs")).unwrap();
    fs::write(home.state().join("runs/r7.json"), "not json").unwrap();
    let doc = json(&home.run(&["history", "r7", "--json"]), 1);
    assert_eq!(doc["error"]["code"], "failed");
}
