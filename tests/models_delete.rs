use std::fs;
use std::path::{Path, PathBuf};

use cclean::{
    LauncherUpdate, ModelError, ModelFile, ModelsReport, ProtectedPaths, Roots, delete_models,
    list_models,
};
use tempfile::TempDir;

struct Fixture {
    _dir: TempDir,
    roots: Roots,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let local_appdata = dir.path().join("LocalAppData");
        let user_profile = dir.path().join("UserProfile");
        fs::create_dir_all(&local_appdata).unwrap();
        fs::create_dir_all(&user_profile).unwrap();
        Self {
            _dir: dir,
            roots: Roots {
                local_appdata,
                user_profile,
                processes: cclean::running_model_paths,
            },
        }
    }

    fn write_profile(&self, relative: &str, bytes: usize) -> PathBuf {
        self.write_profile_bytes(relative, &vec![b'x'; bytes])
    }

    fn write_profile_bytes(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        write_file(&self.roots.user_profile, relative, bytes)
    }

    fn list(&self, active: &[PathBuf]) -> ModelsReport {
        list_models(&self.roots, active)
    }
}

fn write_file(base: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
    let path = base.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, bytes).unwrap();
    path
}

fn backup_of(launcher: &Path) -> PathBuf {
    let mut name = launcher.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

fn no_protection() -> ProtectedPaths {
    ProtectedPaths::new(Vec::new())
}

fn normalized_display(path: &Path) -> String {
    let mut out = PathBuf::new();
    for component in path.components() {
        out.push(component.as_os_str());
    }
    out.display().to_string()
}

#[test]
fn dry_run_leaves_snapshot_unchanged_and_reports_planned_updates() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let launcher_bytes = b"@echo off\r\nllama-server.exe --model \"%D%\\models\\Name.basalt\"\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", launcher_bytes);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        false,
    )
    .unwrap();

    assert!(!result.applied);
    assert_eq!(result.total_bytes, 100);
    assert_eq!(result.freed_bytes, 0);
    assert!(result.failed.is_empty());
    assert_eq!(result.models.len(), 1);
    assert_eq!(result.models[0].path, target);
    assert_eq!(result.models[0].bytes, 100);
    assert_eq!(result.models[0].freed_bytes, 0);
    assert_eq!(
        result.launcher_updates,
        vec![LauncherUpdate {
            launcher: launcher.clone(),
            backup: backup_of(&launcher),
            from: target.clone(),
            to: kept.clone(),
        }]
    );
    assert!(target.exists());
    assert_eq!(fs::read(&launcher).unwrap(), launcher_bytes);
    assert!(!backup_of(&launcher).exists());
}

#[test]
fn apply_deletes_only_selected_file_and_counts_freed_bytes() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let other = fixture.write_profile("ai/bonsai/Other.gguf", 200);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        &[target.clone(), target.clone()],
        None,
        true,
    )
    .unwrap();

    assert!(result.applied);
    assert_eq!(result.total_bytes, 100);
    assert_eq!(result.freed_bytes, 100);
    assert!(result.failed.is_empty());
    assert_eq!(result.models.len(), 1);
    assert_eq!(result.models[0].freed_bytes, 100);
    assert!(!target.exists());
    assert!(other.exists());
}

#[test]
fn active_refusal_keeps_file_and_siblings_continue() {
    let fixture = Fixture::new();
    let active = fixture.write_profile("ai/qwen/Active.basalt", 100);
    let idle = fixture.write_profile("ai/bonsai/Idle.gguf", 300);

    let report = fixture.list(std::slice::from_ref(&active));
    let result = delete_models(
        &report,
        &no_protection(),
        &[active.clone(), idle.clone()],
        None,
        true,
    )
    .unwrap();

    assert!(result.applied);
    assert_eq!(result.total_bytes, 400);
    assert_eq!(result.freed_bytes, 300);
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].path, active);
    assert!(result.failed[0].error.contains("model is active"));
    assert!(active.exists());
    assert!(!idle.exists());
    let active_clean = result
        .models
        .iter()
        .find(|model| model.path == active)
        .unwrap();
    assert_eq!(active_clean.freed_bytes, 0);
    let idle_clean = result
        .models
        .iter()
        .find(|model| model.path == idle)
        .unwrap();
    assert_eq!(idle_clean.freed_bytes, 300);
    assert_eq!(result.models[0].path, idle);
}

#[test]
fn protected_path_refusal() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/Protected/Keep.basalt", 100);
    let protected_dir = fixture.roots.user_profile.join("ai").join("Protected");

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &ProtectedPaths::new(vec![protected_dir]),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].path, target);
    assert!(result.failed[0].error.contains("protected path"));
    assert_eq!(result.freed_bytes, 0);
    assert!(target.exists());
}

