//! Old installers in Downloads.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

use std::fs::{self, File, FileTimes};
use std::os::windows::fs::FileTimesExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::{Home, asked, json, set_age};
use serde_json::Value;

/// Makes the file as old in both of its times.
fn old(path: PathBuf) -> PathBuf {
    let then = SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);
    let times = FileTimes::new().set_created(then).set_modified(then);
    let file = File::options().write(true).open(&path).unwrap();
    file.set_times(times).unwrap();
    path
}

fn installer(home: &Home, name: &str) -> PathBuf {
    old(home.profile(&format!("Downloads/{name}"), 100))
}

fn yes(home: &Home) {
    let stand_ins = home.dir.path().join("stand-ins");
    fs::create_dir_all(&stand_ins).unwrap();
    fs::write(stand_ins.join("answer.txt"), "yes\n").unwrap();
}

fn found(home: &Home) -> Vec<String> {
    let doc = json(&home.run(&["check", "old-installers", "--json"]), 0);
    doc["targets"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            assert_eq!(item["approval"], "ask");
            let path = Path::new(item["path"].as_str().unwrap());
            path.file_name().unwrap().to_string_lossy().into_owned()
        })
        .collect()
}

#[test]
fn only_old_installers_directly_in_downloads_are_found() {
    let home = Home::new();
    for name in [
        "Setup.exe",
        "tool-installer.EXE",
        "x.msi",
        "rufus.exe",
        "uninstall-helper.exe",
        "Setup-UNINSTALL.exe",
        "notes.zip",
        "sub/z.msi",
    ] {
        installer(&home, name);
    }
    home.profile("Downloads/y.msi", 100);
    set_age(&home.profile("Downloads/copied-setup.exe", 100), 40);

    assert_eq!(found(&home), ["Setup.exe", "tool-installer.EXE", "x.msi"]);
}

#[test]
fn item_takes_only_the_named_file() {
    let home = Home::new();
    let one = installer(&home, "one.msi");
    let two = installer(&home, "two.msi");
    yes(&home);

    let args = ["clean", "old-installers", "--json", "--item"];
    home.run(&[&args[..], &[one.to_str().unwrap()]].concat());

    assert!(!one.exists() && two.exists());
}

#[test]
fn a_path_that_is_no_item_is_a_usage_error_that_names_it() {
    let home = Home::new();
    let kept = installer(&home, "one.msi");
    let other = installer(&home, "rufus.exe");
    let path = other.to_str().unwrap();

    for targets in [&["old-installers"][..], &["old-installers", "ai-models"]] {
        let args = [&["clean"], targets, &["--item", path, "--json"]].concat();
        let output = home.run(&args);

        assert_eq!(output.status.code(), Some(2));
        let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("rufus.exe"), "{message}");
    }
    assert!(kept.exists() && other.exists());
}

#[test]
fn a_file_changed_after_the_plan_stays() {
    let home = Home::new();
    let changed = installer(&home, "one.msi");
    let same = installer(&home, "two.msi");
    let plan = json(&home.run(&["plan", "clean", "old-installers", "--json"]), 0);
    fs::write(&changed, b"new").unwrap();
    yes(&home);

    home.run(&["apply", plan["plan"].as_str().unwrap(), "--json"]);

    assert!(changed.exists() && !same.exists());
}

#[test]
fn a_file_in_use_fails() {
    use std::os::windows::fs::OpenOptionsExt;

    let home = Home::new();
    let path = installer(&home, "one.msi");
    let _handle = File::options()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    yes(&home);

    asked(&home.run(&["clean", "old-installers", "--json"]), 3);
    let doc = json(&home.run(&["history", "p1", "--json"]), 0);
    let runs = json(&home.run(&["history", "--json"]), 0);

    assert_eq!(doc["state"], "yes");
    assert_eq!(runs["runs"][0]["items"][0]["result"], "failed");
    assert!(path.exists());
}
