//! What apps removed by cclean left behind: which names prove that a folder was of such an app,
//! and what speaks against it, and which autostart entries start a program of it that is gone.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::autostart::{AutostartCopy, read_autostart};
use super::command::{is_guid, uninstall_command};
use super::folder::holds_shared;
use super::registry::{AppEntry, AppRegistry};
use crate::clean::{ProtectedPaths, lies_in};
use crate::history::{ItemResult, RemovedApp, Run, history};
use crate::roots::Roots;
use crate::scan::is_link;
use crate::target::APPS;

/// Folder names that many programs share or that say nothing about one app, in lower case.
const SHARED_NAMES: &[&str] = &[
    "adobe",
    "amd",
    "app",
    "appdata",
    "apple",
    "application",
    "application data",
    "apps",
    "bin",
    "cache",
    "caches",
    "common",
    "common files",
    "crashdumps",
    "current",
    "data",
    "desktop",
    "documents",
    "google",
    "install",
    "installer",
    "intel",
    "jetbrains",
    "local",
    "locallow",
    "microsoft",
    "mozilla",
    "npm",
    "npm-cache",
    "nuget",
    "nvidia",
    "nvidia corporation",
    "package cache",
    "packages",
    "pip",
    "pnpm",
    "program",
    "programs",
    "roaming",
    "setup",
    "start menu",
    "system",
    "temp",
    "templates",
    "tmp",
    "update",
    "updater",
    "uv",
    "virtualstore",
    "windows",
];

/// Folders of the user profile that hold the settings, models and files of developer and AI tools,
/// which stay in use when an app of the same name goes.
pub(crate) const TOOL_FOLDERS: &[&str] = &[
    ".agents",
    ".aider",
    ".aitk",
    ".amp",
    ".android",
    ".aws",
    ".azure",
    ".bun",
    ".bundle",
    ".cabal",
    ".cache",
    ".cargo",
    ".chocolatey",
    ".claude",
    ".cline",
    ".cloudflared",
    ".codeium",
    ".codex",
    ".comfy",
    ".composer",
    ".conda",
    ".config",
    ".continue",
    ".copilot",
    ".crush",
    ".cursor",
    ".cursor-server",
    ".deno",
    ".docker",
    ".dotnet",
    ".easyocr",
    ".electron-gyp",
    ".expo",
    ".factory",
    ".fly",
    ".foundry",
    ".gcloud",
    ".gem",
    ".gemini",
    ".ghc",
    ".git",
    ".gk",
    ".gnupg",
    ".goose",
    ".gpt4all",
    ".gradle",
    ".grok",
    ".hermes",
    ".huggingface",
    ".insightface",
    ".ipython",
    ".ivy2",
    ".jan",
    ".julia",
    ".jupyter",
    ".kaggle",
    ".keras",
    ".kilocode",
    ".kimi",
    ".kube",
    ".lemonade",
    ".llama",
    ".lm-studio",
    ".lmstudio",
    ".local",
    ".m2",
    ".matplotlib",
    ".mcp-auth",
    ".minikube",
    ".modelscope",
    ".msty",
    ".netlify",
    ".ngrok",
    ".nimble",
    ".node-gyp",
    ".npm",
    ".nuget",
    ".nv",
    ".nvm",
    ".oci",
    ".ollama",
    ".opencode",
    ".openhands",
    ".paddleocr",
    ".pdm",
    ".pi",
    ".pip",
    ".pnpm-store",
    ".poetry",
    ".pulumi",
    ".pyenv",
    ".qwen",
    ".redhat",
    ".roo",
    ".rustup",
    ".rye",
    ".sbt",
    ".serverless",
    ".sonarlint",
    ".ssh",
    ".stack",
    ".supabase",
    ".swiftpm",
    ".terraform.d",
    ".torch",
    ".transformers",
    ".triton",
    ".u2net",
    ".unsloth",
    ".uv",
    ".vagrant.d",
    ".vercel",
    ".virtualbox",
    ".virtualenvs",
    ".volta",
    ".vs",
    ".vscode",
    ".vscode-insiders",
    ".vscode-server",
    ".wandb",
    ".warp",
    ".windsurf",
    ".wrangler",
    ".yarn",
    ".zed",
    ".zig",
];