#[test]
fn unknown_directory_and_exe_return_model_error() {
    let fixture = Fixture::new();
    let model = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let engine_dir = fixture.roots.user_profile.join("ai").join("engine");
    fs::create_dir_all(&engine_dir).unwrap();
    let exe = fixture.write_profile_bytes("ai/engine/server.exe", b"binary");
    let unknown = fixture.roots.user_profile.join("ai").join("missing.gguf");

    let report = fixture.list(&[]);
    let error = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&unknown),
        None,
        false,
    )
    .unwrap_err();
    assert_eq!(error, ModelError::UnknownModel(unknown.clone()));
    assert!(error.to_string().contains("missing.gguf"));
    assert!(error.to_string().contains("cclean check ai-models"));

    let error = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&engine_dir),
        None,
        false,
    )
    .unwrap_err();
    assert_eq!(error, ModelError::UnknownModel(engine_dir.clone()));

    let error = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&exe),
        None,
        false,
    )
    .unwrap_err();
    assert_eq!(error, ModelError::UnknownModel(exe.clone()));

    let manual = ModelsReport {
        total_bytes: 100,
        skipped_dirs: 0,
        models: vec![
            ModelFile {
                path: engine_dir.clone(),
                bytes: 100,
                active: Some(false),
                launchers: Vec::new(),
            },
            ModelFile {
                path: exe.clone(),
                bytes: 100,
                active: Some(false),
                launchers: Vec::new(),
            },
        ],
    };
    assert_eq!(
        delete_models(
            &manual,
            &no_protection(),
            std::slice::from_ref(&engine_dir),
            None,
            false
        )
        .unwrap_err(),
        ModelError::UnknownModel(engine_dir)
    );
    assert_eq!(
        delete_models(
            &manual,
            &no_protection(),
            std::slice::from_ref(&exe),
            None,
            false
        )
        .unwrap_err(),
        ModelError::UnknownModel(exe)
    );
    assert!(model.exists());
}

#[test]
fn unique_kept_model_auto_repoint_rewrites_token_and_creates_exact_bak() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let original = b"@echo off\r\nset D=%~dp0\r\nllama-server.exe --model \"%D%\\models\\Name.basalt\"\r\nrem CRLF test\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    let expected = format!(
        "@echo off\r\nset D=%~dp0\r\nllama-server.exe --model \"{}\"\r\nrem CRLF test\r\n",
        normalized_display(&kept)
    );
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.freed_bytes, 100);
    assert_eq!(result.launcher_updates.len(), 1);
    assert_eq!(result.launcher_updates[0].to, kept);
    assert_eq!(fs::read(&launcher).unwrap(), expected.as_bytes());
    assert_eq!(fs::read(backup_of(&launcher)).unwrap(), original);
    let actual = fs::read_to_string(&launcher).unwrap();
    assert_eq!(actual.matches("\r\n").count(), 4);
    assert!(!target.exists());
    assert!(kept.exists());
}

#[test]
fn absolute_path_token_repoint() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let target_display = normalized_display(&target);
    let kept_display = normalized_display(&kept);
    let bat_original = format!("@echo off\r\nserver.exe -m \"{target_display}\"\r\n");
    let ps1_original = format!("$m = '{target_display}'\r\n");
    let unused = format!("server.exe -m \"{kept_display}\"\r\n");
    let bat = fixture.write_profile_bytes("ai/qwen/abs.cmd", bat_original.as_bytes());
    let ps1 = fixture.write_profile_bytes("ai/qwen/serve.ps1", ps1_original.as_bytes());
    let other = fixture.write_profile_bytes("ai/qwen/other.bat", unused.as_bytes());

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(
        fs::read_to_string(&bat).unwrap(),
        format!("@echo off\r\nserver.exe -m \"{kept_display}\"\r\n")
    );
    assert_eq!(
        fs::read_to_string(&ps1).unwrap(),
        format!("$m = '{kept_display}'\r\n")
    );
    assert_eq!(fs::read_to_string(&other).unwrap(), unused);
    assert_eq!(fs::read(backup_of(&bat)).unwrap(), bat_original.as_bytes());
    assert_eq!(fs::read(backup_of(&ps1)).unwrap(), ps1_original.as_bytes());
    assert!(!target.exists());
}

#[test]
fn repoint_preserves_token_prefix_and_quoting() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let original = b"@echo off\r\nserver.exe --model=Name.basalt\r\nset \"MODEL=Name.basalt\"\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);
    let kept_display = normalized_display(&kept);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(
        fs::read_to_string(&launcher).unwrap(),
        format!(
            "@echo off\r\nserver.exe --model={kept_display}\r\nset \"MODEL={kept_display}\"\r\n"
        )
    );
    assert_eq!(fs::read(backup_of(&launcher)).unwrap(), original);
    assert!(!target.exists());
}

