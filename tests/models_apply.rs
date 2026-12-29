//! Applying a plan with models. The library is called directly, because only a person at a
//! terminal can say yes to the command.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use cclean::{
    Consent, ItemResult, Place, Plan, ProcessError, ProtectedPaths, Roots, Run, RunItem, RunState,
    StateFolder, Workplace, apply, find_items, plan_hash, preview_models, read_run, save_plan,
};
use tempfile::TempDir;

const LAUNCHER: &[u8] = b"@echo off\r\nllama-server.exe --model Name.basalt\r\n";

struct Home {
    _dir: TempDir,
    roots: Roots,
    state: StateFolder,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots {
            local_appdata: dir.path().join("Local"),
            user_profile: dir.path().join("Profile"),
            processes: cclean::running_model_paths,
        };
        fs::create_dir_all(&roots.local_appdata).unwrap();
        fs::create_dir_all(&roots.user_profile).unwrap();
        let state = StateFolder::new(&dir.path().join("cclean"));
        Self {
            _dir: dir,
            roots,
            state,
        }
    }

    fn write(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path: PathBuf = self
            .roots
            .user_profile
            .join(relative)
            .components()
            .collect();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    /// A plan of these targets; of the models only the chosen ones.
    fn plan(&self, ids: &[&str], models: &[&Path], repoint_to: Option<&Path>) -> Plan {
        let made = SystemTime::now();
        let mut items = find_items(&self.roots, ids, made, |_| {}).items;
        items.retain(|item| item.target != "ai-models" || models.contains(&item.path.as_path()));
        let repoint_to = repoint_to.map(Path::to_path_buf);
        let plan = save_plan(&self.state, items, repoint_to, made).unwrap();
        // So that whatever a test does next is later on any clock.
        sleep(Duration::from_millis(30));
        plan
    }

    fn apply(&self, plan: &Plan) -> Run {
        let protected = ProtectedPaths::from_roots(&self.roots, &[]);
        apply(
            &self.state,
            Workplace {
                roots: &self.roots,
                protected: &protected,
                place: &Place::MovedState,
                program: Path::new("cclean"),
            },
            &plan.plan,
            Consent::Person(plan_hash(plan).unwrap()),
            SystemTime::now(),
            |_| {},
        )
        .unwrap()
    }
}

fn backup_of(launcher: &Path) -> PathBuf {
    let mut name = launcher.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

fn entry<'a>(run: &'a Run, path: &Path) -> &'a RunItem {
    run.items
        .iter()
        .find(|item| item.path == path)
        .unwrap_or_else(|| panic!("no entry for {}: {:?}", path.display(), run.items))
}

#[test]
fn deletes_the_model_and_records_the_launcher_change_and_its_backup() {
    let home = Home::new();
    let name = home.write("ai/qwen/Name.basalt", &[b'x'; 100]);
    let kept = home.write("ai/bonsai/Kept.gguf", &[b'x'; 200]);
    let launcher = home.write("ai/qwen/start.bat", LAUNCHER);

    let plan = home.plan(&["ai-models"], &[&name], None);
    let run = home.apply(&plan);

    assert_eq!(run.state, RunState::Done);
    assert_eq!(run.freed_bytes, 100);
    assert_eq!(entry(&run, &name).result, ItemResult::Done);
    assert!(!name.exists() && kept.exists());
    assert_eq!(run.launcher_updates.len(), 1);
    assert_eq!(run.launcher_updates[0].launcher, launcher);
    assert_eq!(run.launcher_updates[0].to, kept);
    assert_eq!(run.launcher_updates[0].backup, backup_of(&launcher));
    assert_eq!(fs::read(backup_of(&launcher)).unwrap(), LAUNCHER);
    let script = fs::read_to_string(&launcher).unwrap();
    assert!(script.contains(&kept.display().to_string()), "{script}");
    let saved = read_run(&home.state, &run.run).unwrap();
    assert_eq!(saved.launcher_updates, run.launcher_updates);
}

#[test]
fn a_launcher_that_cannot_be_repointed_keeps_the_model_until_one_is_chosen() {
    let home = Home::new();
    let name = home.write("ai/qwen/Name.basalt", &[b'x'; 100]);
    home.write("ai/bonsai/One.gguf", &[b'x'; 200]);
    let two = home.write("ai/bonsai/Two.gguf", &[b'x'; 300]);
    let launcher = home.write("ai/qwen/start.bat", LAUNCHER);

    let run = home.apply(&home.plan(&["ai-models"], &[&name], None));

    assert_eq!(run.state, RunState::Failed);
    let error = entry(&run, &name).error.clone().unwrap();
    assert!(error.contains("--repoint-to"), "{error}");
    assert!(name.exists());
    assert_eq!(fs::read(&launcher).unwrap(), LAUNCHER);
    assert!(!backup_of(&launcher).exists());

    let run = home.apply(&home.plan(&["ai-models"], &[&name], Some(&two)));

    assert_eq!(run.state, RunState::Done);
    assert!(!name.exists());
    assert_eq!(run.launcher_updates[0].to, two);
}

#[test]
fn a_model_written_after_the_plan_is_skipped() {
    let home = Home::new();
    let name = home.write("ai/qwen/Name.basalt", &[b'x'; 100]);

    let plan = home.plan(&["ai-models"], &[&name], None);
    fs::write(&name, b"new weights").unwrap();
    let run = home.apply(&plan);

    let skipped = entry(&run, &name);
    assert_eq!(skipped.result, ItemResult::Skipped);
    assert_eq!(
        skipped.error.as_deref(),
        Some("changed after the plan was made")
    );
    assert!(name.exists());
}

