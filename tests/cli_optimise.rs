//! `optimise`: the DNS, icon and thumbnail caches of a test home, and the repairs, whose jobs a file
//! of the test home answers for.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Home, asked, expect, json, reported, text};
use serde_json::Value;

const EXPLORER: &str = "Microsoft/Windows/Explorer";

/// A test home with three cache files and two files that are not of a cache.
fn filled() -> (Home, Vec<PathBuf>, Vec<PathBuf>) {
    let home = Home::new();
    let caches = vec![
        home.local(&format!("{EXPLORER}/iconcache_32.db"), 100),
        home.local(&format!("{EXPLORER}/thumbcache_256.db"), 200),
        home.local("IconCache.db", 300),
    ];
    let others = vec![
        home.local(&format!("{EXPLORER}/ExplorerStartupLog.etl"), 10),
        home.local(&format!("{EXPLORER}/iconcache_32.txt"), 10),
    ];
    (home, caches, others)
}

fn started(home: &Home) -> String {
    fs::read_to_string(home.dir.path().join("stand-ins/started.txt")).unwrap_or_default()
}

fn item<'a>(run: &'a Value, target: &str) -> &'a Value {
    run["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["target"] == target)
        .unwrap_or_else(|| panic!("no item of {target}: {run}"))
}

fn junction(link: &Path, target: &Path) {
    let output = Command::new("cmd")
        .raw_arg(format!(
            "/C mklink /J \"{}\" \"{}\"",
            link.display(),
            target.display()
        ))
        .output()
        .unwrap();
    assert!(output.status.success());
}

#[test]
fn bare_optimise_does_both_and_asks_nothing() {
    let (home, caches, others) = filled();
    let outside = home.dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("kept.txt"), b"x").unwrap();
    let link = home.local_appdata.join(EXPLORER).join("iconcache_link.db");
    junction(&link, &outside);

    let run = json(&home.run(&["optimise", "--json"]), 0);

    assert_eq!(run["state"], "done");
    assert_eq!(run["freed_bytes"], 600);
    assert_eq!(item(&run, "flush-dns")["result"], "done");
    assert_eq!(item(&run, "icon-cache")["result"], "done");
    assert!(started(&home).contains("ipconfig.exe /flushdns"));
    assert!(caches.iter().all(|path| !path.exists()));
    assert!(others.iter().all(|path| path.exists()));
    assert!(fs::symlink_metadata(&link).is_ok());
    assert!(outside.join("kept.txt").exists());
}

#[test]
fn a_locked_file_is_skipped_and_the_run_is_done() {
    let (home, caches, _) = filled();
    let _handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&caches[0])
        .unwrap();

    let run = json(&home.run(&["optimise", "icon-cache", "--json"]), 0);

    assert_eq!(run["state"], "done");
    assert_eq!(run["freed_bytes"], 500);
    let skipped: Vec<&Value> = run["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["result"] == "skipped")
        .collect();
    assert_eq!(skipped.len(), 1, "{run}");
    assert!(
        skipped[0]["path"]
            .as_str()
            .unwrap()
            .ends_with("iconcache_32.db")
    );
    assert!(caches[0].exists() && !caches[1].exists());
    assert_eq!(started(&home), "");
}

#[test]
fn a_dns_cache_that_stays_makes_the_run_partial() {
    let (home, caches, _) = filled();
    fs::create_dir_all(home.dir.path().join("stand-ins")).unwrap();
    fs::write(home.dir.path().join("stand-ins/flush-dns.txt"), "denied").unwrap();

    let run = reported(&home.run(&["optimise", "--json"]), 1);

    assert_eq!(run["state"], "partial");
    assert_eq!(item(&run, "flush-dns")["result"], "failed");
    assert!(item(&run, "flush-dns")["error"].as_str().is_some());
    assert!(!caches[0].exists());
}