#[test]
fn single_quotes_quote_only_in_ps1_launchers() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/drop.gguf", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let kept_display = normalized_display(&kept);
    let bat_original =
        b"@echo off\r\nrem don't delete drop.gguf\r\nserver.exe --model \"drop.gguf\"\r\n";
    let bat = fixture.write_profile_bytes("ai/qwen/start.bat", bat_original);
    let ps1_original = b"$m = 'drop.gguf'\r\n";
    let ps1 = fixture.write_profile_bytes("ai/qwen/serve.ps1", ps1_original);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(
        fs::read_to_string(&bat).unwrap(),
        format!(
            "@echo off\r\nrem don't delete {kept_display}\r\nserver.exe --model \"{kept_display}\"\r\n"
        )
    );
    assert_eq!(
        fs::read_to_string(&ps1).unwrap(),
        format!("$m = '{kept_display}'\r\n")
    );
    assert_eq!(fs::read(backup_of(&bat)).unwrap(), bat_original);
    assert_eq!(fs::read(backup_of(&ps1)).unwrap(), ps1_original);
    assert!(!target.exists());
}

#[test]
fn shared_launcher_keeps_one_original_backup_across_selected_models() {
    let fixture = Fixture::new();
    let target_a = fixture.write_profile("ai/qwen/NameA.basalt", 100);
    let target_b = fixture.write_profile("ai/qwen/NameB.gguf", 200);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 300);
    let original = b"@echo off\r\nserver.exe --model NameA.basalt --model \"NameB.gguf\"\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);
    let kept_display = normalized_display(&kept);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        &[target_a.clone(), target_b.clone()],
        None,
        true,
    )
    .unwrap();

    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.freed_bytes, 300);
    assert_eq!(result.launcher_updates.len(), 2);
    for update in &result.launcher_updates {
        assert_eq!(update.launcher, launcher);
        assert_eq!(update.backup, backup_of(&launcher));
        assert_eq!(update.to, kept);
    }
    assert!(
        result
            .launcher_updates
            .iter()
            .any(|update| update.from == target_a)
    );
    assert!(
        result
            .launcher_updates
            .iter()
            .any(|update| update.from == target_b)
    );
    assert_eq!(
        fs::read_to_string(&launcher).unwrap(),
        format!("@echo off\r\nserver.exe --model {kept_display} --model \"{kept_display}\"\r\n")
    );
    assert_eq!(fs::read(backup_of(&launcher)).unwrap(), original);
    assert!(!target_a.exists());
    assert!(!target_b.exists());
    assert!(kept.exists());
}

#[test]
fn two_kept_models_without_repoint_to_fails_and_with_repoint_to_succeeds() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept_one = fixture.write_profile("ai/bonsai/One.gguf", 200);
    let kept_two = fixture.write_profile("ai/bonsai/Two.gguf", 300);
    let original = b"@echo off\r\nserver.exe --model Name.basalt\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);

    let report = fixture.list(&[]);
    let failed = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();
    assert_eq!(failed.failed.len(), 1);
    assert!(failed.failed[0].error.contains("start.bat"));
    assert!(failed.failed[0].error.contains("--repoint-to"));
    assert_eq!(failed.freed_bytes, 0);
    assert!(failed.launcher_updates.is_empty());
    assert!(target.exists());
    assert_eq!(fs::read(&launcher).unwrap(), original);

    let dry = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        false,
    )
    .unwrap();
    assert_eq!(dry.failed.len(), 1);
    assert!(dry.failed[0].error.contains("start.bat"));
    assert!(dry.launcher_updates.is_empty());

    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        Some(&kept_two),
        true,
    )
    .unwrap();
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.freed_bytes, 100);
    assert_eq!(result.launcher_updates.len(), 1);
    assert_eq!(result.launcher_updates[0].to, kept_two);
    assert_eq!(
        fs::read_to_string(&launcher).unwrap(),
        format!(
            "@echo off\r\nserver.exe --model {}\r\n",
            normalized_display(&kept_two)
        )
    );
    assert_eq!(fs::read(backup_of(&launcher)).unwrap(), original);
    assert!(!target.exists());
    assert!(kept_one.exists());
    assert!(kept_two.exists());

    let mut selected_report = report.clone();
    selected_report.models.retain(|model| model.path == target);
    let invalid = delete_models(
        &selected_report,
        &no_protection(),
        std::slice::from_ref(&target),
        Some(&kept_one),
        false,
    );
    assert_eq!(invalid.unwrap_err(), ModelError::InvalidRepoint(kept_one));

    let selected = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        Some(&target),
        false,
    );
    assert_eq!(selected.unwrap_err(), ModelError::InvalidRepoint(target));
}

