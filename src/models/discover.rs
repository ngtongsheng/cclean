use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use jwalk::WalkDir;

use crate::models::active::{names_model, normalize_path, paths_match, real_paths};
use crate::models::launcher;
use crate::models::{ModelFile, ModelsReport};
use crate::roots::Roots;
use crate::scan::{is_link, is_link_entry, is_skip_child_dir};

const SKIP_DIRS: &[&str] = &[".venv", ".git", "node_modules"];
const MODEL_EXTENSIONS: &[&str] = &[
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
const HF_SIDECAR_SUFFIXES: &[&str] = &[".refs", ".metadata", ".lock"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RootKind {
    Ai,
    Ollama,
    Basalt,
    HuggingFace,
    Torch,
}

fn model_roots(roots: &Roots) -> [(RootKind, PathBuf); 5] {
    let profile = &roots.user_profile;
    [
        (RootKind::Ai, profile.join("ai")),
        (RootKind::Ollama, profile.join(".ollama").join("models")),
        (RootKind::Basalt, profile.join(".cache").join("basalt")),
        (
            RootKind::HuggingFace,
            profile.join(".cache").join("huggingface"),
        ),
        (RootKind::Torch, profile.join(".cache").join("torch")),
    ]
}

/// The models there are, and whether a running program uses each. That is unknown for all of
/// them when the programs cannot be read.
pub(crate) fn list_running_models(roots: &Roots) -> ModelsReport {
    match (roots.processes)() {
        Ok(running) => list_models(roots, &running),
        Err(_) => {
            let mut report = list_models(roots, &[]);
            for model in &mut report.models {
                model.active = None;
            }
            report
        }
    }
}

pub fn list_models(roots: &Roots, active: &[PathBuf]) -> ModelsReport {
    let current_dir = env::current_dir().ok();
    // A process may name a model by a link to it, as the HuggingFace cache does.
    let active_real = real_paths(active);

    let mut skipped_dirs = 0;
    let mut models = Vec::new();
    for (kind, root) in model_roots(roots) {
        collect_root(kind, &root, &mut models, &mut skipped_dirs);
    }

    let launchers = launcher::discover(&roots.user_profile.join("ai"));
    for model in &mut models {
        model.launchers = launcher::referencing(&launchers, &model.path);
        let normalized = normalize_path(&model.path, current_dir.as_deref());
        let used = active.iter().any(|named| names_model(named, &normalized))
            || fs::canonicalize(&model.path).is_ok_and(|real| {
                active_real
                    .iter()
                    .any(|candidate| paths_match(&real, candidate))
            });
        model.active = Some(used);
    }

    models.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    let total_bytes = models.iter().map(|model| model.bytes).sum();
    ModelsReport {
        total_bytes,
        skipped_dirs,
        models,
    }
}

fn collect_root(kind: RootKind, root: &Path, models: &mut Vec<ModelFile>, skipped_dirs: &mut u64) {
    match fs::symlink_metadata(root) {
        Ok(meta) => {
            if is_link(&meta) || !meta.is_dir() {
                return;
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(_) => {
            *skipped_dirs += 1;
            return;
        }
    }

    let walker = WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(|_depth, _path, _state, children| {
            children.retain(|child| {
                let Ok(entry) = child else {
                    return true;
                };
                if entry.file_type().is_dir() && is_skip_child_dir(entry.file_name(), SKIP_DIRS) {
                    return false;
                }
                !is_link_entry(entry)
            });
        });

    for entry in walker {
        match entry {
            Ok(entry) => {
                if entry.read_children_error.is_some() {
                    *skipped_dirs += 1;
                    continue;
                }
                if entry.depth == 0 || entry.file_type().is_dir() {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                if is_link(&meta) || !meta.is_file() {
                    continue;
                }
                let entry_path = entry.path();
                let relative = entry_path.strip_prefix(root).unwrap_or(&entry_path);
                if !is_model_file(kind, relative) {
                    continue;
                }
                models.push(ModelFile {
                    path: entry_path,
                    bytes: meta.len(),
                    active: Some(false),
                    launchers: Vec::new(),
                });
            }
            Err(_) => *skipped_dirs += 1,
        }
    }
}

fn is_model_file(kind: RootKind, relative: &Path) -> bool {
    let Some(name) = relative.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if has_extension(name, "exe") || has_extension(name, "dll") {
        return false;
    }
    if kind == RootKind::HuggingFace && is_hf_blob(relative) {
        return !HF_SIDECAR_SUFFIXES
            .iter()
            .any(|suffix| name.to_lowercase().ends_with(suffix));
    }
    if kind == RootKind::Ollama && is_direct_ollama_blob(relative) {
        return !name.to_lowercase().ends_with(".partial");
    }
    MODEL_EXTENSIONS
        .iter()
        .any(|extension| has_extension(name, extension))
}

fn has_extension(name: &str, extension: &str) -> bool {
    let Some((_, file_extension)) = name.rsplit_once('.') else {
        return false;
    };
    file_extension.eq_ignore_ascii_case(extension)
}

fn is_direct_ollama_blob(relative: &Path) -> bool {
    let components: Vec<String> = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    components.len() == 2 && components[0] == "blobs"
}

fn is_hf_blob(relative: &Path) -> bool {
    let components: Vec<String> = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    components.len() >= 3 && components[0] == "hub" && components[1] == "blobs"
}
