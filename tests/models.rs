use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use cclean::{ModelFile, ModelsReport, Roots, list_models};
use shared_roots::roots;
use tempfile::TempDir;

#[path = "common/roots.rs"]
mod shared_roots;

struct Fixture {
    dir: TempDir,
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
            dir,
            roots: roots(local_appdata, user_profile),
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

fn model_paths(report: &ModelsReport) -> Vec<PathBuf> {
    report
        .models
        .iter()
        .map(|model| model.path.clone())
        .collect()
}

fn model<'a>(report: &'a ModelsReport, path: &Path) -> &'a ModelFile {
    report
        .models
        .iter()
        .find(|model| model.path == path)
        .unwrap_or_else(|| panic!("missing model {}", path.display()))
}

#[test]
fn discovers_models_across_roots_and_excludes_non_models() {
    let fixture = Fixture::new();
    let alpha = fixture.write_profile("ai/qwen/models/Alpha.basalt", 100);
    let beta = fixture.write_profile("ai/bonsai/models/Beta.gguf", 300);
    let gamma = fixture.write_profile(".cache/basalt/Gamma.basalt", 50);
    let ollama_blob = fixture.write_profile(".ollama/models/blobs/sha256-abc", 200);
    let hf_blob = fixture.write_profile(".cache/huggingface/hub/blobs/ab/sha256-def", 400);
    let hf_weight = fixture.write_profile(
        ".cache/huggingface/hub/models--org--repo/snapshots/abc/weights.safetensors",
        150,
    );
    let torch = fixture.write_profile(".cache/torch/checkpoints/model.pt", 120);

    fixture.write_profile("ai/engine/llama.dll", 30);
    fixture.write_profile("ai/engine/server.exe", 40);
    fixture.write_profile("ai/config/manifest.json", 10);
    fixture.write_profile(".ollama/models/blobs/sha256-partial.partial", 25);
    fixture.write_profile(".ollama/models/manifests/registry/model.json", 5);
    fixture.write_profile(".cache/huggingface/hub/blobs/ab/sha256-def.refs", 1);
    fixture.write_profile(".cache/huggingface/hub/blobs/ab/sha256-def.metadata", 1);
    fixture.write_profile(".cache/huggingface/hub/blobs/ab/sha256-def.lock", 1);
    fixture.write_profile(".cache/huggingface/version.txt", 1);

    let report = fixture.list(&[]);

    assert_eq!(
        model_paths(&report),
        vec![
            hf_blob.clone(),
            beta.clone(),
            ollama_blob.clone(),
            hf_weight.clone(),
            torch.clone(),
            alpha.clone(),
            gamma.clone(),
        ]
    );
    assert_eq!(report.total_bytes, 1320);
    assert_eq!(report.skipped_dirs, 0);
    for model in &report.models {
        assert_eq!(model.active, Some(false));
        assert!(model.launchers.is_empty());
    }

    let json = serde_json::to_value(&report).unwrap();
    let mut top_keys: Vec<&str> = json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    top_keys.sort();
    assert_eq!(top_keys, vec!["models", "skipped_dirs", "total_bytes"]);
    assert_eq!(json["total_bytes"], 1320);
    assert_eq!(json["skipped_dirs"], 0);
    let first = &json["models"][0];
    let mut model_keys: Vec<&str> = first
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    model_keys.sort();
    assert_eq!(model_keys, vec!["active", "bytes", "launchers", "path"]);
    assert_eq!(PathBuf::from(first["path"].as_str().unwrap()), hf_blob);
    assert_eq!(first["bytes"], 400);
    assert_eq!(first["active"], false);
    assert_eq!(first["launchers"].as_array().unwrap().len(), 0);
}

#[test]
fn recognizes_all_model_extensions_case_insensitively() {
    let fixture = Fixture::new();
    let extensions = [
        "gguf",
        "ggml",
        "basalt",
        "safetensors",
        "bin",
        "pt",
        "pth",
        "ckpt",
        "onnx",
        "h5",
    ];
    let mut expected = Vec::new();
    for (index, extension) in extensions.iter().enumerate() {
        let relative = if index % 2 == 0 {
            format!("ai/models/file{index}.{extension}")
        } else {
            format!("ai/models/file{index}.{}", extension.to_uppercase())
        };
        expected.push(fixture.write_profile(&relative, index + 1));
    }
    fixture.write_profile("ai/models/server.exe", 10);
    fixture.write_profile("ai/models/engine.dll", 10);
    fixture.write_profile("ai/models/manifest.json", 10);
    fixture.write_profile("ai/models/notes.txt", 10);
    fixture.write_profile("ai/models/weights.gguf.partial", 10);

    let report = fixture.list(&[]);

    let mut found = model_paths(&report);
    found.sort();
    expected.sort();
    assert_eq!(found, expected);
    assert_eq!(report.models.len(), extensions.len());
}

