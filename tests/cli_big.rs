use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_cclean");
const DEFAULT_MIN_BYTES: u64 = 100 * 1024 * 1024;

struct Fixture {
    dir: TempDir,
    user_profile: PathBuf,
    local_appdata: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let user_profile = dir.path().join("UserProfile");
        let local_appdata = dir.path().join("LocalAppData");
        fs::create_dir_all(&user_profile).unwrap();
        fs::create_dir_all(&local_appdata).unwrap();
        Self {
            dir,
            user_profile,
            local_appdata,
        }
    }

    fn write_profile(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.user_profile, relative, bytes)
    }

    fn tree(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn command(&self, args: &[&str]) -> Output {
        self.command_os(args.iter().map(OsString::from))
    }

    fn command_os<I>(&self, args: I) -> Output
    where
        I: IntoIterator,
        I::Item: Into<OsString>,
    {
        let home = self.dir.path().join("cclean-home");
        let appdata = self.dir.path().join("AppData");
        let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
        Command::new(BIN)
            .args(args)
            .env("LOCALAPPDATA", &self.local_appdata)
            .env("USERPROFILE", &self.user_profile)
            .env("APPDATA", &appdata)
            .env("CCLEAN_HOME", &home)
            .output()
            .unwrap()
    }

    fn command_paths(&self, flags: &[&str], paths: &[&Path]) -> Output {
        let mut args: Vec<OsString> = flags.iter().map(OsString::from).collect();
        args.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
        self.command_os(args)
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

fn files(doc: &Value) -> Vec<(String, u64)> {
    doc["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            (
                file["path"].as_str().unwrap().to_owned(),
                file["bytes"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn path_string(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

#[test]
fn default_threshold_excludes_small_files() {
    let fixture = Fixture::new();
    fixture.write_profile("small.bin", 2048);

    let output = fixture.command(&["big", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty());
    let doc = parse_json(&output);
    assert_eq!(doc["roots"], serde_json::json!([&fixture.user_profile]));
    assert_eq!(doc["min_bytes"], DEFAULT_MIN_BYTES);
    assert_eq!(doc["total_matches"], 0);
    assert_eq!(doc["files"], serde_json::json!([]));

    let output = fixture.command(&["big"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.contains("No files at or above 100.0 MB."),
        "text: {text}"
    );
    assert!(text.contains("Nothing was deleted."), "text: {text}");
}

#[test]
fn min_size_k_excludes_smaller_and_includes_equal() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let too_small = write_file(&tree, "a_1023.bin", 1023);
    let equal = write_file(&tree, "b_1024.bin", 1024);
    let larger = write_file(&tree, "c_2048.bin", 2048);

    let output = fixture.command_paths(&["big", "--json", "--min-size", "1K"], &[&tree]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["roots"], serde_json::json!([&tree]));
    assert_eq!(doc["min_bytes"], 1024);
    assert_eq!(doc["total_matches"], 2);
    assert_eq!(
        files(&doc),
        vec![(path_string(&larger), 2048), (path_string(&equal), 1024),]
    );
    assert!(
        !files(&doc)
            .iter()
            .any(|(path, _)| path == &path_string(&too_small))
    );
}

#[test]
fn min_size_m_filters_by_binary_megabytes() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let one_mib = write_file(&tree, "one.bin", 1024 * 1024);
    let two_mib = write_file(&tree, "two.bin", 2 * 1024 * 1024);

    let output = fixture.command_paths(&["big", "--json", "--min-size", "2M"], &[&tree]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["min_bytes"], 2 * 1024 * 1024);
    assert_eq!(doc["total_matches"], 1);
    assert_eq!(files(&doc), vec![(path_string(&two_mib), 2 * 1024 * 1024)]);
    assert_eq!(fs::metadata(&one_mib).unwrap().len(), 1024 * 1024);
}

#[test]
fn bare_number_is_bytes() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let below = write_file(&tree, "below.bin", 99);
    let equal = write_file(&tree, "equal.bin", 100);

    let output = fixture.command_paths(&["big", "--json", "--min-size", "100"], &[&tree]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["min_bytes"], 100);
    assert_eq!(doc["total_matches"], 1);
    assert_eq!(files(&doc), vec![(path_string(&equal), 100)]);
    assert_eq!(fs::metadata(&below).unwrap().len(), 99);
}

#[test]
fn multiple_paths_are_searched_and_sorted() {
    let fixture = Fixture::new();
    let first = fixture.tree("first");
    let second = fixture.tree("second");
    let small = write_file(&first, "small.bin", 100);
    let medium = write_file(&first, "medium.bin", 300);
    let large = write_file(&second, "large.bin", 500);

    let output = fixture.command_paths(&["big", "--json", "--min-size", "1"], &[&first, &second]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["roots"], serde_json::json!([&first, &second]));
    assert_eq!(doc["total_matches"], 3);
    assert_eq!(
        files(&doc),
        vec![
            (path_string(&large), 500),
            (path_string(&medium), 300),
            (path_string(&small), 100),
        ]
    );
}

#[test]
fn limit_truncates_files_but_keeps_total_matches() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let a = write_file(&tree, "a.bin", 10);
    let b = write_file(&tree, "b.bin", 20);
    let c = write_file(&tree, "c.bin", 30);
    let d = write_file(&tree, "d.bin", 40);
    assert!(a.exists() && b.exists() && c.exists() && d.exists());

    let output = fixture.command_paths(
        &["big", "--json", "--min-size", "1", "--limit", "2"],
        &[&tree],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["total_matches"], 4);
    assert_eq!(
        files(&doc),
        vec![(path_string(&d), 40), (path_string(&c), 30)]
    );

    let output = fixture.command_paths(&["big", "--min-size", "1", "--limit", "2"], &[&tree]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("4 matches"), "text: {text}");
    assert!(text.contains("(showing 2)"), "text: {text}");
    assert!(text.contains("Nothing was deleted."), "text: {text}");

    let output = fixture.command_paths(
        &["big", "--json", "--min-size", "1", "--limit", "0"],
        &[&tree],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["total_matches"], 4);
    assert_eq!(files(&doc).len(), 4);
}

#[test]
fn equal_sizes_sort_by_path_ascending() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let zebra = write_file(&tree, "zebra.bin", 500);
    let alpha = write_file(&tree, "alpha.bin", 500);
    let middle = write_file(&tree, "middle.bin", 500);

    let output = fixture.command_paths(&["big", "--json", "--min-size", "1"], &[&tree]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    let paths: Vec<String> = files(&doc).into_iter().map(|(path, _)| path).collect();
    assert_eq!(
        paths,
        vec![
            path_string(&alpha),
            path_string(&middle),
            path_string(&zebra)
        ]
    );
}

#[test]
fn text_table_names_threshold_count_and_footer() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let long_folder = tree.join("very-long-folder-name-".repeat(4));
    let file = write_file(&long_folder, "large.bin", 1024 * 1024);

    let output = fixture.command_paths(&["big", "--min-size", "1K"], &[&tree]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty());
    let text = stdout(&output);
    for expected in [
        "Files at or above 1.0 KB: 1 match",
        "Path",
        "Size",
        "1.0 MB",
        &path_string(&file),
        "Nothing was deleted.",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert!(!text.contains("showing"), "text: {text}");
    assert_eq!(fs::read(&file).unwrap().len(), 1024 * 1024);
}

#[test]
fn json_flag_works_before_after_and_last() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let file = write_file(&tree, "file.bin", 100);

    let outputs = [
        fixture.command_paths(&["--json", "big", "--min-size", "1"], &[&tree]),
        fixture.command_paths(&["big", "--json", "--min-size", "1"], &[&tree]),
        fixture.command_paths(&["big", "--min-size", "1", "--json"], &[&tree]),
    ];
    for output in &outputs {
        assert!(output.status.success(), "stderr: {}", stderr(output));
        assert!(!stdout(output).is_empty());
    }
    let first = stdout(&outputs[0]);
    assert!(first.starts_with('{'), "stdout: {first}");
    assert_eq!(first, stdout(&outputs[1]));
    assert_eq!(first, stdout(&outputs[2]));
    let doc: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(files(&doc), vec![(path_string(&file), 100)]);
}

#[test]
fn bad_size_is_exit_two_with_json_error_doc() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    write_file(&tree, "file.bin", 100);

    for flags in [
        &["big", "--min-size", "lots", "--json"][..],
        &["--json", "big", "--min-size", "lots"][..],
    ] {
        let output = fixture.command_paths(flags, &[&tree]);
        assert_eq!(output.status.code(), Some(2));
        assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
        let doc = parse_json(&output);
        assert_eq!(doc["error"]["code"], "usage");
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("--min-size"), "message: {message}");
        assert!(message.contains("lots"), "message: {message}");
        assert_eq!(doc.as_object().unwrap().len(), 1);
    }

    let output = fixture.command_paths(&["big", "--min-size", "lots"], &[&tree]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).is_empty(), "stdout: {}", stdout(&output));
    assert!(stderr(&output).contains("--min-size"));
}

#[test]
fn missing_flag_value_is_exit_two() {
    let fixture = Fixture::new();

    let output = fixture.command(&["big", "--json", "--min-size"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["error"]["code"], "usage");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("--min-size"), "message: {message}");

    let output = fixture.command(&["big", "--min-size"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).is_empty(), "stdout: {}", stdout(&output));
    assert!(stderr(&output).contains("--min-size"));
}

#[cfg(windows)]
fn create_junction(link: &Path, target: &Path) {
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

#[cfg(windows)]
#[test]
fn junction_is_skipped() {
    let fixture = Fixture::new();
    let tree = fixture.tree("tree");
    let real = write_file(&tree, "real.bin", 100);

    let outside = fixture.dir.path().join("outside");
    write_file(&outside, "inside-junction.bin", 5000);
    let link = tree.join("linked");
    create_junction(&link, &outside);

    let output = fixture.command_paths(&["big", "--json", "--min-size", "1"], &[&tree]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["total_matches"], 1);
    assert_eq!(files(&doc), vec![(path_string(&real), 100)]);

    fs::remove_dir(&link).unwrap();
}
