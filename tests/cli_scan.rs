use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_cclean");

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
    fixture.write_local("npm-cache/n.bin", 400);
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

fn category<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|category| category["id"] == id)
        .unwrap_or_else(|| panic!("missing category {id}"))
}

#[test]
fn text_scan_lists_sections_and_never_deletes() {
    let fixture = Fixture::new();
    populate(&fixture);
    let before = fixture.snapshot();

    let output = fixture.command(&["scan"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty());

    let text = stdout(&output);
    for expected in [
        "Safe",
        "Ask first",
        "Dev build caches",
        "Category",
        "Size",
        "Temp files",
        "150 B",
        "Nothing was deleted.",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert_eq!(fixture.snapshot(), before, "scan changed files");
}

#[test]
fn json_scan_matches_contract_and_bytes() {
    let fixture = Fixture::new();
    populate(&fixture);
    let before = fixture.snapshot();

    let output = fixture.command(&["scan", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty());

    let doc: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(doc["total_bytes"], 2450);
    assert_eq!(doc["skipped_dirs"], 0);

    assert_eq!(category(&doc, "temp")["bytes"], 150);
    assert_eq!(category(&doc, "temp")["title"], "Temp files");
    assert_eq!(category(&doc, "temp")["kind"], "safe");
    assert_eq!(
        category(&doc, "temp")["paths"],
        serde_json::json!([fixture.local_appdata.join("Temp")])
    );
    assert_eq!(category(&doc, "npm-cache")["bytes"], 400);
    assert_eq!(category(&doc, "cargo-target")["bytes"], 900);
    assert_eq!(
        category(&doc, "cargo-target")["paths"],
        serde_json::json!([fixture
            .user_profile
            .join("projects")
            .join("app")
            .join("target")])
    );

    let categories = doc["categories"].as_array().unwrap();
    assert_eq!(categories.len(), 10);
    let kinds: Vec<&str> = categories
        .iter()
        .map(|category| category["kind"].as_str().unwrap())
        .collect();
    let mut expected_kinds = vec!["safe"; 5];
    expected_kinds.extend(vec!["ask"; 2]);
    expected_kinds.extend(vec!["dev"; 3]);
    assert_eq!(kinds, expected_kinds);

    for chunk in categories.chunk_by(|a, b| a["kind"] == b["kind"]) {
        let bytes: Vec<u64> = chunk
            .iter()
            .map(|category| category["bytes"].as_u64().unwrap())
            .collect();
        let mut sorted = bytes.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(bytes, sorted, "not sorted by bytes descending");
    }

    assert_eq!(fixture.snapshot(), before, "scan changed files");
}

#[test]
fn json_flag_works_before_and_after_subcommand() {
    let fixture = Fixture::new();
    populate(&fixture);

    let before = fixture.command(&["--json", "scan"]);
    let after = fixture.command(&["scan", "--json"]);
    assert!(before.status.success(), "stderr: {}", stderr(&before));
    assert!(after.status.success(), "stderr: {}", stderr(&after));

    let before_text = stdout(&before);
    let after_text = stdout(&after);
    assert!(before_text.starts_with('{'), "stdout: {before_text}");
    assert_eq!(before_text, after_text);
    let doc: Value = serde_json::from_str(&before_text).unwrap();
    assert_eq!(doc["total_bytes"], 2450);
}

#[test]
fn missing_roots_count_zero() {
    let fixture = Fixture::new();

    let output = fixture.command(&["scan", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(doc["total_bytes"], 0);
    assert_eq!(doc["skipped_dirs"], 0);
    for category in doc["categories"].as_array().unwrap() {
        assert_eq!(category["bytes"], 0, "bytes for {}", category["id"]);
        assert_eq!(category["paths"], serde_json::json!([]));
    }

    let text = fixture.command(&["scan"]);
    assert!(text.status.success());
    assert!(stdout(&text).contains("0 B"));
}

#[test]
fn unknown_flag_with_json_prints_usage_error_doc() {
    let fixture = Fixture::new();

    let output = fixture.command(&["scan", "--colour", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    let doc: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(doc["error"]["code"], "usage");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("--colour"), "message: {message}");
    assert_eq!(doc.as_object().unwrap().len(), 1);
    assert!(stderr(&output).is_empty());

    let output = fixture.command(&["--json", "--bogus"]);
    assert_eq!(output.status.code(), Some(2));
    let doc: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(doc["error"]["code"], "usage");
}