#[test]
fn zero_kept_models_with_launcher_fails_without_launcher_succeeds() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let original = b"@echo off\r\nserver.exe --model Name.basalt\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert_eq!(result.failed.len(), 1);
    assert!(result.failed[0].error.contains("start.bat"));
    assert!(result.failed[0].error.contains("--repoint-to"));
    assert_eq!(result.freed_bytes, 0);
    assert!(target.exists());
    assert_eq!(fs::read(&launcher).unwrap(), original);

    let bare = Fixture::new();
    let only = bare.write_profile("ai/qwen/Alone.basalt", 80);
    let report = bare.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&only),
        None,
        true,
    )
    .unwrap();

    assert!(result.failed.is_empty());
    assert_eq!(result.freed_bytes, 80);
    assert!(result.launcher_updates.is_empty());
    assert!(!only.exists());
}

#[test]
fn invalid_utf8_launcher_fails_without_deleting() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    let kept = fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let original = b"\xff\xfe--model Name.basalt\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/bin.cmd", original);

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].path, target);
    assert!(result.failed[0].error.contains("UTF-8"));
    assert!(result.failed[0].error.contains("bin.cmd"));
    assert_eq!(result.freed_bytes, 0);
    assert!(result.launcher_updates.is_empty());
    assert!(target.exists());
    assert!(kept.exists());
    assert_eq!(fs::read(&launcher).unwrap(), original);
    assert!(!backup_of(&launcher).exists());
}

#[test]
fn existing_bak_is_overwritten_with_current_original() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let original = b"@echo off\r\nserver.exe --model Name.basalt\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);
    let backup = backup_of(&launcher);
    fs::write(&backup, b"older backup\r\n").unwrap();

    let report = fixture.list(&[]);
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(fs::read(&backup).unwrap(), original);
    assert!(!target.exists());
}

#[cfg(windows)]
#[test]
fn blocked_launcher_fails_without_deleting() {
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let original = b"@echo off\r\nserver.exe --model Name.basalt\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);

    let report = fixture.list(&[]);
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&launcher)
        .unwrap();
    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();
    drop(guard);

    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].path, target);
    assert!(result.failed[0].error.contains("start.bat"));
    assert_eq!(result.freed_bytes, 0);
    assert!(target.exists());
    assert_eq!(fs::read(&launcher).unwrap(), original);
}

#[test]
fn a_longer_file_name_is_not_the_deleted_model() {
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/model.gguf", 100);
    let small = fixture.write_profile("ai/qwen/small-model.gguf", 200);
    let original = b"server -m small-model.gguf\r\nserver -m \"my model.gguf\"\r\n(server -m %~dp0model.gguf)\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);
    let other = fixture.write_profile_bytes("ai/qwen/other.bat", b"server -m small-model.gguf\r\n");

    let report = fixture.list(&[]);
    let launchers = |path: &Path| {
        let model = report.models.iter().find(|model| model.path == path);
        model.unwrap().launchers.clone()
    };
    assert_eq!(launchers(&target), vec![launcher.clone()]);
    assert_eq!(launchers(&small), vec![other, launcher.clone()]);

    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(
        fs::read_to_string(&launcher).unwrap(),
        format!(
            "server -m small-model.gguf\r\nserver -m \"my model.gguf\"\r\n(server -m {})\r\n",
            normalized_display(&small)
        )
    );
}

/// The file is open without leave to delete it, as a program that has loaded it may hold it.
#[cfg(windows)]
#[test]
fn a_failed_delete_leaves_the_launchers_as_they_were() {
    use std::os::windows::fs::OpenOptionsExt;

    const SHARE_READ: u32 = 1;
    let fixture = Fixture::new();
    let target = fixture.write_profile("ai/qwen/Name.basalt", 100);
    fixture.write_profile("ai/bonsai/Kept.gguf", 200);
    let original = b"server --model Name.basalt\r\n";
    let launcher = fixture.write_profile_bytes("ai/qwen/start.bat", original);
    let report = fixture.list(&[]);
    let _held = fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(&target)
        .unwrap();

    let result = delete_models(
        &report,
        &no_protection(),
        std::slice::from_ref(&target),
        None,
        true,
    )
    .unwrap();

    assert_eq!(result.failed.len(), 1);
    assert!(result.launcher_updates.is_empty());
    assert_eq!(result.freed_bytes, 0);
    assert_eq!(fs::read(&launcher).unwrap(), original);
    assert!(target.exists());
}
