//! `undo <run>`: putting back what a run turned off, after a yes, and nothing that changed later.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

#[allow(dead_code)]
#[path = "common/apps.rs"]
mod test_apps;

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::process::Stdio;
use std::thread::sleep;
use std::time::{Duration, Instant};

use cclean::{Hive, SETTINGS, StateFolder, Value, plan_hash, read_plan, test_key};
use common::{Home, asked, expect, json, text};
use serde_json::{Value as Json, json as value};
use test_apps::TestApps;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::{RegKey, RegValue};

const NUMBER: &str = "00112233445566778899aabbccddeeff";
const TELEMETRY: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection";

fn values(id: &str) -> &'static [Value] {
    SETTINGS.iter().find(|s| s.id == id).unwrap().values
}

fn below_test_key(home: &Home, path: &str) -> String {
    let test = test_key(&fs::canonicalize(home.dir.path()).unwrap());
    format!(r"{test}\{path}")
}

fn key_of(home: &Home, value: &Value) -> String {
    let hive = match value.hive {
        Hive::User => "HKCU",
        Hive::Machine => "HKLM",
    };
    below_test_key(home, &format!(r"{hive}\{}", value.key))
}

fn set<T: winreg::types::ToRegValue>(home: &Home, value: &Value, data: &T) {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(key_of(home, value))
        .unwrap();
    key.set_value(value.name, data).unwrap();
}

/// The values of a setting with their types and bytes, `None` for a missing one.
fn raw(home: &Home, id: &str) -> Vec<Option<RegValue<'static>>> {
    let raw = |value: &Value| {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(key_of(home, value));
        let found = key.and_then(|key| key.get_raw_value(value.name)).ok()?;
        Some(RegValue {
            bytes: found.bytes.into_owned().into(),
            vtype: found.vtype,
        })
    };
    values(id).iter().map(raw).collect()
}

fn numbers(home: &Home, id: &str) -> Vec<Option<u32>> {
    let number = |value: &Value| {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(key_of(home, value));
        key.and_then(|key| key.get_value(value.name)).ok()
    };
    values(id).iter().map(number).collect()
}

/// What the owner types in the yes window.
fn answers(home: &Home, typed: &str) {
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("answer.txt"), format!("{typed}\n")).unwrap();
}

/// Runs a command that asks, and the owner says yes. Returns what the caller hears and the run.
fn yes(home: &Home, args: &[&str]) -> (Json, Json) {
    answers(home, "yes");
    let doc = asked(&home.run(&[args, &["--json"]].concat()), 3);
    let plan = doc["asked"]["plan"].as_str().unwrap();
    let question = json(&home.run(&["history", plan, "--json"]), 0);
    let run = question["run"].as_str().unwrap();
    (doc, json(&home.run(&["history", run, "--json"]), 0))
}

/// Turns these settings off and returns the id of the run.
fn turn_off(home: &Home, ids: &[&str]) -> String {
    let (_, run) = yes(home, &[&["debloat"], ids].concat());
    assert_eq!(run["state"], "done", "{run}");
    run["run"].as_str().unwrap().to_owned()
}

fn usage_error(home: &Home, args: &[&str]) -> String {
    let doc = json(&home.run(&[args, &["--json"]].concat()), 2);
    doc["error"]["message"].as_str().unwrap().to_owned()
}

fn record(home: &Home, kind: &str, id: &str) -> PathBuf {
    home.state().join(kind).join(format!("{id}.json"))
}

fn edit(home: &Home, kind: &str, id: &str, change: impl FnOnce(&mut Json)) {
    let path = record(home, kind, id);
    let mut saved: Json = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut saved);
    fs::write(&path, saved.to_string()).unwrap();
}

fn plan_undo(home: &Home, run: &str) -> String {
    let plan = json(&home.run(&["plan", "undo", run, "--json"]), 0);
    assert_eq!(plan["undo_of"], run);
    plan["plan"].as_str().unwrap().to_owned()
}

