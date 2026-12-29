//! `run` and `clean` without a terminal.

#[allow(dead_code)]
mod common;

use common::{Home, expect, json, set_age, text};

#[test]
fn run_cleans_only_what_is_free() {
    let home = Home::filled();
    home.profile("projects/app/Cargo.toml", 0);
    let fresh = home.profile("projects/app/target/out", 30);
    home.profile("projects/old/Cargo.toml", 0);
    let old = home.profile("projects/old/target/out", 40);
    set_age(&old, 8);

    let doc = json(&home.run(&["run", "--json"]), 0);

    assert_eq!(doc["state"], "done");
    assert_eq!(doc["freed_bytes"], 140);
    assert_eq!(doc["run"], "r1");
    assert!(!home.local_appdata.join("Temp/a.tmp").exists());
    assert!(!old.exists() && fresh.exists());
    assert!(home.user_profile.join(".cache/torch/model.pt").exists());
}

#[test]
fn clean_without_a_target_prints_the_run_as_text() {
    let home = Home::filled();

    let output = home.run(&["clean"]);

    expect(&output, 0);
    assert!(text(&output).contains("Temp files"));
    assert!(!home.local_appdata.join("Temp/a.tmp").exists());
}

#[test]
fn a_named_free_target_is_cleaned_alone() {
    let home = Home::filled();
    let dump = home.local("CrashDumps/a.dmp", 50);

    let doc = json(&home.run(&["clean", "crashdumps", "--json"]), 0);

    assert_eq!(doc["freed_bytes"], 50);
    assert!(!dump.exists() && home.local_appdata.join("Temp/a.tmp").exists());
}

#[test]
fn piped_input_is_never_a_yes() {
    let home = Home::filled();

    let output = home.run_with_input(&["clean", "torch"], "y\n");

    assert_eq!(output.status.code(), Some(3));
    assert!(home.user_profile.join(".cache/torch/model.pt").exists());
}

#[test]
fn a_failed_item_is_exit_one_with_the_report_on_stdout() {
    let home = Home::protected_temp();
    let file = home.local("Temp/a.tmp", 100);

    let doc = json(&home.run(&["run", "--json"]), 1);
    assert_eq!(doc["state"], "failed");
    assert_eq!(doc["items"][0]["result"], "failed");

    let output = home.run(&["clean", "temp"]);
    expect(&output, 1);
    assert!(text(&output).contains("protected path"));
    assert!(file.exists());
}

#[cfg(windows)]
#[test]
fn a_file_in_use_is_skipped_and_the_run_is_done() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let home = Home::new();
    let locked = home.local("Temp/locked.bin", 100);
    let _handle = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();

    let doc = json(&home.run(&["run", "--json"]), 0);

    assert_eq!(doc["state"], "done");
    assert!(
        doc["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["result"] == "skipped")
    );
}

#[cfg(windows)]
#[test]
fn files_in_use_are_counted_in_one_line() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let home = Home::new();
    let handles: Vec<_> = ["Temp/one.bin", "Temp/two.bin"]
        .map(|name| {
            let locked = home.local(name, 100);
            OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(locked)
                .unwrap()
        })
        .into();

    let output = home.run(&["run"]);

    expect(&output, 0);
    let text = text(&output);
    assert!(text.contains("2 files in use were left"), "{text}");
    assert!(!text.contains("one.bin"), "{text}");
    drop(handles);
}
