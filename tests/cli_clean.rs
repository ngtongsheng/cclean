use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_cclean");
const SAFE_IDS: [&str; 5] = [
    "temp",
    "crashdumps",
    "dxcache",
    "npm-cache",
    "agent-browser",
];
const ALL_IDS: [&str; 10] = [
    "temp",
    "crashdumps",
    "dxcache",
    "npm-cache",
    "agent-browser",
    "huggingface",
    "torch",
    "cargo-target",
    "node-modules",
    "pnpm-store",
];

struct Fixture {
    dir: TempDir,
    local_appdata: PathBuf,
    user_profile: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let local_appdata = dir.path().join("LocalAppData");
        let user_profile = dir.path().join("UserProfile");
        fs::create_dir_all(&local_appdata).unwrap();
        fs::create_dir_all(&user_profile).unwrap();
        Self {
            dir,
            local_appdata,
            user_profile,
        }
    }

    fn write_local(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.local_appdata, relative, bytes)
    }

    fn write_profile(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.user_profile, relative, bytes)
    }

    fn command(&self, args: &[&str]) -> Output {
        let home = self.dir.path().join("cclean-home");
        let appdata = self.dir.path().join("AppData");
        Command::new(BIN)
            .args(args)
            .env("LOCALAPPDATA", &self.local_appdata)
            .env("USERPROFILE", &self.user_profile)
            .env("APPDATA", &appdata)
            .env("CCLEAN_HOME", &home)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        collect_files(self.dir.path(), &mut files);
        files
    }
}

fn write_file(base: &Path, relative: &str, bytes: usize) -> PathBuf {
    let path = base.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, vec![b'x'; bytes]).unwrap();
    path
}

fn collect_files(dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect_files(&path, files);
        } else if meta.is_file() {
            files.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
}

fn populate(fixture: &Fixture) {
    fixture.write_local("Temp/a.tmp", 100);
    fixture.write_local("Temp/sub/b.tmp", 50);
    fixture.write_local("Temp/claude/state.json", 1000);
    fixture.write_local("Temp/opencode/cache.bin", 2000);
    fixture.write_local("npm-cache/n.bin", 400);
    fixture.write_profile(".cache/huggingface/model.bin", 2000);
    fixture.write_profile(".cache/torch/weights.bin", 300);
    fixture.write_profile("projects/app/src/main.rs", 33);
    fixture.write_profile("projects/app/Cargo.toml", 0);
    fixture.write_profile("projects/app/target/debug/out", 900);
    fixture.write_profile("projects/app/node_modules/pkg/index.js", 1000);
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn parse_json(output: &Output) -> Value {
    serde_json::from_str(&stdout(output)).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON: {err}\nstdout: {}\nstderr: {}",
            stdout(output),
            stderr(output)
        )
    })
}

fn categories(doc: &Value) -> &Vec<Value> {
    doc["categories"].as_array().unwrap()
}

fn category<'a>(doc: &'a Value, id: &str) -> &'a Value {
    categories(doc)
        .iter()
        .find(|category| category["id"] == id)
        .unwrap_or_else(|| panic!("missing category {id}"))
}

fn ids(doc: &Value) -> Vec<String> {
    categories(doc)
        .iter()
        .map(|category| category["id"].as_str().unwrap().to_owned())
        .collect()
}

fn removed(
    before: &BTreeMap<PathBuf, Vec<u8>>,
    after: &BTreeMap<PathBuf, Vec<u8>>,
) -> Vec<PathBuf> {
    before
        .keys()
        .filter(|path| !after.contains_key(*path))
        .cloned()
        .collect()
}