#[test]
fn off_and_undo_give_the_exact_start_state() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    // One is missing, one is a number, one is a text.
    let suggested = values("suggested-apps");
    set(&home, &suggested[1], &1_u32);
    set(&home, &suggested[2], &"on");
    let before = raw(&home, "suggested-apps");
    let run = turn_off(&home, &["suggested-apps"]);
    assert_eq!(numbers(&home, "suggested-apps"), [Some(0); 3]);

    let (doc, undone) = yes(&home, &["undo", &run]);

    assert_eq!(doc["asked"]["undo_of"], run.as_str());
    assert!(doc["asked"].get("not_put_back").is_none(), "{doc}");
    assert_eq!(undone["undo_of"], run.as_str());
    assert_eq!(undone["state"], "done", "{undone}");
    let changed = &undone["changed_settings"][0]["values"];
    assert_eq!(changed[0]["from"], 0);
    assert_eq!(changed[0]["to"], Json::Null);
    assert_eq!(changed[1]["to"], 1);
    assert_eq!(changed[2]["to"]["type"], 1);
    assert!(raw(&home, "suggested-apps") == before);

    // Nothing is left, and the undo is no run to undo.
    let again = usage_error(&home, &["undo", &run]);
    assert!(again.contains("nothing left to put back"), "{again}");
    let undo = undone["run"].as_str().unwrap();
    let of_undo = usage_error(&home, &["undo", undo]);
    assert!(
        of_undo.contains("itself an undo") && of_undo.contains("cclean debloat suggested-apps"),
        "{of_undo}"
    );
    assert!(raw(&home, "suggested-apps") == before);
}

#[test]
fn what_was_changed_later_stays_and_is_named() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let run = turn_off(&home, &["advertising-id", "explorer-ads"]);
    set(&home, &values("explorer-ads")[0], &5_u32);

    answers(&home, "no");
    let said = text(&home.run(&["undo", &run]));
    assert!(
        said.contains("Not put back: Offers in File Explorer: It was changed"),
        "{said}"
    );
    let (doc, undone) = yes(&home, &["undo", &run]);

    let left = doc["asked"]["not_put_back"].as_array().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["target"], "explorer-ads");
    assert_eq!(undone["items"].as_array().unwrap().len(), 1);
    assert_eq!(numbers(&home, "advertising-id"), [None]);
    assert_eq!(numbers(&home, "explorer-ads"), [Some(5)]);
}

#[test]
fn what_changes_between_the_plan_and_the_yes_stays() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let run = turn_off(&home, &["advertising-id"]);
    let plan = plan_undo(&home, &run);
    set(&home, &values("advertising-id")[0], &5_u32);

    let (_, undone) = yes(&home, &["apply", &plan]);

    assert_eq!(undone["items"][0]["result"], "skipped", "{undone}");
    assert!(undone.get("changed_settings").is_none(), "{undone}");
    assert_eq!(numbers(&home, "advertising-id"), [Some(5)]);
}

#[test]
fn each_run_that_cannot_be_undone_says_why() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    home.local("Temp/a.tmp", 100);
    answers(&home, "yes");
    let cleaned = json(&home.run(&["clean", "temp", "--json"]), 0);
    let cleaned = cleaned["run"].as_str().unwrap();

    let unknown = usage_error(&home, &["undo", "r99"]);
    assert!(unknown.contains("r99"), "{unknown}");
    let deleted = usage_error(&home, &["undo", cleaned]);
    assert!(deleted.contains("deleted files"), "{deleted}");
    assert!(deleted.contains("cannot come back"), "{deleted}");

    let run = turn_off(&home, &["advertising-id"]);
    edit(&home, "runs", &run, |run| run["state"] = value!("running"));
    let lock = fs::File::create(home.state().join("change.lock")).unwrap();
    lock.lock().unwrap();
    let going_on = usage_error(&home, &["undo", &run]);
    assert!(going_on.contains("still going on"), "{going_on}");
    assert_eq!(numbers(&home, "advertising-id"), [Some(0)]);
}

