//! `run` and `clean` without a terminal.

#[allow(dead_code)]
mod common;

use common::{Home, asked, expect, json, reported, set_age, text, why};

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

/// The bin of a test home is the folder `RecycleBin` in it.
fn binned(home: &Home) -> std::path::PathBuf {
    let file = home.dir.path().join("RecycleBin/a.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, [b'x'; 10]).unwrap();
    file
}

#[test]
fn the_recycle_bin_always_asks_and_run_never_empties_it() {
    let home = Home::filled();
    let file = binned(&home);

    let check = json(&home.run(&["check", "recycle-bin", "--json"]), 0);
    let item = &check["targets"][0]["items"][0];
    assert_eq!(item["approval"], "ask");
    assert_eq!(item["bytes"], 10);
    let reason = item["reason"].as_str().unwrap();
    assert!(reason.contains("brought back"), "{reason}");

    json(&home.run(&["run", "--json"]), 0);
    asked(&home.run(&["clean", "recycle-bin", "--json"]), 3);

    assert!(file.exists());
}

#[test]
fn a_moved_state_folder_has_no_recycle_bin() {
    let home = Home::new();
    let moved = home.dir.path().join("moved");
    std::fs::create_dir_all(moved.join("RecycleBin")).unwrap();
    std::fs::write(moved.join("RecycleBin/a.txt"), b"x").unwrap();

    let output = home
        .command(&["check", "recycle-bin", "--json"])
        .env("CCLEAN_HOME", &moved)
        .output()
        .unwrap();

    let doc = json(&output, 0);
    assert!(doc["targets"][0]["items"].as_array().unwrap().is_empty());
}

/// The Windows folder of a test home is `Windows` in it.
fn downloaded_update(home: &std::path::Path) -> std::path::PathBuf {
    let file = home.join("Windows/SoftwareDistribution/Download/a.cab");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, [b'x'; 30]).unwrap();
    file
}

#[test]
fn the_update_cache_needs_admin_rights_and_run_never_takes_it() {
    let home = Home::filled();
    let file = downloaded_update(home.dir.path());

    let check = json(&home.run(&["check", "windows-update-cache", "--json"]), 0);
    let target = &check["targets"][0];
    assert_eq!(target["admin"], true);
    assert_eq!(target["items"][0]["approval"], "ask");
    assert_eq!(target["items"][0]["bytes"], 30);

    let run = json(&home.run(&["run", "--json"]), 0);
    assert_eq!(run["freed_bytes"], 100);
    let items = run["items"].as_array().unwrap();
    assert!(items.iter().all(|i| i["target"] != "windows-update-cache"));
    assert!(file.exists());
}

#[test]
fn a_moved_state_folder_has_no_update_cache() {
    let home = Home::new();
    let moved = home.dir.path().join("moved");
    downloaded_update(&moved);

    let output = home
        .command(&["check", "windows-update-cache", "--json"])
        .env("CCLEAN_HOME", &moved)
        .output()
        .unwrap();

    let doc = json(&output, 0);
    assert!(doc["targets"][0]["items"].as_array().unwrap().is_empty());
}

#[test]
fn piped_input_is_never_a_yes() {
    let home = Home::filled();

    let output = home.run_with_input(&["clean", "torch"], "y\n");

    assert_eq!(output.status.code(), Some(3));
    assert!(home.user_profile.join(".cache/torch/model.pt").exists());
}

#[test]
fn a_partial_run_says_why_in_one_line_beside_the_run_document() {
    let home = Home::protected_temp();
    home.local("Temp/a.tmp", 100);
    home.profile("projects/old/Cargo.toml", 0);
    let old = home.profile("projects/old/target/out", 40);
    set_age(&old, 8);

    let output = home.run(&["run", "--json"]);
    assert_eq!(reported(&output, 1)["state"], "partial");

    // stdout is the run document and nothing else; the reason goes to stderr.
    assert_eq!(text(&output), text(&home.run(&["history", "r1", "--json"])));
    let line = why(&output, 1);
    let path = home.local_appdata.join("Temp");
    assert!(line.contains(path.to_str().unwrap()), "{line}");
    assert!(line.contains("cclean history r1"), "{line}");
}

#[test]
fn a_failed_item_is_exit_one_with_the_report_on_stdout() {
    let home = Home::protected_temp();
    let file = home.local("Temp/a.tmp", 100);

    let doc = reported(&home.run(&["run", "--json"]), 1);
    assert_eq!(doc["state"], "failed");
    assert_eq!(doc["items"][0]["result"], "failed");

    let output = home.run(&["clean", "temp"]);
    assert!(why(&output, 1).starts_with("error: 1 of 1 failed: "));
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