#[test]
fn text_clean_is_dry_run_and_leaves_all_files() {
    let fixture = Fixture::new();
    populate(&fixture);
    let before = fixture.snapshot();

    let output = fixture.command(&["clean"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty());

    let text = stdout(&output);
    for expected in [
        "Category",
        "Size",
        "Temp files",
        "npm cache",
        "150 B",
        "Dry run: nothing was deleted. Run with --apply to delete.",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    for unexpected in [
        "HuggingFace cache",
        "Torch cache",
        "Cargo target dirs",
        "node_modules dirs",
        "pnpm store",
    ] {
        assert!(
            !text.contains(unexpected),
            "unexpected {unexpected:?} in:\n{text}"
        );
    }
    assert_eq!(fixture.snapshot(), before, "dry-run changed files");
}

#[test]
fn json_clean_reports_safe_categories_in_scan_order() {
    let fixture = Fixture::new();
    populate(&fixture);
    let before = fixture.snapshot();

    let output = fixture.command(&["clean", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty());

    let doc = parse_json(&output);
    assert_eq!(doc["applied"], false);
    assert_eq!(doc["total_bytes"], 550);
    assert_eq!(doc["freed_bytes"], 0);
    assert_eq!(doc["failed"], serde_json::json!([]));

    let got_ids = ids(&doc);
    let mut expected_ids: Vec<&str> = SAFE_IDS.to_vec();
    expected_ids.sort();
    let mut got_sorted = got_ids.clone();
    got_sorted.sort();
    assert_eq!(got_sorted, expected_ids);
    assert_eq!(
        got_ids,
        vec![
            "npm-cache",
            "temp",
            "agent-browser",
            "crashdumps",
            "dxcache"
        ]
    );

    for category in categories(&doc) {
        assert_eq!(category["kind"], "safe");
        assert_eq!(category["freed_bytes"], 0);
        assert!(category["paths"].is_array());
    }
    assert_eq!(category(&doc, "temp")["bytes"], 150);
    assert_eq!(category(&doc, "temp")["title"], "Temp files");
    assert_eq!(
        category(&doc, "temp")["paths"],
        serde_json::json!([fixture.local_appdata.join("Temp")])
    );
    assert_eq!(category(&doc, "npm-cache")["bytes"], 400);

    let bytes: Vec<u64> = categories(&doc)
        .iter()
        .map(|category| category["bytes"].as_u64().unwrap())
        .collect();
    assert_eq!(bytes, vec![400, 150, 0, 0, 0]);
    assert_eq!(fixture.snapshot(), before, "dry-run JSON changed files");
}

#[test]
fn named_categories_are_selected_order_independent_and_deduped() {
    let fixture = Fixture::new();
    populate(&fixture);

    let first = fixture.command(&["clean", "temp", "huggingface", "temp", "--json"]);
    assert!(first.status.success(), "stderr: {}", stderr(&first));
    let doc = parse_json(&first);
    assert_eq!(ids(&doc), vec!["temp", "huggingface"]);
    assert_eq!(doc["total_bytes"], 2150);

    let second = fixture.command(&["clean", "huggingface", "temp", "--json"]);
    assert!(second.status.success(), "stderr: {}", stderr(&second));
    assert_eq!(stdout(&second), stdout(&first));
}

#[test]
fn unknown_category_is_usage_error() {
    let fixture = Fixture::new();
    populate(&fixture);

    let output = fixture.command(&["clean", "nope", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["error"]["code"], "usage");
    assert_eq!(doc.as_object().unwrap().len(), 1);
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("nope"), "message: {message}");
    for id in ALL_IDS {
        assert!(message.contains(id), "message missing {id}: {message}");
    }

    let text = fixture.command(&["clean", "nope"]);
    assert_eq!(text.status.code(), Some(2));
    assert!(stdout(&text).is_empty(), "stdout: {}", stdout(&text));
    let err = stderr(&text);
    assert!(err.starts_with("error: "), "stderr: {err}");
    assert!(err.contains("nope"), "stderr: {err}");
}

#[test]
fn json_flag_works_before_and_after_subcommand() {
    let fixture = Fixture::new();
    populate(&fixture);

    let before = fixture.command(&["--json", "clean"]);
    let after = fixture.command(&["clean", "--json"]);
    assert!(before.status.success(), "stderr: {}", stderr(&before));
    assert!(after.status.success(), "stderr: {}", stderr(&after));
    assert_eq!(stdout(&before), stdout(&after));
    let doc = parse_json(&before);
    assert_eq!(doc["applied"], false);
}

#[test]
fn apply_json_deletes_temp_keeps_guards_and_sources() {
    let fixture = Fixture::new();
    populate(&fixture);
    let before = fixture.snapshot();

    let output = fixture.command(&["clean", "--apply", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty());

    let doc = parse_json(&output);
    assert_eq!(doc["applied"], true);
    assert_eq!(doc["total_bytes"], 550);
    assert_eq!(doc["freed_bytes"], 550);
    assert_eq!(doc["failed"], serde_json::json!([]));
    assert_eq!(
        ids(&doc),
        vec![
            "npm-cache",
            "temp",
            "agent-browser",
            "crashdumps",
            "dxcache"
        ]
    );
    assert_eq!(category(&doc, "temp")["freed_bytes"], 150);
    assert_eq!(category(&doc, "npm-cache")["freed_bytes"], 400);

    let after = fixture.snapshot();
    let mut expected_removed = vec![
        fixture.local_appdata.join("Temp/a.tmp"),
        fixture.local_appdata.join("Temp/sub/b.tmp"),
        fixture.local_appdata.join("npm-cache/n.bin"),
    ];
    expected_removed.sort();
    assert_eq!(removed(&before, &after), expected_removed);

    let temp_root = fixture.local_appdata.join("Temp");
    assert!(temp_root.is_dir());
    assert!(temp_root.join("claude/state.json").is_file());
    assert!(temp_root.join("opencode/cache.bin").is_file());
    assert!(fixture.local_appdata.join("npm-cache").is_dir());
    assert!(
        fixture
            .user_profile
            .join("projects/app/src/main.rs")
            .is_file()
    );
    assert!(
        fixture
            .user_profile
            .join("projects/app/target/debug/out")
            .is_file()
    );
    assert!(
        fixture
            .user_profile
            .join(".cache/huggingface/model.bin")
            .is_file()
    );
}

#[test]
fn apply_yes_non_tty_deletes_without_prompt() {
    let fixture = Fixture::new();
    populate(&fixture);
    let a = fixture.local_appdata.join("Temp/a.tmp");
    let n = fixture.local_appdata.join("npm-cache/n.bin");

    let output = fixture.command(&["clean", "--apply", "--yes"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Freed:"), "text: {text}");
    assert!(text.contains("550 B"), "text: {text}");
    assert!(!text.contains("Dry run"), "text: {text}");
    assert!(!a.exists());
    assert!(!n.exists());
    assert!(fixture.local_appdata.join("Temp").is_dir());
}

#[test]
fn apply_json_does_not_prompt_or_read_stdin() {
    let fixture = Fixture::new();
    populate(&fixture);
    let a = fixture.local_appdata.join("Temp/a.tmp");

    let output = fixture.command(&["clean", "--json", "--apply"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["applied"], true);
    assert_eq!(doc["freed_bytes"], 550);
    assert!(!a.exists());
}

#[test]
fn protected_local_appdata_fails_exit_one_and_keeps_files() {
    let dir = tempfile::tempdir().unwrap();
    let user_profile = dir.path().join("UserProfile");
    let local_appdata = user_profile.join("vault").join("LocalAppData");
    fs::create_dir_all(&local_appdata).unwrap();
    let fixture = Fixture {
        dir,
        local_appdata,
        user_profile,
    };
    let temp_file = fixture.write_local("Temp/a.tmp", 100);
    let cache_file = fixture.write_local("npm-cache/n.bin", 400);

    let output = fixture.command(&["clean", "--apply", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["applied"], true);
    assert_eq!(doc["freed_bytes"], 0);
    let failed = doc["failed"].as_array().unwrap();
    assert!(!failed.is_empty());
    for failure in failed {
        assert!(failure["path"].is_string());
        assert!(failure["error"].is_string());
    }
    assert_eq!(category(&doc, "temp")["freed_bytes"], 0);
    assert!(temp_file.exists());
    assert!(cache_file.exists());
}