#[test]
fn a_run_that_was_cut_off_can_be_undone() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let run = turn_off(&home, &["suggested-apps"]);
    // Its process ended before the second value was written.
    edit(&home, "runs", &run, |run| {
        run["state"] = value!("running");
        run["ended_at_ms"] = Json::Null;
        run["items"] = value!([]);
    });
    for value in &values("suggested-apps")[1..] {
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(key_of(&home, value))
            .unwrap()
            .0
            .delete_value(value.name)
            .unwrap();
    }

    let (_, undone) = yes(&home, &["undo", &run]);

    assert_eq!(undone["state"], "done", "{undone}");
    assert_eq!(numbers(&home, "suggested-apps"), [None; 3]);
}

#[test]
fn admin_settings_go_back_through_the_copy() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("diagnostic-data")[0], &3_u32);
    let run = turn_off(&home, &["diagnostic-data", "recall"]);
    assert_eq!(numbers(&home, "diagnostic-data"), [Some(1)]);
    // Only the copy reads this file.
    let recall = home.dir.path().join("stand-ins/recall.txt");
    fs::write(&recall, "Windows said no.").unwrap();

    let (_, undone) = yes(&home, &["undo", &run]);

    assert_eq!(undone["state"], "partial", "{undone}");
    assert_eq!(undone["items"][1]["error"], "Windows said no.");
    assert_eq!(numbers(&home, "diagnostic-data"), [Some(3)]);
    assert_eq!(numbers(&home, "recall"), [Some(1)]);

    fs::remove_file(recall).unwrap();
    let (_, undone) = yes(&home, &["undo", &run]);
    assert_eq!(undone["state"], "done", "{undone}");
    assert_eq!(numbers(&home, "recall"), [None]);
}

#[test]
fn an_edited_run_puts_nothing_else_back() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let run = turn_off(&home, &["diagnostic-data"]);
    let telemetry = |key: &str, name: &str, from: Json| value!([{"key": key, "name": name, "from": from, "to": 1}]);

    for values in [
        telemetry(TELEMETRY, "AllowTelemetry", value!(7)),
        telemetry(
            TELEMETRY,
            "AllowTelemetry",
            value!({"type": 1, "data": [48, 0]}),
        ),
        telemetry(TELEMETRY, "Other", value!(3)),
        telemetry(r"HKLM\SOFTWARE\Elsewhere", "AllowTelemetry", value!(3)),
    ] {
        edit(&home, "runs", &run, |run| {
            run["changed_settings"][0]["values"] = values;
        });
        let message = usage_error(&home, &["undo", &run]);
        assert!(message.contains("diagnostic-data"), "{message}");
    }
    edit(&home, "runs", &run, |run| {
        run["changed_settings"][0]["target"] = value!("gone-setting");
    });
    let message = usage_error(&home, &["undo", &run]);
    assert!(message.contains("does not know"), "{message}");

    assert_eq!(numbers(&home, "diagnostic-data"), [Some(1)]);
    assert!(!exists(&home, r"HKLM\SOFTWARE\Elsewhere"));
}

fn exists(home: &Home, path: &str) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(below_test_key(home, path))
        .is_ok()
}

/// Makes it look as if a run of the plan goes on, and starts the copy for `id` as cclean does.
fn run_copy(home: &Home, plan: &str, id: &str) -> Json {
    edit(home, "plans", plan, |plan| plan["used_by"] = value!("r9"));
    let run = value!({
        "version": 1, "run": "r9", "plan": plan, "state": "running", "started_at_ms": 1,
        "ended_at_ms": null, "freed_bytes": 0, "items": []
    });
    fs::write(record(home, "runs", "r9"), run.to_string()).unwrap();
    let lock = fs::File::create(home.state().join("change.lock")).unwrap();
    lock.lock().unwrap();
    let hash = plan_hash(&read_plan(&StateFolder::new(home.dir.path()), plan).unwrap()).unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let mut copy = home
        .command(&["elevated", &hash.to_string(), &port, NUMBER, id])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(err) => assert_eq!(err.kind(), ErrorKind::WouldBlock),
        }
        assert!(copy.try_wait().unwrap().is_none(), "the copy ended");
        assert!(started.elapsed() < Duration::from_secs(20));
        sleep(Duration::from_millis(10));
    };
    stream.set_nonblocking(false).unwrap();
    stream.read_exact(&mut [0; NUMBER.len() + 1]).unwrap();
    stream.write_all(b"go\n").unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    expect(&copy.wait_with_output().unwrap(), 0);
    serde_json::from_str(&said).unwrap()
}

