//! `explore`: a folder of a test home by size, and its biggest files. Changes nothing.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::{Home, json, text};
use serde_json::Value;

/// The name, kind and bytes of each entry.
fn entries(report: &Value) -> Vec<(String, String, u64)> {
    let entries = report["entries"].as_array().unwrap();
    entries
        .iter()
        .map(|entry| {
            let path = Path::new(entry["path"].as_str().unwrap());
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                entry["kind"].as_str().unwrap().to_owned(),
                entry["bytes"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn entry(name: &str, kind: &str, bytes: u64) -> (String, String, u64) {
    (name.to_owned(), kind.to_owned(), bytes)
}

fn junction(link: &Path, target: &Path) {
    use std::os::windows::process::CommandExt;

    let output = Command::new("cmd")
        .raw_arg(format!(
            "/C mklink /J \"{}\" \"{}\"",
            link.display(),
            target.display()
        ))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "mklink /J failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn refused(home: &Home, folder: &Path) -> String {
    let output = home.run(&["explore", folder.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{}", folder.display());
    String::from_utf8(output.stderr).unwrap()
}

fn filled() -> Home {
    let home = Home::new();
    home.profile("deep/a/b/c/one.bin", 300);
    home.profile("deep/a/two.bin", 200);
    home.profile("deep/three.bin", 100);
    home.profile("small/x.bin", 10);
    home.profile("file.bin", 50);
    home
}

#[test]
fn adds_up_the_sizes_over_all_levels() {
    let home = filled();

    let report = json(&home.run(&["explore", "--json"]), 0);

    assert_eq!(report["folder"], home.user_profile.to_str().unwrap());
    assert_eq!(report["bytes"], 660);
    assert_eq!(report["total_entries"], 3);
    assert_eq!(report["skipped_dirs"], 0);
    assert_eq!(
        entries(&report),
        [
            entry("deep", "folder", 600),
            entry("file.bin", "file", 50),
            entry("small", "folder", 10),
        ]
    );
}

#[test]
fn takes_a_folder_from_the_current_one() {
    let home = filled();

    let output = home
        .command(&["explore", r".\a\b\..", "--json"])
        .current_dir(home.user_profile.join("deep"))
        .output()
        .unwrap();
    let report = json(&output, 0);

    let folder = home.user_profile.join("deep").join("a");
    assert_eq!(report["folder"], folder.to_str().unwrap());
    assert_eq!(report["bytes"], 500);
}

#[test]
fn the_limit_cuts_the_entries_and_not_the_totals() {
    let home = filled();

    let report = json(&home.run(&["explore", "--limit", "1", "--json"]), 0);
    assert_eq!(entries(&report), [entry("deep", "folder", 600)]);
    assert_eq!(report["total_entries"], 3);
    assert_eq!(report["bytes"], 660);

    let report = json(&home.run(&["explore", "--limit", "0", "--json"]), 0);
    assert_eq!(entries(&report).len(), 3);
}

#[test]
fn the_text_names_each_entry_and_how_many_more_there_are() {
    let home = filled();

    let output = text(&home.run(&["explore", "--limit", "2"]));

    assert!(output.contains(r"600 B  deep\"), "{output}");
    assert!(output.contains("50 B  file.bin\n"), "{output}");
    assert!(output.contains("and 1 more entry"), "{output}");

    let output = text(&home.run(&["explore", "--paths"]));
    let full = home.user_profile.join("deep");
    assert!(
        output.contains(&format!("{}\\", full.display())),
        "{output}"
    );
}

#[test]
fn a_junction_counts_nothing_and_is_not_followed() {
    let home = filled();
    let folder = home.user_profile.join("small");
    junction(&folder.join("link"), &home.user_profile.join("deep"));

    let report = json(
        &home.run(&["explore", folder.to_str().unwrap(), "--json"]),
        0,
    );

    assert_eq!(report["bytes"], 10);
    assert_eq!(
        entries(&report),
        [entry("x.bin", "file", 10), entry("link", "link", 0)]
    );
}

#[test]
fn an_empty_folder_has_no_entries() {
    let home = Home::new();

    let report = json(&home.run(&["explore", "--json"]), 0);

    assert_eq!(report["bytes"], 0);
    assert_eq!(report["total_entries"], 0);
    assert!(entries(&report).is_empty());
}

#[test]
fn a_missing_folder_a_file_and_a_link_are_usage_errors() {
    let home = filled();
    let link = home.user_profile.join("link");
    let real = home.user_profile.join("deep");
    junction(&link, &real);

    let missing = home.user_profile.join("nothing");
    assert!(refused(&home, &missing).contains("there is no folder"));
    let file = home.user_profile.join("file.bin");
    assert!(refused(&home, &file).contains("is a file"));
    let message = refused(&home, &link);
    assert!(message.contains("is a link"), "{message}");
    // The temp folder itself may be named in a short form, so only the end is compared.
    assert!(message.contains("UserProfile\\deep\""), "{message}");
    // A separator at the end must not follow the link.
    let slashed = format!("{}\\", link.display());
    assert!(refused(&home, Path::new(&slashed)).contains("is a link"));
}

#[test]
fn a_deep_tree_is_measured() {
    let home = Home::new();
    let mut folder = home.user_profile.clone();
    for _ in 0..500 {
        folder.push("d");
        fs::create_dir(&folder).unwrap();
    }
    fs::write(folder.join("end.bin"), [0; 7]).unwrap();

    let report = json(&home.run(&["explore", "--json"]), 0);

    assert_eq!(entries(&report), [entry("d", "folder", 7)]);
}

#[test]
fn a_name_that_is_no_unicode_does_not_fail_the_document() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let home = Home::new();
    // Half of a surrogate pair, which NTFS takes.
    let name = OsString::from_wide(&[u16::from(b'a'), 0xD800]);
    fs::write(home.user_profile.join(name), [0; 3]).unwrap();

    let report = json(&home.run(&["explore", "--json"]), 0);

    assert_eq!(entries(&report), [entry("a\u{FFFD}", "file", 3)]);
}

const DEFAULT_MIN_BYTES: u64 = 100 * 1024 * 1024;

/// The path below the profile and the bytes of each file.
fn files(home: &Home, report: &Value) -> Vec<(String, u64)> {
    let files = report["files"].as_array().unwrap();
    files
        .iter()
        .map(|file| {
            let path = Path::new(file["path"].as_str().unwrap());
            (
                path.strip_prefix(&home.user_profile)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                file["bytes"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn file(path: &str, bytes: u64) -> (String, u64) {
    (path.to_owned(), bytes)
}

#[test]
fn files_below_the_default_threshold_are_left_out() {
    let home = filled();

    let report = json(&home.run(&["explore", "--files", "--json"]), 0);

    assert_eq!(report["folder"], home.user_profile.to_str().unwrap());
    assert_eq!(report["min_bytes"], DEFAULT_MIN_BYTES);
    assert_eq!(report["total_matches"], 0);
    assert_eq!(report["skipped_dirs"], 0);
    assert!(files(&home, &report).is_empty());

    let output = text(&home.run(&["explore", "--files"]));
    assert_eq!(output, "No files at or above 100.0 MB.\n");
}

#[test]
fn files_of_any_depth_from_the_threshold_on_are_listed_biggest_first() {
    let home = filled();

    let report = json(
        &home.run(&["explore", "--files", "--min-size", "100", "--json"]),
        0,
    );

    assert_eq!(report["min_bytes"], 100);
    assert_eq!(report["total_matches"], 3);
    assert_eq!(
        files(&home, &report),
        [
            file(r"deep\a\b\c\one.bin", 300),
            file(r"deep\a\two.bin", 200),
            file(r"deep\three.bin", 100),
        ]
    );
}

#[test]
fn a_size_takes_a_binary_suffix() {
    let home = Home::new();
    home.profile("small.bin", 1023);
    home.profile("equal.bin", 1024);

    let report = json(
        &home.run(&["explore", "--files", "--min-size", "1K", "--json"]),
        0,
    );

    assert_eq!(report["min_bytes"], 1024);
    assert_eq!(files(&home, &report), [file("equal.bin", 1024)]);
}

#[test]
fn equal_sizes_sort_by_path() {
    let home = Home::new();
    for name in ["zebra.bin", "alpha.bin", "middle.bin"] {
        home.profile(name, 500);
    }

    let report = json(
        &home.run(&["explore", "--files", "--min-size", "1", "--json"]),
        0,
    );

    assert_eq!(
        files(&home, &report),
        [
            file("alpha.bin", 500),
            file("middle.bin", 500),
            file("zebra.bin", 500),
        ]
    );
}

#[test]
fn the_limit_cuts_the_files_and_not_the_matches() {
    let home = filled();
    let run = |limit| {
        home.run(&[
            "explore",
            "--files",
            "--min-size",
            "1",
            "--limit",
            limit,
            "--json",
        ])
    };

    let report = json(&run("2"), 0);
    assert_eq!(report["total_matches"], 5);
    assert_eq!(files(&home, &report).len(), 2);
    assert_eq!(files(&home, &json(&run("0"), 0)).len(), 5);

    let output = text(&home.run(&["explore", "--files", "--min-size", "1", "--limit", "2"]));
    assert!(
        output.starts_with("Files at or above 1 B: 5 matches (showing 2)\n"),
        "{output}"
    );
    let full = home.user_profile.join(r"deep\a\b\c\one.bin");
    assert!(
        output.contains(&format!("300 B  {}\n", full.display())),
        "{output}"
    );
}

#[test]
fn files_are_listed_from_the_named_folder_and_not_through_a_junction() {
    let home = filled();
    let folder = home.user_profile.join("small");
    junction(&folder.join("link"), &home.user_profile.join("deep"));

    let report = json(
        &home.run(&[
            "explore",
            folder.to_str().unwrap(),
            "--files",
            "--min-size",
            "1",
            "--json",
        ]),
        0,
    );

    assert_eq!(files(&home, &report), [file(r"small\x.bin", 10)]);
}

#[test]
fn a_bad_or_misplaced_min_size_is_a_usage_error() {
    let home = Home::new();

    for (args, expected) in [
        (&["explore", "--files", "--min-size", "lots"][..], "lots"),
        (&["explore", "--files", "--min-size"][..], "--min-size"),
        (&["explore", "--min-size", "1K"][..], "needs --files"),
    ] {
        let mut args = args.to_vec();
        args.push("--json");
        let report = json(&home.run(&args), 2);
        assert_eq!(report["error"]["code"], "usage");
        let message = report["error"]["message"].as_str().unwrap();
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn big_is_gone() {
    let home = Home::new();

    assert_eq!(home.run(&["big"]).status.code(), Some(2));
    let report = json(&home.run(&["big", "--json"]), 2);
    assert_eq!(report["error"]["code"], "usage");
}