/// The words at the end of a publisher name that say what kind of company it is.
const COMPANY_SUFFIXES: &[&str] = &[
    "co",
    "company",
    "corp",
    "corporation",
    "gmbh",
    "inc",
    "incorporated",
    "limited",
    "llc",
    "l.l.c",
    "ltd",
];

const ARCHITECTURES: &[&str] = &[
    "x64", "x86", "x86_64", "amd64", "arm64", "aarch64", "win32", "win64", "64-bit", "32-bit",
    "64bit", "32bit",
];

pub(crate) struct Leftover {
    pub path: PathBuf,
    /// The name of the removed app.
    pub left_by: String,
    pub is_entertainment: bool,
}

/// An autostart entry that starts a program of a removed app which is gone.
pub(crate) struct LeftEntry {
    pub copy: AutostartCopy,
    /// The name of the removed app.
    pub left_by: String,
    pub is_entertainment: bool,
}

#[derive(Default)]
pub(crate) struct Leftovers {
    pub found: Vec<Leftover>,
    pub entries: Vec<LeftEntry>,
    /// How many places could not be looked into.
    pub unreadable: u64,
}

/// What the apps that cclean removed left behind, by the history and the registry as they are
/// now. When either cannot be read nothing is proven, so nothing is found.
pub(crate) fn leftovers(roots: &Roots) -> Leftovers {
    let unknown = Leftovers {
        unreadable: 1,
        ..Leftovers::default()
    };
    let Some(state) = &roots.state else {
        return Leftovers::default();
    };
    // Without a registry every app would look removed.
    if roots.apps == AppRegistry::None {
        return Leftovers::default();
    }
    let Ok(history) = history(state) else {
        return unknown;
    };
    let mut removed: Vec<RemovedApp> = history.runs.into_iter().flat_map(removed_by).collect();
    if removed.is_empty() {
        return Leftovers::default();
    }
    let Ok(installed) = roots.apps.entries() else {
        return unknown;
    };
    removed.retain(|app| installed.iter().all(|entry| entry.id != app.id));
    if removed.is_empty() {
        return Leftovers::default();
    }
    let protected = ProtectedPaths::from_env(roots);
    let mut leftovers = Leftovers::default();
    add_entries(&mut leftovers, &removed, &installed, roots, &protected);

    let removed: Vec<(RemovedApp, Vec<String>)> = removed
        .into_iter()
        .map(|app| {
            let mut names = names(&app.name, &app.key, app.folder.as_deref());
            names
                .retain(|name| name.chars().count() >= 3 && !SHARED_NAMES.contains(&name.as_str()));
            (app, names)
        })
        .collect();
    let claimed_names: Vec<String> = installed
        .iter()
        .flat_map(|app| {
            let name = app.name.as_deref().unwrap_or_default();
            let mut claimed = names(name, app.key(), app.folder.as_deref());
            // A maker's folder holds what each of its apps keeps.
            claimed.extend(
                app.publisher
                    .as_deref()
                    .into_iter()
                    .flat_map(publisher_names),
            );
            claimed
        })
        .collect();

    for place in places(roots) {
        let Ok(folders) = place.folders() else {
            leftovers.unreadable += 1;
            continue;
        };
        for (path, name) in folders {
            let mut left_by = removed
                .iter()
                .filter(|(_, names)| names.contains(&name))
                .map(|(app, _)| app)
                .peekable();
            let Some(newest) = left_by.peek().map(|app| app.name.clone()) else {
                continue;
            };
            if claimed_names.contains(&name)
                || is_claimed(&path, &installed, roots)
                || protected.protects(&path)
                || holds_shared(&path, roots, &protected)
                || lies_in(&path)(state.path())
            {
                continue;
            }
            if fs::read_dir(&path).is_err() {
                leftovers.unreadable += 1;
                continue;
            }
            leftovers.found.push(Leftover {
                path,
                left_by: newest,
                is_entertainment: left_by.any(|app| app.entertainment),
            });
        }
    }
    leftovers
}