#[test]
fn no_launcher_is_pointed_into_a_cache_that_the_same_plan_empties() {
    let home = Home::new();
    let name = home.write("ai/qwen/Name.basalt", &[b'x'; 100]);
    let cached = home.write(".cache/torch/other.pt", &[b'x'; 200]);
    let launcher = home.write("ai/qwen/start.bat", LAUNCHER);

    let run = home.apply(&home.plan(&["torch", "ai-models"], &[&name], None));

    // With the cache gone no model is left to point at, so the named model stays.
    let error = entry(&run, &name).error.clone().unwrap();
    assert!(error.contains("--repoint-to"), "{error}");
    assert!(run.launcher_updates.is_empty());
    assert_eq!(fs::read(&launcher).unwrap(), LAUNCHER);
    assert!(name.exists() && !cached.exists());
}

fn unreadable() -> Result<Vec<PathBuf>, ProcessError> {
    Err(ProcessError("access denied".to_owned()))
}

#[test]
fn nothing_that_can_hold_a_model_goes_when_the_processes_cannot_be_read() {
    let mut home = Home::new();
    home.roots.processes = unreadable;
    let name = home.write("ai/qwen/Name.basalt", &[b'x'; 100]);
    home.write("ai/bonsai/Kept.gguf", &[b'x'; 200]);
    let launcher = home.write("ai/qwen/start.bat", LAUNCHER);
    let cached = home.write(".cache/torch/model.pt", &[b'x'; 100]);

    let plan = home.plan(&["ai-models", "torch"], &[&name], None);
    let model = plan.items.iter().find(|item| item.path == name).unwrap();
    assert_eq!(model.model.as_ref().unwrap().active, None);
    let protected = ProtectedPaths::from_roots(&home.roots, &[]);
    let preview = preview_models(&home.roots, &protected, &plan.items, None)
        .unwrap()
        .unwrap();
    assert!(preview.failed[0].error.contains("could not be read"));
    assert!(preview.launcher_updates.is_empty());

    let run = home.apply(&plan);

    assert_eq!(run.state, RunState::Failed);
    for path in [&name, &home.roots.user_profile.join(".cache").join("torch")] {
        let error = entry(&run, path).error.clone().unwrap();
        assert!(error.contains("could not be read"), "{error}");
    }
    assert!(name.exists() && cached.exists());
    assert_eq!(fs::read(&launcher).unwrap(), LAUNCHER);
}

#[test]
fn a_relative_name_of_a_process_covers_every_model_that_ends_with_it() {
    let mut home = Home::new();
    home.roots.processes = || Ok(vec![Path::new("qwen").join("Name.basalt")]);
    let used = home.write("ai/qwen/Name.basalt", &[b'x'; 100]);
    let also_used = home.write("ai/other/qwen/Name.basalt", &[b'x'; 100]);
    let unused = home.write("ai/bonsai/Name.basalt", &[b'x'; 100]);

    let items = find_items(&home.roots, &["ai-models"], SystemTime::now(), |_| {}).items;

    let active = |path: &Path| {
        let item = items.iter().find(|item| item.path == path).unwrap();
        item.model.as_ref().unwrap().active
    };
    assert_eq!(active(&used), Some(true));
    assert_eq!(active(&also_used), Some(true));
    assert_eq!(active(&unused), Some(false));
}

/// The active state comes from the processes that run at the time of the delete.
#[cfg(windows)]
mod active {
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    use cclean::running_model_paths;

    use super::*;

    struct Server(Child);

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A process whose command line names the model, and that waits on its input.
    fn serve(model: &Path) -> Server {
        let child = Command::new("cmd")
            .args(["/d", "/q", "/k", "rem", "--model"])
            .arg(model)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let server = Server(child);
        let until = Instant::now() + Duration::from_secs(10);
        while !running_model_paths()
            .unwrap()
            .iter()
            .any(|path| path == model)
        {
            assert!(Instant::now() < until, "the process was not seen");
            sleep(Duration::from_millis(50));
        }
        server
    }

    #[test]
    fn a_model_that_became_active_after_the_plan_is_kept() {
        let home = Home::new();
        let name = home.write("ai/qwen/Name.basalt", &[b'x'; 100]);

        let plan = home.plan(&["ai-models"], &[&name], None);
        let _server = serve(&name);
        let run = home.apply(&plan);

        assert_eq!(run.state, RunState::Failed);
        let error = entry(&run, &name).error.clone().unwrap();
        assert!(error.contains("model is active"), "{error}");
        assert!(name.exists());
    }

    #[test]
    fn cleaning_a_cache_refuses_the_file_of_an_active_model() {
        for (target, folder) in [
            ("torch", ".cache/torch"),
            ("huggingface", ".cache/huggingface/hub/models--a--b"),
        ] {
            let home = Home::new();
            let used = home.write(&format!("{folder}/used.gguf"), &[b'x'; 100]);
            let unused = home.write(&format!("{folder}/unused.gguf"), &[b'x'; 100]);

            let plan = home.plan(&[target], &[], None);
            let _server = serve(&used);
            let run = home.apply(&plan);

            assert!(used.exists(), "{target}");
            assert!(!unused.exists(), "{target}");
            let error = entry(&run, &used).error.clone().unwrap();
            assert!(error.contains("model is active"), "{target}: {error}");
        }
    }
}
