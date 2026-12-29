//! `status` in a test home, where stand-ins answer for Windows.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

use std::fs;
use std::process::Output;

use common::{Home, json, text};
use serde_json::{Value, json as value};

fn stand_in(home: &Home, text: &str) {
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("status.json"), text).unwrap();
}

/// A PC on which all is well, but for what `change` does.
fn pc(change: impl FnOnce(&mut Value)) -> Home {
    let home = Home::filled();
    let mut pc = value!({
        "drives": [{"path": r"C:\", "total_bytes": 1000, "available_bytes": 500}],
        "disks": [{"name": "Fast", "kind": "ssd", "health": "healthy"}],
        "memory": {"total_bytes": 1000, "available_bytes": 500},
        "restart_pending": false,
        "power_plan": "Balanced",
    });
    change(&mut pc);
    stand_in(&home, &pc.to_string());
    home
}

fn all_within_the_screen(output: &Output) -> String {
    let said = text(output);
    assert!(said.lines().count() <= 20, "{said}");
    assert!(
        said.lines().all(|line| line.chars().count() <= 80),
        "{said}"
    );
    said
}

#[test]
fn nothing_to_report() {
    let home = pc(|_| {});

    let status = json(&home.run(&["status", "--json"]), 0);

    assert_eq!(
        status,
        value!({
            "drives": [{"path": r"C:\", "total_bytes": 1000, "available_bytes": 500}],
            "disks": [{"name": "Fast", "kind": "ssd", "health": "healthy"}],
            "memory": {"total_bytes": 1000, "available_bytes": 500},
            "startup": {"on": 0, "off": 0},
            "restart_pending": false,
            "power_plan": "Balanced",
            "free_to_clean_bytes": 100,
            "findings": [],
        })
    );
    let said = all_within_the_screen(&home.run(&["status"]));
    assert!(said.contains("Nothing needs attention."), "{said}");
}

#[test]
fn findings_name_the_command_that_helps() {
    let home = pc(|pc| {
        let drive = |letter: &str| value!({"path": format!(r"{letter}:\"), "total_bytes": 1000, "available_bytes": 1});
        pc["drives"] = ["C", "D", "E", "F"].map(drive).into_iter().collect();
        pc["disks"][0]["health"] = "warning".into();
        pc["memory"]["available_bytes"] = 1.into();
        pc["restart_pending"] = true.into();
    });

    let status = json(&home.run(&["status", "--json"]), 0);

    let found: Vec<(&str, Option<&str>)> = status["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| (finding["id"].as_str().unwrap(), finding["command"].as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("disk-health", None),
            ("drive-space", Some("cclean check")),
            ("restart-pending", None),
            ("memory", Some("cclean memory")),
        ]
    );
    let said = all_within_the_screen(&home.run(&["status"]));
    assert!(
        said.contains("Under 10 % free on C: and 3 more (cclean check)"),
        "{said}"
    );
}

#[test]
fn a_full_drive_keeps_its_one_colon() {
    let home = pc(|pc| pc["drives"][0]["available_bytes"] = 1.into());

    let said = all_within_the_screen(&home.run(&["status"]));

    assert!(
        said.contains("Under 10 % free on C: (cclean check)"),
        "{said}"
    );
}

#[test]
fn what_cannot_be_read_is_null_and_said_on_stderr() {
    for broken in [Some("{"), None] {
        let home = Home::filled();
        if let Some(broken) = broken {
            stand_in(&home, broken);
        }

        let output = home.run(&["status", "--json"]);

        assert_eq!(output.status.code(), Some(0));
        let status: Value = serde_json::from_slice(&output.stdout).unwrap();
        for part in ["disks", "restart_pending", "power_plan"] {
            assert_eq!(status[part], Value::Null, "{part}");
        }
        assert_eq!(status["free_to_clean_bytes"], 100);
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(
            said.contains("not read: disks: stand-ins/status.json"),
            "{said}"
        );
    }
}