/// The apps that this run removed. One without an item may be gone too: the run was cut off, for
/// example by an uninstaller that restarted the PC.
fn removed_by(run: Run) -> impl Iterator<Item = RemovedApp> {
    let Run { apps, items, .. } = run;
    apps.into_iter().filter(move |app| {
        items
            .iter()
            .filter(|item| item.target == APPS && item.path == Path::new(&app.name))
            .all(|item| item.result == ItemResult::Done)
    })
}

/// The autostart entries whose program lay in a folder of a removed app and is gone.
fn add_entries(
    leftovers: &mut Leftovers,
    removed: &[RemovedApp],
    installed: &[AppEntry],
    roots: &Roots,
    protected: &ProtectedPaths,
) {
    let windows = roots.windows.as_deref().map(lies_in);
    let folders: Vec<(&RemovedApp, &PathBuf)> = removed
        .iter()
        .flat_map(|app| {
            [&app.folder, &app.uninstaller_folder]
                .into_iter()
                .flatten()
                .map(move |folder| (app, folder))
        })
        // Only a folder that was of this app alone says whose a program in it was.
        .filter(|(_, folder)| {
            folder.is_absolute()
                && folder.parent().is_some()
                && !windows.as_ref().is_some_and(|inside| inside(folder))
                && !holds_shared(folder, roots, protected)
                && !is_claimed(folder, installed, roots)
        })
        .collect();
    if folders.is_empty() {
        return;
    }
    let autostart = read_autostart(roots);
    leftovers.unreadable += autostart.unreadable;
    for entry in autostart.entries {
        let Some(program) = entry.program else {
            continue;
        };
        let apps: Vec<&RemovedApp> = folders
            .iter()
            .filter(|(_, folder)| lies_in(folder)(&program))
            .map(|(app, _)| *app)
            .collect();
        let is_gone =
            fs::symlink_metadata(&program).is_err_and(|err| err.kind() == ErrorKind::NotFound);
        if let Some(app) = apps.first().filter(|_| is_gone) {
            leftovers.entries.push(LeftEntry {
                copy: entry.copy,
                left_by: app.name.clone(),
                is_entertainment: apps.iter().any(|app| app.entertainment),
            });
        }
    }
}

/// A folder in which apps make a folder of their own.
struct Place {
    path: PathBuf,
    /// Only the folders whose names start with a dot count.
    dotted: bool,
}

fn places(roots: &Roots) -> Vec<Place> {
    let place = |path: &Path| Place {
        path: path.to_path_buf(),
        dotted: false,
    };
    let mut places = vec![
        place(&roots.local_appdata),
        place(&roots.roaming_appdata),
        place(&roots.local_appdata.join("Programs")),
        Place {
            path: roots.user_profile.clone(),
            dotted: true,
        },
    ];
    places.extend(roots.program_data.as_deref().map(place));
    places
}

impl Place {
    /// The real folders directly in it, each with the name that an app would have, in lower case.
    /// A place that is missing or a link has none.
    fn folders(&self) -> std::io::Result<Vec<(PathBuf, String)>> {
        match fs::symlink_metadata(&self.path) {
            Ok(meta) if is_link(&meta) => return Ok(Vec::new()),
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err),
        }
        let mut folders = Vec::new();
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let name = if self.dotted {
                match name.strip_prefix('.') {
                    Some(rest) if !TOOL_FOLDERS.contains(&name.as_str()) => rest.to_owned(),
                    _ => continue,
                }
            } else {
                name
            };
            let meta = entry.metadata()?;
            if meta.is_dir() && !is_link(&meta) {
                folders.push((entry.path(), name));
            }
        }
        Ok(folders)
    }
}

/// Whether the folder or the uninstaller of an installed app lies in `folder`. An uninstall text
/// that cclean refuses to start still names its folder.
pub(crate) fn is_claimed(folder: &Path, installed: &[AppEntry], roots: &Roots) -> bool {
    let is_inside = lies_in(folder);
    let inside_text = format!("{}\\", folder.to_string_lossy().to_lowercase());
    installed.iter().any(|app| {
        app.folder.as_deref().is_some_and(&is_inside)
            || uninstall_command(app, roots).is_ok_and(|command| is_inside(&command.program))
            || [&app.uninstall, &app.quiet_uninstall]
                .into_iter()
                .flatten()
                .any(|text| text.to_lowercase().contains(&inside_text))
    })
}