#[test]
fn the_copy_itself_refuses_an_edited_undo() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let run = turn_off(&home, &["diagnostic-data"]);
    let telemetry = &values("diagnostic-data")[0];
    let change =
        |key: &str, name: &str, to: Json| value!([{"key": key, "name": name, "from": 1, "to": to}]);
    let refused = |change: Json| {
        let plan = plan_undo(&home, &run);
        edit(&home, "plans", &plan, |plan| {
            plan["items"][0]["change"] = change;
        });
        let said = run_copy(&home, &plan, "diagnostic-data");
        assert_eq!(said["result"], "failed", "{said}");
    };

    refused(change(TELEMETRY, "AllowTelemetry", value!(7)));
    refused(change(TELEMETRY, "Other", value!(3)));
    refused(change(
        r"HKLM\SOFTWARE\Elsewhere",
        "AllowTelemetry",
        value!(3),
    ));
    refused(value!([]));
    assert_eq!(numbers(&home, "diagnostic-data"), [Some(1)]);
    assert!(!exists(&home, r"HKLM\SOFTWARE\Elsewhere"));

    // Another program changed it since.
    let plan = plan_undo(&home, &run);
    set(&home, telemetry, &0_u32);
    let said = run_copy(&home, &plan, "diagnostic-data");
    assert_eq!(said["result"], "failed", "{said}");
    assert_eq!(numbers(&home, "diagnostic-data"), [Some(0)]);

    // An undo gives admin rights to nothing but settings.
    set(&home, telemetry, &1_u32);
    fs::write(home.dir.path().join("stand-ins/admin-test.txt"), "done").unwrap();
    let plan = plan_undo(&home, &run);
    edit(&home, "plans", &plan, |plan| {
        plan["items"][0]["target"] = value!("admin-test");
    });
    let said = run_copy(&home, &plan, "admin-test");
    assert_eq!(said["result"], "failed", "{said}");

    let plan = plan_undo(&home, &run);
    let said = run_copy(&home, &plan, "diagnostic-data");
    assert_eq!(said["result"], "done", "{said}");
    assert_eq!(numbers(&home, "diagnostic-data"), [None]);
}

#[test]
fn planning_an_undo_changes_nothing_and_applying_it_always_asks() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let kept = home.local("Temp/a.tmp", 100);
    let run = turn_off(&home, &["advertising-id"]);

    let output = home.run(&["plan", "undo", &run, "--paths"]);
    expect(&output, 0);
    let said = text(&output);
    assert!(said.contains("Put back: Advertising id"), "{said}");
    assert!(said.contains(r"\Enabled: 0 -> not set"), "{said}");
    assert!(!said.contains("Turn off"), "{said}");
    let plan = plan_undo(&home, &run);
    assert_eq!(numbers(&home, "advertising-id"), [Some(0)]);

    // The plan file says that nobody has to be asked.
    edit(&home, "plans", &plan, |plan| {
        plan["items"][0]["approval"] = value!("free");
        plan["items"][0]["reason"] = Json::Null;
    });
    answers(&home, "no");
    let doc = asked(&home.run(&["apply", &plan, "--json"]), 3);
    assert_eq!(doc["asked"]["undo_of"], run.as_str());
    assert_eq!(numbers(&home, "advertising-id"), [Some(0)]);

    // Or that it deletes files.
    let plan = plan_undo(&home, &run);
    edit(&home, "plans", &plan, |plan| {
        let mut item = plan["items"][0].clone();
        item["target"] = value!("temp");
        item["path"] = value!(kept.parent().unwrap());
        item["approval"] = value!("free");
        item["reason"] = Json::Null;
        plan["items"] = value!([item]);
    });
    let message = usage_error(&home, &["apply", &plan]);
    assert!(
        message.contains("something else than settings"),
        "{message}"
    );
    assert!(kept.exists());
    let history = json(&home.run(&["history", "--json"]), 0);
    assert_eq!(history["runs"].as_array().unwrap().len(), 1, "{history}");
}