#[test]
fn launchers_reference_models_by_filename() {
    let fixture = Fixture::new();
    let name_model = fixture.write_profile("ai/qwen4/models/Name.basalt", 100);
    let other_model = fixture.write_profile("ai/bonsai/Other.gguf", 200);

    let start_bat = fixture.write_profile_bytes(
        "ai/qwen4/start.bat",
        b"@echo off\r\nset D=%~dp0\r\nllama-server.exe --model \"%D%\\models\\Name.basalt\"\r\n",
    );
    let abs_launcher = fixture.write_profile_bytes(
        "ai/start-abs.cmd",
        format!(
            "@echo off\r\nset MODEL={}\r\nserver.exe -m \"{}\"\r\n",
            name_model.display(),
            name_model.display()
        )
        .as_bytes(),
    );
    let ps1 = fixture.write_profile_bytes("ai/scripts/serve.ps1", b"$m = 'Name.basalt'\r\n");
    let lossy = fixture.write_profile_bytes("ai/bin.cmd", b"\xff\xfe--model Name.basalt\r\n");
    let other_bat =
        fixture.write_profile_bytes("ai/bonsai/run.cmd", b"server.exe -m Other.gguf\r\n");

    fixture.write_profile_bytes("ai/notes.txt", b"Name.basalt\r\n");
    fixture.write_profile_bytes("ai/node_modules/run.bat", b"Name.basalt\r\n");
    fixture.write_profile_bytes("ai/.venv/run.bat", b"Name.basalt\r\n");
    fixture.write_profile_bytes("ai/.git/run.bat", b"Other.gguf\r\n");

    let report = fixture.list(&[]);

    let mut expected_name = vec![start_bat, abs_launcher, ps1, lossy];
    expected_name.sort();
    assert_eq!(model(&report, &name_model).launchers, expected_name);
    assert_eq!(model(&report, &other_model).launchers, vec![other_bat]);
}

#[cfg(windows)]
#[test]
fn launcher_match_is_case_insensitive_on_windows() {
    let fixture = Fixture::new();
    let model_path = fixture.write_profile("ai/Models/Mixed.BASALT", 100);
    let launcher = fixture.write_profile_bytes("ai/run.bat", b"server -m mixed.basalt\r\n");

    let report = fixture.list(&[]);

    assert_eq!(model(&report, &model_path).launchers, vec![launcher]);
}

#[test]
fn active_paths_are_marked() {
    let fixture = Fixture::new();
    let active_path = fixture.write_profile("ai/Models/Active.basalt", 100);
    let idle_path = fixture.write_profile("ai/Models/Idle.basalt", 200);

    #[cfg(windows)]
    let supplied = fixture
        .roots
        .user_profile
        .join("ai")
        .join("models")
        .join("ACTIVE.BASALT");
    #[cfg(not(windows))]
    let supplied = active_path.clone();

    let report = fixture.list(&[supplied]);

    assert_eq!(model(&report, &active_path).active, Some(true));
    assert_eq!(model(&report, &idle_path).active, Some(false));
}

#[test]
fn sorts_by_bytes_descending_then_path() {
    let fixture = Fixture::new();
    let one = fixture.write_profile("ai/a/One.basalt", 100);
    let two = fixture.write_profile("ai/b/Two.basalt", 100);
    let big = fixture.write_profile("ai/c/Big.gguf", 300);

    let report = fixture.list(&[]);

    assert_eq!(model_paths(&report), vec![big, one, two]);
}

#[test]
fn missing_roots_contribute_nothing() {
    let fixture = Fixture::new();
    let report = fixture.list(&[]);
    assert!(report.models.is_empty());
    assert_eq!(report.total_bytes, 0);
    assert_eq!(report.skipped_dirs, 0);

    let only = fixture.write_profile(".cache/torch/checkpoints/only.bin", 42);
    let report = fixture.list(&[]);
    assert_eq!(model_paths(&report), vec![only]);
    assert_eq!(report.total_bytes, 42);
}

#[test]
fn symlinks_are_not_followed_or_listed() {
    let fixture = Fixture::new();
    let real = fixture.write_profile("ai/real/Real.basalt", 100);
    let outside = fixture.dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let hidden = write_file(&outside, "Hidden.basalt", b"12345");

    let link_file = fixture
        .roots
        .user_profile
        .join("ai")
        .join("real")
        .join("Link.gguf");
    if create_file_symlink(&real, &link_file).is_err() {
        return;
    }
    let link_dir = fixture.roots.user_profile.join("ai").join("linked");
    let _ = create_dir_symlink(&outside, &link_dir);

    let report = fixture.list(&[]);

    assert_eq!(model_paths(&report), vec![real]);
    assert!(!model_paths(&report).contains(&link_file));
    assert!(!model_paths(&report).contains(&hidden));
}

/// The pool is shared by every scan, so the list must wait for it and not give up.
#[test]
fn a_busy_pool_does_not_cut_the_list() {
    let fixture = Fixture::new();
    let one = fixture.write_profile("ai/a/One.basalt", 200);
    let two = fixture.write_profile(".cache/torch/checkpoints/two.pt", 100);
    let threads = rayon::current_num_threads();
    let all_busy = Arc::new(Barrier::new(threads + 1));
    for _ in 0..threads {
        let all_busy = Arc::clone(&all_busy);
        rayon::spawn(move || {
            all_busy.wait();
            thread::sleep(Duration::from_millis(1500));
        });
    }
    all_busy.wait();

    let report = fixture.list(&[]);

    assert_eq!(model_paths(&report), vec![one, two]);
    assert_eq!(report.skipped_dirs, 0);
}

#[cfg(unix)]
#[test]
fn unreadable_directory_is_skipped_and_counted() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    let unreadable = fixture.roots.user_profile.join("ai").join("unreadable");
    fs::create_dir_all(&unreadable).unwrap();
    fs::write(unreadable.join("Hidden.gguf"), b"123").unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();

    let report = fixture.list(&[]);

    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(report.skipped_dirs, 1);
    assert!(report.models.is_empty());
}

#[cfg(windows)]
fn create_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(windows)]
fn create_dir_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

#[cfg(not(windows))]
fn create_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(windows))]
fn create_dir_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}
