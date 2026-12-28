use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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

    fn write_profile(&self, relative: &str, bytes: usize) -> PathBuf {
        self.write_profile_bytes(relative, &vec![b'x'; bytes])
    }

    fn write_profile_bytes(&self, relative: &str, bytes: &[u8]) -> PathBuf {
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

    fn command_without_profile(&self, args: &[&str]) -> Output {
        let home = self.dir.path().join("cclean-home");
        let appdata = self.dir.path().join("AppData");
        Command::new(BIN)
            .args(args)
            .env("LOCALAPPDATA", &self.local_appdata)
            .env_remove("USERPROFILE")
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

fn write_file(base: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
    let path: PathBuf = base.join(relative).components().collect();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, bytes).unwrap();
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

fn backup_of(launcher: &Path) -> PathBuf {
    let mut name = launcher.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

fn path_arg(path: &Path) -> String {
    path.display().to_string()
}

fn model_paths(doc: &Value) -> Vec<PathBuf> {
    doc["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| PathBuf::from(model["path"].as_str().unwrap()))
        .collect()
}

#[test]
fn lists_models_json_with_launchers_active_and_sorted_order() {
    let fixture = Fixture::new();
    let big = fixture.write_profile("ai/models/Big.gguf", 400);
    let alpha = fixture.write_profile("ai/models/Alpha.basalt", 100);
    let tiny = fixture.write_profile(".cache/basalt/Tiny.basalt", 50);
    let launcher = fixture.write_profile_bytes(
        "ai/qwen/start.bat",
        b"@echo off\r\nllama-server.exe --model \"%D%\\models\\Alpha.basalt\"\r\n",
    );

    let output = fixture.command(&["models", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));

    let doc = parse_json(&output);
    assert_eq!(doc["total_bytes"], 550);
    assert_eq!(doc["skipped_dirs"], 0);
    assert_eq!(model_paths(&doc), vec![big, alpha.clone(), tiny]);

    let models = doc["models"].as_array().unwrap();
    for model in models {
        assert_eq!(model["active"], false);
        assert!(model["launchers"].is_array());
    }
    let alpha_doc = models
        .iter()
        .find(|model| model["path"].as_str().unwrap() == path_arg(&alpha))
        .unwrap();
    assert_eq!(alpha_doc["bytes"], 100);
    assert_eq!(
        alpha_doc["launchers"],
        serde_json::json!([launcher.display().to_string()])
    );
}

#[test]
fn lists_models_text_with_columns_launchers_and_footer() {
    let fixture = Fixture::new();
    let big = fixture.write_profile("ai/models/Big.gguf", 400);
    let alpha = fixture.write_profile("ai/models/Alpha.basalt", 100);
    let launcher = fixture.write_profile_bytes(
        "ai/qwen/start.bat",
        b"@echo off\r\nllama-server.exe --model Alpha.basalt\r\n",
    );

    let output = fixture.command(&["models"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));

    let text = stdout(&output);
    for expected in [
        "Model",
        "Size",
        "Active",
        "Launchers",
        big.display().to_string().as_str(),
        alpha.display().to_string().as_str(),
        launcher.display().to_string().as_str(),
        "400 B",
        "no",
        "-",
        "Total: 500 B. Nothing was deleted.",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
}

#[test]
fn dry_run_delete_leaves_files_and_reports_planned_launcher_updates() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let launcher = fixture.write_profile_bytes(
        "ai/qwen/start.bat",
        b"@echo off\r\nllama-server.exe --model \"%D%\\models\\Name.basalt\"\r\n",
    );
    let before = fixture.snapshot();

    let output = fixture.command(&["models", "delete", &path_arg(&target), "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));

    let doc = parse_json(&output);
    assert_eq!(doc["applied"], false);
    assert_eq!(doc["total_bytes"], 100);
    assert_eq!(doc["freed_bytes"], 0);
    assert_eq!(doc["failed"], serde_json::json!([]));
    assert_eq!(model_paths(&doc), vec![target.clone()]);
    let updates = doc["launcher_updates"].as_array().unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(
        PathBuf::from(updates[0]["launcher"].as_str().unwrap()),
        launcher
    );
    assert_eq!(
        PathBuf::from(updates[0]["backup"].as_str().unwrap()),
        backup_of(&launcher)
    );
    assert_eq!(PathBuf::from(updates[0]["from"].as_str().unwrap()), target);
    assert_eq!(PathBuf::from(updates[0]["to"].as_str().unwrap()), kept);
    assert_eq!(fixture.snapshot(), before, "dry-run changed files");
}

#[test]
fn dry_run_delete_text_renders_plan_and_repoint_lines() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let launcher = fixture.write_profile_bytes(
        "ai/qwen/start.bat",
        b"@echo off\r\nllama-server.exe --model Name.basalt\r\n",
    );
    let before = fixture.snapshot();

    let output = fixture.command(&["models", "delete", &path_arg(&target)]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));

    let text = stdout(&output);
    for expected in [
        "Model",
        "Size",
        target.display().to_string().as_str(),
        "100 B",
        "Dry run: nothing was deleted. Run with --apply to delete.",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    let repoint_line = format!(
        "Repoint: {} -> {} (backup {})",
        launcher.display(),
        kept.display(),
        backup_of(&launcher).display()
    );
    assert!(
        text.contains(&repoint_line),
        "missing {repoint_line:?} in:\n{text}"
    );
    assert_eq!(fixture.snapshot(), before, "dry-run changed files");
}

#[test]
fn apply_json_deletes_model_repoints_launcher_and_writes_backup() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let original =
        b"@echo off\r\nset D=%~dp0\r\nllama-server.exe --model \"%D%\\models\\Name.basalt\"\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);

    let output = fixture.command(&["models", "delete", &path_arg(&target), "--apply", "--json"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));

    let doc = parse_json(&output);
    assert_eq!(doc["applied"], true);
    assert_eq!(doc["freed_bytes"], 100);
    assert_eq!(doc["failed"], serde_json::json!([]));
    let updates = doc["launcher_updates"].as_array().unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(PathBuf::from(updates[0]["to"].as_str().unwrap()), kept);

    assert!(!target.exists());
    assert!(kept.exists());
    assert_eq!(fs::read(backup_of(&launcher)).unwrap(), original);
    let updated = fs::read_to_string(&launcher).unwrap();
    assert!(
        updated.contains(&kept.display().to_string()),
        "launcher not repointed: {updated}"
    );
}

#[test]
fn apply_yes_non_tty_deletes_without_prompt() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let launcher = fixture.write_profile_bytes(
        "ai/qwen/start.bat",
        b"@echo off\r\nllama-server.exe --model Name.basalt\r\n",
    );
    fixture.write_profile("ai/bonsai/Kept.gguf", 200);

    let output = fixture.command(&["models", "delete", &path_arg(&target), "--apply", "--yes"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));

    let text = stdout(&output);
    assert!(text.contains("Model"), "text: {text}");
    assert!(text.contains("Before"), "text: {text}");
    assert!(text.contains("Freed"), "text: {text}");
    assert!(text.contains("100 B"), "text: {text}");
    assert!(text.contains("Freed: 100 B."), "text: {text}");
    assert!(text.contains("Repointed:"), "text: {text}");
    assert!(!text.contains("Dry run"), "text: {text}");
    assert!(!target.exists());
    assert!(backup_of(&launcher).exists());
}

#[test]
fn apply_without_yes_non_tty_skips_prompt() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);

    let output = fixture.command(&["models", "delete", &path_arg(&target), "--apply"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    assert!(stdout(&output).contains("Freed: 100 B."));
    assert!(!target.exists());
}

#[test]
fn unknown_directory_and_exe_paths_are_usage_errors_naming_the_path() {
    let fixture = Fixture::new();
    fixture.write_profile("ai/qwen/Name.basalt", 100);
    let engine_dir = fixture.user_profile.join("ai").join("engine");
    fs::create_dir_all(&engine_dir).unwrap();
    let exe = fixture.write_profile_bytes("ai/engine/server.exe", b"binary");
    let missing = fixture.user_profile.join("ai").join("missing.gguf");

    for path in [&missing, &engine_dir, &exe] {
        let output = fixture.command(&["models", "delete", &path_arg(path), "--json"]);
        assert_eq!(output.status.code(), Some(2), "path: {}", path.display());
        assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
        let doc = parse_json(&output);
        assert_eq!(doc["error"]["code"], "usage");
        assert_eq!(doc.as_object().unwrap().len(), 1);
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(
            message.contains(&path_arg(path)),
            "message {message} missing path {}",
            path.display()
        );
    }

    let text = fixture.command(&["models", "delete", &path_arg(&missing)]);
    assert_eq!(text.status.code(), Some(2));
    assert!(stdout(&text).is_empty(), "stdout: {}", stdout(&text));
    assert!(
        stderr(&text).starts_with("error: "),
        "stderr: {}",
        stderr(&text)
    );
}

#[test]
fn delete_without_paths_non_tty_is_usage_error() {
    let fixture = Fixture::new();
    fixture.write_profile("ai/qwen/Name.basalt", 100);

    let json = fixture.command(&["models", "delete", "--json"]);
    assert_eq!(json.status.code(), Some(2));
    assert!(stderr(&json).is_empty(), "stderr: {}", stderr(&json));
    let doc = parse_json(&json);
    assert_eq!(doc["error"]["code"], "usage");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("no model paths given"),
        "message: {message}"
    );

    let text = fixture.command(&["models", "delete"]);
    assert_eq!(text.status.code(), Some(2));
    assert!(stdout(&text).is_empty(), "stdout: {}", stdout(&text));
    assert!(
        stderr(&text).contains("no model paths given"),
        "stderr: {}",
        stderr(&text)
    );
}

#[test]
fn unrepointable_launcher_fails_exit_one_then_repoint_to_succeeds() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept_one = fixture.write_profile("ai/bonsai/One.gguf", 200);
    let kept_two = fixture.write_profile("ai/bonsai/Two.gguf", 300);
    let original = b"@echo off\r\nserver.exe --model Name.basalt\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);

    let output = fixture.command(&["models", "delete", &path_arg(&target), "--apply", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["applied"], true);
    assert_eq!(doc["freed_bytes"], 0);
    assert_eq!(doc["launcher_updates"], serde_json::json!([]));
    let failed = doc["failed"].as_array().unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(PathBuf::from(failed[0]["path"].as_str().unwrap()), target);
    let error = failed[0]["error"].as_str().unwrap();
    assert!(error.contains("start.bat"), "error: {error}");
    assert!(error.contains("--repoint-to"), "error: {error}");
    assert!(target.exists());
    assert_eq!(fs::read(&launcher).unwrap(), original);
    assert!(!backup_of(&launcher).exists());
    assert!(kept_one.exists());

    let output = fixture.command(&[
        "models",
        "delete",
        &path_arg(&target),
        "--apply",
        "--json",
        "--repoint-to",
        &path_arg(&kept_two),
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["applied"], true);
    assert_eq!(doc["freed_bytes"], 100);
    assert_eq!(doc["failed"], serde_json::json!([]));
    let updates = doc["launcher_updates"].as_array().unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(PathBuf::from(updates[0]["to"].as_str().unwrap()), kept_two);
    assert!(!target.exists());
    assert!(kept_one.exists());
    assert!(kept_two.exists());
    assert_eq!(fs::read(backup_of(&launcher)).unwrap(), original);
    let updated = fs::read_to_string(&launcher).unwrap();
    assert!(
        updated.contains(&kept_two.display().to_string()),
        "launcher not repointed: {updated}"
    );
}

#[test]
fn json_flag_works_before_and_after_models_subcommands() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);

    let before = fixture.command(&["--json", "models"]);
    let after = fixture.command(&["models", "--json"]);
    assert!(before.status.success(), "stderr: {}", stderr(&before));
    assert!(after.status.success(), "stderr: {}", stderr(&after));
    assert_eq!(stdout(&before), stdout(&after));
    assert_eq!(parse_json(&before)["total_bytes"], 100);

    let before = fixture.command(&["--json", "models", "delete", &path_arg(&target)]);
    let after = fixture.command(&["models", "delete", &path_arg(&target), "--json"]);
    assert!(before.status.success(), "stderr: {}", stderr(&before));
    assert!(after.status.success(), "stderr: {}", stderr(&after));
    assert_eq!(stdout(&before), stdout(&after));
    let doc = parse_json(&after);
    assert_eq!(doc["applied"], false);
    assert_eq!(doc["freed_bytes"], 0);
}

#[test]
fn missing_user_profile_exits_one() {
    let fixture = Fixture::new();

    let output = fixture.command_without_profile(&["--json", "models"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).is_empty(), "stderr: {}", stderr(&output));
    let doc = parse_json(&output);
    assert_eq!(doc["error"]["code"], "failed");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("USERPROFILE"), "message: {message}");
}
