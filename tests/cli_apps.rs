//! `apps`, the list of installed programs.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

#[path = "common/apps.rs"]
mod test_apps;

use common::{Home, expect, json, text};
use serde_json::{Value, json as value};
use test_apps::TestApps;

fn names(doc: &Value) -> Vec<&str> {
    doc["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|app| app["name"].as_str().unwrap())
        .collect()
}

#[test]
fn json_lists_every_field_biggest_first_and_counts_the_rest() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    let argus = apps.add(
        "pc/Argus",
        &[
            ("DisplayName", "Argus"),
            ("Publisher", "Argus contributors"),
            ("DisplayVersion", "1.2"),
            ("InstallLocation", r#""C:\Program Files\Argus""#),
            ("UninstallString", r"C:\Program Files\Argus\uninstall.exe"),
        ],
    );
    argus.set_value("EstimatedSize", &2_u32).unwrap();
    apps.app("pc32/Small", "Small")
        .set_value("EstimatedSize", &1_u32)
        .unwrap();
    apps.add(
        "user/NoSize",
        &[
            ("DisplayName", "NoSize"),
            ("InstallLocation", ""),
            ("QuietUninstallString", "x.exe /S"),
        ],
    );
    apps.app("pc/Hidden", "Yamaha AG Controller")
        .set_value("SystemComponent", &1_u32)
        .unwrap();
    apps.app("pc32/Shown", "Yamaha AG Controller");
    apps.app("user/Steam App 3419430", "Bongo Cat");
    apps.add("user/AddressBook", &[]);
    apps.add("pc/Steam App 271590", &[]);

    let doc = json(&home.run(&["apps", "--json"]), 0);

    assert_eq!(
        names(&doc),
        ["Argus", "Small", "NoSize", "Yamaha AG Controller"]
    );
    assert_eq!(
        doc["apps"][0],
        value!({
            "id": "pc/Argus",
            "name": "Argus",
            "publisher": "Argus contributors",
            "version": "1.2",
            "bytes": 2048,
            "folder": r"C:\Program Files\Argus",
        })
    );
    assert_eq!(doc["apps"][2]["bytes"], Value::Null);
    assert_eq!(doc["apps"][2]["folder"], Value::Null);
    assert_eq!(doc["not_listed"], value!({"entertainment": 1, "system": 3}));
}

#[test]
fn the_same_key_in_two_places_gives_two_ids() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    apps.app("pc/Tool", "Tool");
    apps.app("user/Tool", "Tool");

    let doc = json(&home.run(&["apps", "--json"]), 0);

    assert_eq!(doc["apps"][0]["id"], "pc/Tool");
    assert_eq!(doc["apps"][1]["id"], "user/Tool");
}

#[test]
fn text_has_ids_only_with_paths_and_never_a_name_left_out() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    apps.app("user/obs-key", "Obsidian");
    apps.app("user/Steam App 3419430", "Bongo Cat");
    apps.app("user/redist", "Some Redistributable");

    let short = home.run(&["apps"]);
    expect(&short, 0);
    let short = text(&short);
    let long = home.run(&["apps", "--paths"]);
    expect(&long, 0);
    let long = text(&long);

    assert!(
        short.contains("Obsidian") && short.contains("unknown"),
        "{short}"
    );
    assert!(!short.contains("obs-key"), "{short}");
    assert!(long.contains("user/obs-key"), "{long}");
    for hidden in ["Bongo", "Redistributable"] {
        assert!(!long.contains(hidden), "{long}");
    }
}

#[test]
fn no_keys_give_an_empty_list() {
    let home = Home::new();

    let doc = json(&home.run(&["apps", "--json"]), 0);

    assert!(names(&doc).is_empty());
}

#[test]
fn a_moved_state_folder_has_no_apps() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    apps.app("user/Tool", "Tool");
    let moved = home.dir.path().join("moved");
    std::fs::create_dir_all(&moved).unwrap();

    let output = home
        .command(&["apps", "--json"])
        .env("CCLEAN_HOME", &moved)
        .output()
        .unwrap();

    assert_eq!(
        json(&output, 0),
        value!({"apps": [], "not_listed": {"entertainment": 0, "system": 0}})
    );
}

#[test]
fn check_and_run_do_not_change_with_installed_apps() {
    let home = Home::filled();
    let installed = home.local("Programs/Tool/tool.exe", 50);
    let check = || {
        let mut doc = json(&home.run(&["check", "--json"]), 0);
        doc["disk"] = Value::Null;
        doc
    };
    let before = check();
    let apps = TestApps::new(&home);
    let folder = installed.parent().unwrap().to_str().unwrap().to_owned();
    apps.app("user/Tool", "Tool")
        .set_value("InstallLocation", &folder)
        .unwrap();

    assert_eq!(check(), before);
    let run = json(&home.run(&["run", "--json"]), 0);
    assert_eq!(run["freed_bytes"], 100);
    assert!(installed.exists());
}