#[test]
fn a_plan_changes_nothing() {
    let (home, caches, _) = filled();

    let plan = json(&home.run(&["plan", "optimise", "--json"]), 0);

    assert_eq!(plan["items"].as_array().unwrap().len(), 2);
    assert_eq!(plan["items"][1]["bytes"], 600);
    assert!(caches.iter().all(|path| path.exists()));
    assert_eq!(started(&home), "");
}

#[test]
fn an_unknown_id_and_the_other_actions_are_usage_errors() {
    let (home, caches, _) = filled();
    let message = |args: &[&str]| {
        let doc = json(&home.run(args), 2);
        doc["error"]["message"].as_str().unwrap().to_owned()
    };

    let unknown = message(&["optimise", "icon-cach", "--json"]);
    assert!(unknown.contains("did you mean \"icon-cache\""), "{unknown}");
    for action in ["clean", "check"] {
        let refused = message(&[action, "icon-cache", "--json"]);
        assert!(refused.contains("cclean optimise icon-cache"), "{refused}");
    }
    // `run` takes no name.
    expect(&home.run(&["run", "--json"]), 0);
    assert!(caches.iter().all(|path| path.exists()));
}

#[test]
fn undo_says_that_nothing_can_be_put_back() {
    let (home, _, _) = filled();
    let run = json(&home.run(&["optimise", "--json"]), 0);

    let refused = json(
        &home.run(&["undo", run["run"].as_str().unwrap(), "--json"]),
        2,
    );

    let message = refused["error"]["message"].as_str().unwrap();
    assert!(message.contains("only emptied caches"), "{message}");
}

#[test]
fn in_a_terminal_text_it_says_what_was_done() {
    let (home, _, _) = filled();

    let output = home.run(&["optimise"]);

    expect(&output, 0);
    let said = text(&output);
    assert!(said.contains("Emptied: DNS cache"), "{said}");
    assert!(said.contains("Icon and thumbnail cache"), "{said}");
}

const REPAIRS: [&str; 3] = ["component-cleanup", "system-files", "trim"];

/// A test home whose yes window gets `answer` and whose repairs succeed.
fn with_repairs(answer: &str) -> Home {
    let home = Home::new();
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("answer.txt"), answer).unwrap();
    for id in REPAIRS {
        fs::write(folder.join(format!("{id}.txt")), "done").unwrap();
    }
    home
}

#[test]
fn each_repair_asks_and_runs_after_a_yes() {
    for id in REPAIRS {
        let home = with_repairs("yes\n");

        let waits = asked(&home.run(&["optimise", id, "--json"]), 3);
        let asked_item = &waits["asked"]["items"][0];
        assert_eq!(asked_item["approval"], "ask", "{waits}");

        let run = json(&home.run(&["history", "r1", "--json"]), 0);
        assert_eq!(run["state"], "done", "{run}");
        assert_eq!(item(&run, id)["result"], "done");
        assert_eq!(run["freed_bytes"], 0);
    }
}

#[test]
fn undo_of_a_repair_says_that_it_was_a_repair() {
    for id in REPAIRS {
        let home = with_repairs("yes\n");
        asked(&home.run(&["optimise", id, "--json"]), 3);

        let refused = json(&home.run(&["undo", "r1", "--json"]), 2);

        let message = refused["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("ran repairs of Windows"),
            "{id}: {message}"
        );
    }
}

#[test]
fn a_declined_repair_starts_nothing() {
    let home = with_repairs("no\n");

    asked(&home.run(&["optimise", "trim", "--json"]), 3);

    expect(&home.run(&["history", "r1", "--json"]), 2);
    assert_eq!(started(&home), "");
}

#[test]
fn repairs_are_done_in_their_own_order() {
    let home = with_repairs("yes\n");

    let args = [
        "optimise",
        "trim",
        "system-files",
        "component-cleanup",
        "--json",
    ];
    asked(&home.run(&args), 3);

    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    let targets: Vec<&Value> = run["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["target"])
        .collect();
    assert_eq!(targets, REPAIRS);
}
