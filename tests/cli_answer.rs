//! Questions from a caller that is no person. A test home answers from `stand-ins/answer.txt`.

#[allow(dead_code)]
mod common;

use std::fs;
use std::process::Output;

use common::{Home, asked, json, text};
use serde_json::Value;

fn answers(home: &Home, typed: &str) {
    let stand_ins = home.dir.path().join("stand-ins");
    fs::create_dir_all(&stand_ins).unwrap();
    fs::write(stand_ins.join("answer.txt"), typed).unwrap();
}

fn temp(home: &Home) -> bool {
    home.local_appdata.join("Temp/a.tmp").exists()
}

fn model(home: &Home) -> bool {
    home.user_profile.join(".cache/torch/model.pt").exists()
}

fn clean_both(home: &Home, code: i32) -> Value {
    asked(&home.run(&["clean", "temp", "torch", "--json"]), code)
}

fn history(home: &Home, id: &str) -> Value {
    json(&home.run(&["history", id, "--json"]), 0)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn free_items_go_and_ask_items_wait_in_one_document() {
    let home = Home::filled();

    let doc = clean_both(&home, 3);

    assert_eq!(doc["run"], "r1");
    assert_eq!(doc["plan"], "p1");
    assert_eq!(doc["freed_bytes"], 100);
    assert_eq!(doc["asked"]["plan"], "p2");
    assert_eq!(doc["asked"]["state"], "waiting");
    assert_eq!(doc["asked"]["window"], "none");
    assert_eq!(doc["asked"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(doc["asked"]["items"][0]["target"], "torch");
    assert!(!temp(&home) && model(&home));

    let question = history(&home, "p2");
    assert_eq!(question["state"], "waiting");
    assert_eq!(question["run"], Value::Null);
    assert_eq!(question["items"][0]["target"], "torch");
    let all = json(&home.run(&["history", "--json"]), 0);
    assert_eq!(all["waiting"].as_array().unwrap().len(), 1);
    assert_eq!(all["waiting"][0]["plan"], "p2");
    let listed = text(&home.run(&["history"]));
    assert!(listed.starts_with("p2    waits for a yes"), "{listed}");
}

#[test]
fn only_ask_items_give_only_asked() {
    let home = Home::filled();

    let doc = asked(&home.run(&["clean", "torch", "--json"]), 3);

    assert_eq!(doc.as_object().unwrap().len(), 1);
    assert_eq!(doc["asked"]["plan"], "p1");
    let output = home.run_with_input(&["apply", "p1"], "y\n");
    assert_eq!(output.status.code(), Some(3));
    assert!(text(&output).contains("Plan p1 waits for a yes: 1 item, 600 B."));
    assert!(stderr(&output).contains("no window"));
    assert!(model(&home));
}

#[test]
fn a_yes_is_done_by_a_run_of_its_own() {
    let home = Home::filled();
    answers(&home, "yes\n");

    clean_both(&home, 3);

    assert!(!temp(&home) && !model(&home));
    let question = history(&home, "p2");
    assert_eq!(question["state"], "yes");
    assert_eq!(question["run"], "r2");
}

#[test]
fn a_no_keeps_the_items_and_ends_the_plan() {
    let home = Home::filled();
    answers(&home, "no\n");

    clean_both(&home, 3);

    assert!(model(&home));
    assert_eq!(history(&home, "p2")["state"], "no");
    for command in ["apply", "answer"] {
        let doc = json(&home.run(&[command, "p2", "--json"]), 2);
        assert_eq!(doc["error"]["code"], "usage");
    }
}

#[test]
fn a_question_ends_stderr_with_the_plan_that_waits() {
    let home = Home::filled();

    let output = home.run(&["clean", "torch", "--json"]);
    asked(&output, 3);
    assert_eq!(
        stderr(&output).lines().last(),
        Some("plan p1 waits for a yes: cclean answer p1")
    );

    let output = home.run(&["answer", "p1"]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        stderr(&output).lines().last(),
        Some("plan p1 waits for a yes: cclean answer p1")
    );
}

#[test]
fn answer_asks_again_until_the_plan_is_used() {
    let home = Home::filled();
    asked(&home.run(&["clean", "torch", "--json"]), 3);
    answers(&home, "yes\n");

    let doc = asked(&home.run(&["answer", "p1", "--json"]), 3);
    assert_eq!(doc["asked"]["plan"], "p1");
    assert!(!model(&home));

    let used = json(&home.run(&["answer", "p1", "--json"]), 2);
    assert!(used["error"]["message"].as_str().unwrap().contains("r1"));
}

#[test]
fn answer_is_not_for_a_plan_without_ask_items() {
    let home = Home::filled();
    json(&home.run(&["plan", "clean", "temp", "--json"]), 0);

    let doc = json(&home.run(&["answer", "p1", "--json"]), 2);

    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("cclean apply p1"), "{message}");
    json(&home.run(&["history", "p1", "--json"]), 2);
    assert!(temp(&home));
}

#[test]
fn a_failed_free_item_is_exit_one_and_still_asks() {
    let home = Home::protected_temp();
    home.local("Temp/a.tmp", 100);
    home.profile(".cache/torch/model.pt", 600);

    let output = home.run(&["clean", "temp", "torch", "--json"]);
    let doc = asked(&output, 1);

    let stderr = stderr(&output);
    let last = stderr.lines().last().unwrap();
    assert!(last.starts_with("error: 1 of 1 failed: "), "{stderr}");
    assert_eq!(doc["state"], "failed");
    assert_eq!(doc["asked"]["plan"], "p2");
    assert!(temp(&home) && model(&home));
}

#[test]
fn run_never_asks() {
    let home = Home::filled();
    answers(&home, "yes\n");

    let doc = json(&home.run(&["run", "--json"]), 0);

    assert!(doc.get("asked").is_none());
    assert!(model(&home));
}

/// The profile lies outside `CCLEAN_HOME`, so this is no test home.
#[test]
fn a_moved_state_folder_takes_no_answer_from_a_file() {
    let home = Home::filled();
    answers(&home, "yes\n");
    let elsewhere = tempfile::tempdir().unwrap();

    let output = home
        .command(&["clean", "torch", "--json"])
        .env("APPDATA", elsewhere.path())
        .output()
        .unwrap();

    asked(&output, 3);
    assert!(stderr(&output).contains("CCLEAN_HOME is set"));
    assert_eq!(history(&home, "p1")["state"], "waiting");
    assert!(model(&home));
}

#[test]
fn an_admin_item_that_the_plan_file_calls_free_still_asks() {
    let home = Home::filled();
    json(&home.run(&["plan", "clean", "admin-test", "--json"]), 0);
    let path = home.state().join("plans/p1.json");
    let mut plan: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    plan["items"][0]["approval"] = "free".into();
    plan["items"][0].as_object_mut().unwrap().remove("reason");
    fs::write(&path, plan.to_string()).unwrap();

    let doc = asked(&home.run(&["apply", "p1", "--json"]), 3);

    assert_eq!(doc["asked"]["plan"], "p1");
    assert_eq!(history(&home, "p1")["state"], "waiting");
    asked(&home.run(&["answer", "p1", "--json"]), 3);
}

#[test]
fn work_that_fails_after_a_yes_is_not_blamed_on_the_answer_file() {
    let home = Home::filled();
    // Without `stand-ins/admin-test.txt` the admin job fails.
    answers(&home, "yes\n");

    let output = home.run(&["clean", "admin-test", "--json"]);

    assert_eq!(output.status.code(), Some(3));
    let said = stderr(&output);
    let wanted = "stand-ins/answer.txt and ended with an error";
    assert!(said.contains(wanted), "{said}");
    assert_eq!(history(&home, "p1")["state"], "yes");
}

#[test]
fn an_answer_file_that_cannot_be_read_is_named_as_such() {
    let home = Home::filled();
    fs::create_dir_all(home.dir.path().join("stand-ins/answer.txt")).unwrap();

    let output = home.run(&["clean", "torch", "--json"]);

    assert_eq!(output.status.code(), Some(3));
    let said = stderr(&output);
    assert!(
        said.contains("stand-ins/answer.txt could not be used"),
        "{said}"
    );
}