/// What the folders of an app may be called, in lower case.
fn names(name: &str, key: &str, folder: Option<&Path>) -> Vec<String> {
    let mut names = vec![name.trim(), without_version(name)];
    if !is_guid(key) {
        names.push(key);
    }
    let last_folder = folder
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy());
    names.extend(last_folder.as_deref());
    let mut names: Vec<String> = names.into_iter().map(str::to_lowercase).collect();
    names.sort();
    names.dedup();
    names.retain(|name| !name.is_empty());
    names
}

/// What a folder of this publisher may be called, in lower case.
fn publisher_names(publisher: &str) -> [String; 2] {
    let name = publisher.trim().to_lowercase();
    let mut short = name.as_str();
    while let Some(end) = short.rfind(|c: char| c.is_whitespace() || c == ',')
        && COMPANY_SUFFIXES.contains(&short[end + 1..].trim_end_matches('.'))
    {
        short = short[..end].trim_end_matches(|c: char| c.is_whitespace() || c == ',');
    }
    let short = short.to_owned();
    [name, short]
}

/// `name` without the version and the architecture at its end. A name that is only a version stays.
fn without_version(name: &str) -> &str {
    let mut rest = name.trim();
    loop {
        let shorter = if rest.ends_with(')')
            && let Some(start) = rest.rfind('(')
        {
            let mut words = rest[start + 1..rest.len() - 1].split_whitespace();
            words
                .any(is_version_or_architecture)
                .then(|| &rest[..start])
        } else {
            let start = rest.rfind(char::is_whitespace).unwrap_or(0);
            let word = rest[start..].trim();
            let goes = is_version_or_architecture(word)
                || word == "-"
                || word.eq_ignore_ascii_case("version");
            goes.then(|| &rest[..start])
        };
        match shorter.map(str::trim_end) {
            Some(shorter) if !shorter.is_empty() => rest = shorter,
            _ => return rest,
        }
    }
}

fn is_version_or_architecture(word: &str) -> bool {
    let word = word.trim_matches(',').to_lowercase();
    if ARCHITECTURES.contains(&word.as_str()) {
        return true;
    }
    let version = word.strip_prefix('v').unwrap_or(&word);
    version.starts_with(|first: char| first.is_ascii_digit())
        && (version.chars().all(|letter| letter.is_ascii_digit()) || version.contains('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_and_architecture_at_the_end_go() {
        for (name, short) in [
            ("Python 3.11.9 (64-bit)", "Python"),
            (
                "Ultimate Vocal Remover version 5.6.1",
                "Ultimate Vocal Remover",
            ),
            ("7-Zip 24.08 (x64)", "7-Zip"),
            ("Mozilla Firefox (x64 en-US)", "Mozilla Firefox"),
            ("Tool - v2.0.1-beta x64", "Tool"),
            ("Paint 3D", "Paint 3D"),
            ("Tool (Preview)", "Tool (Preview)"),
            ("Python 3.13 Launcher", "Python 3.13 Launcher"),
            ("2048", "2048"),
            ("(x64)", "(x64)"),
        ] {
            assert_eq!(without_version(name), short, "{name}");
        }
    }

    #[test]
    fn the_kind_of_company_at_the_end_of_a_publisher_goes() {
        for (publisher, short) in [
            ("Acme, Inc.", "acme"),
            ("Acme LLC", "acme"),
            ("Acme Co., Ltd.", "acme"),
            ("Acme Corporation", "acme"),
            ("Acme Co.", "acme"),
            ("Pal Works", "pal works"),
            ("Inc.", "inc."),
        ] {
            assert_eq!(publisher_names(publisher)[1], short, "{publisher}");
        }
    }

    #[test]
    fn a_guid_is_no_name() {
        let folder = Path::new("Programs").join("ToolApp");
        let guid = "{374DE290-123F-4565-9164-39C4925E467B}";

        assert_eq!(
            names("Tool 1.2", guid, Some(&folder)),
            ["tool", "tool 1.2", "toolapp"]
        );
        assert_eq!(names("Tool", "ToolKey", None), ["tool", "toolkey"]);
    }
}
