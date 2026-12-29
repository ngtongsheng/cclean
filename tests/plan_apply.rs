use std::env;
use std::fs::{self, File, FileTimes};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use cclean::{
    ApplyError, Approval, Consent, Item, ItemResult, Place, Plan, ProtectedPaths, Roots, Run,
    RunItem, RunState, StateError, StateFolder, Workplace, apply, find_items, history, plan_hash,
    read_plan, read_run, save_plan,
};
use serde_json::{Value, json};
use shared_roots::roots;
use tempfile::TempDir;

#[path = "common/roots.rs"]
mod shared_roots;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

struct Home {
    dir: TempDir,
    roots: Roots,
    state: StateFolder,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let roots = roots_in(dir.path());
        fs::create_dir_all(&roots.local_appdata).unwrap();
        fs::create_dir_all(&roots.user_profile).unwrap();
        let state = StateFolder::new(&dir.path().join("cclean"));
        Self { dir, roots, state }
    }

    fn local(&self, relative: &str) -> PathBuf {
        write_file(&self.roots.local_appdata.join(relative))
    }

    fn profile(&self, relative: &str) -> PathBuf {
        write_file(&self.roots.user_profile.join(relative))
    }

    /// A Cargo project whose build output has one file of this age. Returns that file.
    fn build_output(&self, project: &str, age: Duration) -> PathBuf {
        self.profile(&format!("projects/{project}/Cargo.toml"));
        let file = self.profile(&format!("projects/{project}/target/debug/{project}.o"));
        set_age(&file, age);
        file
    }

    fn plan(&self, ids: &[&str]) -> Plan {
        let made = SystemTime::now();
        let items = find_items(&self.roots, ids, made, |_| {}).items;
        let plan = save_plan(&self.state, items, None, made).unwrap();
        // So that whatever a test does next is later on any clock.
        sleep(Duration::from_millis(30));
        plan
    }

    fn apply_at(&self, plan: &str, consent: Consent, now: SystemTime) -> Result<Run, ApplyError> {
        let protected = ProtectedPaths::from_roots(&self.roots, &[]);
        apply(
            &self.state,
            Workplace {
                roots: &self.roots,
                protected: &protected,
                place: &Place::MovedState,
                program: Path::new("cclean"),
            },
            plan,
            consent,
            now,
            |_| {},
        )
    }

    fn apply(&self, plan: &Plan, consent: Consent) -> Run {
        self.apply_at(&plan.plan, consent, SystemTime::now())
            .unwrap()
    }

    /// The yes of a person who sees the plan as it is saved now.
    fn yes(&self, plan: &Plan) -> Consent {
        let plan = read_plan(&self.state, &plan.plan).unwrap();
        Consent::Person(plan_hash(&plan).unwrap())
    }

    fn plan_file(&self, plan: &Plan) -> PathBuf {
        let name = format!("{}.json", plan.plan);
        self.state.path().join("plans").join(name)
    }

    fn edit_plan(&self, plan: &Plan, change: impl FnOnce(&mut Value)) {
        let path = self.plan_file(plan);
        let mut saved = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut saved);
        fs::write(&path, saved.to_string()).unwrap();
    }
}

fn roots_in(home: &Path) -> Roots {
    roots(home.join("Local"), home.join("Profile"))
}

/// Every file of these tests has 10 bytes.
fn write_file(path: &Path) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, [b'x'; 10]).unwrap();
    path.to_path_buf()
}

fn set_age(path: &Path, age: Duration) {
    let modified = FileTimes::new().set_modified(SystemTime::now() - age);
    let file = File::options().write(true).open(path).unwrap();
    file.set_times(modified).unwrap();
}

fn entry<'a>(run: &'a Run, path: &Path) -> &'a RunItem {
    run.items
        .iter()
        .find(|item| item.path == path)
        .unwrap_or_else(|| panic!("no entry for {}: {run:?}", path.display()))
}

fn error(item: &RunItem) -> &str {
    item.error.as_deref().expect("an error text")
}

#[test]
fn deletes_what_was_planned_and_reports_it() {
    let home = Home::new();
    let file = home.local("Temp/sub/a.tmp");
    let build = home.build_output("app", DAY * 10);
    let plan = home.plan(&["temp", "cargo-target"]);
    assert!(file.exists() && build.exists());

    let run = home.apply(&plan, Consent::FreeOnly);

    assert_eq!(run.state, RunState::Done);
    assert_eq!(run.freed_bytes, 20);
    assert!(run.ended_at_ms.is_some());
    assert!(!home.roots.local_appdata.join("Temp/sub").exists());
    assert!(!home.roots.user_profile.join("projects/app/target").exists());
    assert!(
        home.roots
            .user_profile
            .join("projects/app/Cargo.toml")
            .exists()
    );
    assert_eq!(read_run(&home.state, &run.run).unwrap(), run);

    let json = serde_json::to_value(&run).unwrap();
    assert_eq!(json["run"], "r1");
    assert_eq!(json["plan"], "p1");
    assert_eq!(json["state"], "done");
    assert_eq!(
        json["items"][0],
        json!({
            "target": "temp",
            "path": home.roots.local_appdata.join("Temp"),
            "result": "done",
            "freed_bytes": 10,
            "error": null,
        })
    );
}

#[test]
fn a_file_added_after_the_plan_stays() {
    let home = Home::new();
    let old = home.local("Temp/old.tmp");
    let old_in_folder = home.local("Temp/sub/old.tmp");
    let plan = home.plan(&["temp"]);
    let added = home.local("Temp/sub/added.tmp");
    // A copy keeps the old time of change of its source.
    let copied = home.local("Temp/copied.tmp");
    set_age(&copied, DAY * 30);
    let in_new_folder = home.local("Temp/new/file.tmp");
    let empty_new_folder = home.roots.local_appdata.join("Temp/empty");
    fs::create_dir(&empty_new_folder).unwrap();

    let run = home.apply(&plan, Consent::FreeOnly);

    assert_eq!(run.state, RunState::Done);
    assert_eq!(run.freed_bytes, 20);
    assert_eq!(run.items.len(), 1, "new files are not listed: {run:?}");
    assert!(!old.exists() && !old_in_folder.exists());
    assert!(added.exists() && copied.exists() && in_new_folder.exists());
    assert!(empty_new_folder.exists());
}

#[test]
fn a_file_changed_after_the_plan_is_skipped() {
    let home = Home::new();
    let changed = home.local("Temp/changed.tmp");
    let same = home.local("Temp/same.tmp");
    let plan = home.plan(&["temp"]);
    fs::write(&changed, "new content").unwrap();

    let run = home.apply(&plan, Consent::FreeOnly);

    assert_eq!(run.state, RunState::Done);
    assert_eq!(entry(&run, &changed).result, ItemResult::Skipped);
    assert!(error(entry(&run, &changed)).contains("changed after the plan"));
    assert!(changed.exists() && !same.exists());
}

#[test]
fn a_file_still_open_for_writing_counts_as_changed() {
    let home = Home::new();
    let build = home.build_output("app", DAY * 10);
    let log = home.local("Temp/log.txt");
    let mut writers = [&build, &log].map(|p| File::options().append(true).open(p).unwrap());
    let plan = home.plan(&["temp", "cargo-target"]);
    for writer in &mut writers {
        writer.write_all(b"more").unwrap();
    }

    let run = home.apply(&plan, Consent::FreeOnly);

    assert!(log.exists() && build.exists(), "{run:?}");
    assert_eq!(entry(&run, &log).result, ItemResult::Skipped);
    drop(writers);
}

#[test]
fn build_output_with_a_newer_file_stays_whole() {
    let home = Home::new();
    let free = home.build_output("free", DAY * 10);
    let ask = home.build_output("ask", DAY);
    let plan = home.plan(&["cargo-target"]);
    home.profile("projects/free/target/debug/new.o");
    fs::write(&ask, "new content").unwrap();

    let run = home.apply(&plan, home.yes(&plan));

    assert_eq!(run.state, RunState::Done);
    assert_eq!(run.freed_bytes, 0);
    assert!(free.exists() && ask.exists());
    for (project, reason) in [
        ("free", "no longer free"),
        ("ask", "changed after the plan"),
    ] {
        let target = home
            .roots
            .user_profile
            .join(format!("projects/{project}/target"));
        let item = entry(&run, &target);
        assert_eq!(item.result, ItemResult::Skipped);
        assert!(error(item).contains(reason), "{item:?}");
    }
}

#[test]
fn an_item_that_is_no_longer_free_is_skipped() {
    let home = Home::new();
    let build = home.build_output("app", DAY * 3);
    let model = home.profile(".cache/torch/model.pt");
    let plan = home.plan(&["torch", "cargo-target"]);
    home.edit_plan(&plan, |saved| {
        for item in saved["items"].as_array_mut().unwrap() {
            item["approval"] = json!("free");
            item["reason"] = Value::Null;
        }
    });

    let run = home.apply(&plan, Consent::FreeOnly);

    assert!(build.exists() && model.exists());
    assert_eq!(run.items.len(), 2);
    for item in &run.items {
        assert_eq!(item.result, ItemResult::Skipped);
        assert!(error(item).contains("no longer free"), "{item:?}");
    }
}

#[test]
fn an_edited_plan_deletes_nothing_elsewhere() {
    let home = Home::new();
    let note = home.profile("vault/target/note.md");
    let document = home.profile("Documents/letter.txt");
    let source = home.profile("projects/app/src/main.rs");
    let sibling = home.profile("projects/app/target/debug/app.o");
    let unrelated = home.dir.path().join("elsewhere/file.txt");
    write_file(&unrelated);
    home.local("Temp/a.tmp");
    let plan = home.plan(&["temp"]);

    let paths = [
        ("cargo-target", home.roots.user_profile.join("vault/target")),
        ("temp", home.roots.user_profile.join("Documents")),
        ("temp", home.roots.user_profile.join("projects/../vault")),
        (
            "cargo-target",
            home.roots.user_profile.join("projects/app/src"),
        ),
        // Without a Cargo.toml it is not known to be build output.
        (
            "cargo-target",
            home.roots.user_profile.join("projects/app/target"),
        ),
        ("temp", unrelated.parent().unwrap().to_path_buf()),
        ("no-such-target", unrelated.clone()),
    ];
    home.edit_plan(&plan, |saved| {
        saved["items"] = paths
            .iter()
            .map(|(target, path)| {
                json!({"target": target, "path": path, "bytes": 1, "approval": "free", "reason": null})
            })
            .collect();
    });

    let run = home.apply(&plan, home.yes(&plan));

    for file in [&note, &document, &source, &sibling, &unrelated] {
        assert!(file.exists(), "{} is gone", file.display());
    }
    assert!(home.roots.local_appdata.join("Temp/a.tmp").exists());
    assert_eq!(run.freed_bytes, 0);
    assert_eq!(run.state, RunState::Failed);
    let results: Vec<ItemResult> = run.items.iter().map(|item| item.result).collect();
    assert_eq!(results[..3], [ItemResult::Failed; 3]);
    assert_eq!(results[3..], [ItemResult::Skipped; 4]);
}

#[test]
fn a_plan_works_once() {
    let home = Home::new();
    home.local("Temp/a.tmp");
    let plan = home.plan(&["temp"]);
    let run = home.apply(&plan, Consent::FreeOnly);
    let later = home.local("Temp/later.tmp");

    let again = home.apply_at(&plan.plan, Consent::FreeOnly, SystemTime::now());

    match again {
        Err(ApplyError::AlreadyUsed { plan, run: by }) => {
            assert_eq!((plan.as_str(), by), ("p1", run.run));
        }
        other => panic!("{other:?}"),
    }
    assert!(later.exists());
    assert_eq!(history(&home.state).unwrap().runs.len(), 1);
}

#[test]
fn a_plan_works_for_24_hours() {
    let home = Home::new();
    let file = home.local("Temp/a.tmp");
    let plan = home.plan(&["temp"]);
    let made = SystemTime::UNIX_EPOCH + Duration::from_millis(plan.made_at_ms);

    for now in [made + DAY + Duration::from_millis(1), made - DAY] {
        let result = home.apply_at(&plan.plan, home.yes(&plan), now);
        assert!(
            matches!(result, Err(ApplyError::TooOld { .. })),
            "{result:?}"
        );
    }
    assert!(file.exists());

    let run = home.apply_at(&plan.plan, Consent::FreeOnly, made + DAY);
    assert_eq!(run.unwrap().state, RunState::Done);
    assert!(!file.exists());
}

#[test]
fn an_ask_item_needs_a_person() {
    let home = Home::new();
    let temp = home.local("Temp/a.tmp");
    let model = home.profile(".cache/torch/model.pt");
    let plan = home.plan(&["temp", "torch"]);

    match home.apply_at(&plan.plan, Consent::FreeOnly, SystemTime::now()) {
        Err(ApplyError::NeedsYes { items, .. }) => {
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].target, "torch");
        }
        other => panic!("{other:?}"),
    }
    assert!(temp.exists() && model.exists());
    assert!(history(&home.state).unwrap().runs.is_empty());

    // The refusal did not use up the plan.
    let run = home.apply(&plan, home.yes(&plan));
    assert_eq!(run.state, RunState::Done);
    assert!(!temp.exists() && !model.exists());
}

#[test]
fn cclean_never_deletes_its_own_state() {
    let mut home = Home::new();
    let file = home.local("Temp/deep/a.tmp");
    home.state = StateFolder::new(&home.roots.local_appdata.join("Temp/deep/cclean"));
    let first = home.plan(&["temp"]);
    home.apply(&first, Consent::FreeOnly);
    assert!(!file.exists());

    let second = home.plan(&["temp"]);
    let run = home.apply(&second, Consent::FreeOnly);
    assert_eq!(run.state, RunState::Done);
    assert_eq!(run.items.len(), 1, "{run:?}");

    assert!(read_plan(&home.state, "p1").is_ok());
    let runs: Vec<String> = history(&home.state)
        .unwrap()
        .runs
        .into_iter()
        .map(|run| run.run)
        .collect();
    assert_eq!(runs, ["r2", "r1"]);
}

#[test]
fn an_unknown_plan_is_refused() {
    let home = Home::new();
    let file = home.local("Temp/a.tmp");
    let plan = home.plan(&["temp"]);
    let yes = home.yes(&plan);
    let refusal = |id: &str| {
        home.apply_at(id, yes, SystemTime::now())
            .unwrap_err()
            .to_string()
    };

    for id in ["p2", "p01", "r1", "../plans/p1", ""] {
        assert!(refusal(id).contains("there is no plan"), "{id}");
    }
    home.edit_plan(&plan, |saved| saved["version"] = json!(2));
    assert!(refusal("p1").contains("format version 2"));
    fs::write(home.plan_file(&plan), "{").unwrap();
    assert!(refusal("p1").contains("damaged"));
    assert!(file.exists());
}

#[test]
fn only_the_newest_plans_are_kept() {
    let home = Home::new();
    let item = Item {
        target: "temp".to_owned(),
        path: PathBuf::from("Temp"),
        bytes: 1,
        newest: None,
        approval: Approval::Free,
        model: None,
    };
    for _ in 0..52 {
        save_plan(&home.state, vec![item.clone()], None, SystemTime::now()).unwrap();
    }

    let gone = read_plan(&home.state, "p2");
    assert!(matches!(gone, Err(StateError::NotFound { .. })), "{gone:?}");
    assert_eq!(read_plan(&home.state, "p3").unwrap().items, [item]);
    assert!(read_plan(&home.state, "p52").is_ok());
}

#[test]
fn a_damaged_run_does_not_hide_the_others() {
    let home = Home::new();
    for _ in 0..2 {
        let plan = home.plan(&["temp"]);
        home.apply(&plan, Consent::FreeOnly);
    }
    let damaged = home.state.path().join("runs").join("r1.json");
    fs::write(&damaged, "{").unwrap();

    let history = history(&home.state).unwrap();

    assert_eq!(history.runs.len(), 1);
    assert_eq!(history.runs[0].run, "r2");
    assert_eq!(history.unreadable, [damaged]);
}

/// Kills the process when the test ends, also when it fails.
struct Helper(Child);

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Helper {
    /// Starts `program`, a copy of this test program, as one of the ignored tests below.
    fn start(program: &Path, test: &str, home: &Path) -> Self {
        let child = Command::new(program)
            .args(["--exact", test, "--ignored"])
            .env("PLAN_APPLY_TEST_HOME", home)
            .env("CCLEAN_HOME", home.join("cclean"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self(child)
    }

    fn wait_for(&mut self, marker: &Path) {
        let start = Instant::now();
        while !marker.exists() {
            assert!(self.0.try_wait().unwrap().is_none(), "the helper ended");
            assert!(start.elapsed() < Duration::from_secs(30), "no {marker:?}");
            sleep(Duration::from_millis(10));
        }
    }
}

fn helper_home() -> Option<PathBuf> {
    env::var_os("PLAN_APPLY_TEST_HOME").map(PathBuf::from)
}

fn report_and_wait(home: &Path) {
    fs::write(home.join("ready"), "").unwrap();
    sleep(Duration::from_secs(60));
}

#[test]
#[ignore = "a helper process that other tests start"]
fn helper_stops_in_the_middle_of_a_run() {
    let Some(home) = helper_home() else { return };
    let roots = roots_in(&home);
    let state = StateFolder::from_env(&roots);
    let protected = ProtectedPaths::from_roots(&roots, &[]);
    let now = SystemTime::now();
    let _ = apply(
        &state,
        Workplace {
            roots: &roots,
            protected: &protected,
            place: &Place::MovedState,
            program: Path::new("cclean"),
        },
        "p1",
        Consent::FreeOnly,
        now,
        |run| {
            if run.items.len() == 1 {
                report_and_wait(&home);
            }
        },
    );
}

#[test]
#[ignore = "a helper process that other tests start"]
fn helper_only_runs() {
    if let Some(home) = helper_home() {
        report_and_wait(&home);
    }
}

#[test]
fn a_killed_run_is_interrupted_and_a_running_one_blocks_others() {
    let home = Home::new();
    let first = home.local("Temp/a.tmp");
    let second = home.local("npm-cache/b.bin");
    home.plan(&["temp", "npm-cache"]);
    let next = home.plan(&["npm-cache"]);
    let program = env::current_exe().unwrap();
    let mut helper = Helper::start(
        &program,
        "helper_stops_in_the_middle_of_a_run",
        home.dir.path(),
    );
    helper.wait_for(&home.dir.path().join("ready"));

    assert_eq!(
        read_run(&home.state, "r1").unwrap().state,
        RunState::Running
    );
    let busy = home.apply_at(&next.plan, Consent::FreeOnly, SystemTime::now());
    match &busy {
        Err(err @ ApplyError::Busy { run: Some(run) }) => {
            assert_eq!(run, "r1");
            assert!(err.to_string().contains("r1"));
        }
        other => panic!("{other:?}"),
    }
    drop(helper);

    let run = read_run(&home.state, "r1").unwrap();
    assert_eq!(run.state, RunState::Interrupted);
    assert_eq!((run.ended_at_ms, run.freed_bytes), (None, 10));
    assert!(!first.exists() && second.exists());
    let again = home.apply_at("p1", Consent::FreeOnly, SystemTime::now());
    assert!(matches!(again, Err(ApplyError::AlreadyUsed { .. })));

    assert_eq!(home.apply(&next, Consent::FreeOnly).state, RunState::Done);
    let states: Vec<RunState> = history(&home.state)
        .unwrap()
        .runs
        .iter()
        .map(|run| run.state)
        .collect();
    assert_eq!(states, [RunState::Done, RunState::Interrupted]);
}

#[cfg(windows)]
mod in_use {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    fn hold(path: &Path) -> File {
        File::options().read(true).share_mode(0).open(path).unwrap()
    }

    #[test]
    fn an_open_file_in_a_free_target_is_skipped() {
        let home = Home::new();
        let open = home.local("Temp/open.tmp");
        let closed = home.local("Temp/closed.tmp");
        let plan = home.plan(&["temp"]);
        let held = hold(&open);

        let run = home.apply(&plan, Consent::FreeOnly);

        assert_eq!(run.state, RunState::Done);
        assert_eq!(run.freed_bytes, 10);
        assert_eq!(run.items[0].result, ItemResult::Done);
        assert_eq!(entry(&run, &open).result, ItemResult::Skipped);
        assert!(!error(entry(&run, &open)).is_empty());
        assert!(open.exists() && !closed.exists());
        drop(held);
    }

    #[test]
    fn an_open_file_in_an_ask_target_is_failed() {
        let home = Home::new();
        let open = home.profile(".cache/torch/open.pt");
        let closed = home.profile(".cache/huggingface/closed.bin");
        let both = home.plan(&["torch", "huggingface"]);
        let one = home.plan(&["torch"]);
        let _held = hold(&open);

        let run = home.apply(&both, home.yes(&both));
        assert_eq!(run.state, RunState::Partial);
        assert_eq!(entry(&run, &open).result, ItemResult::Failed);
        assert!(open.exists() && !closed.exists());

        let run = home.apply(&one, home.yes(&one));
        assert_eq!(run.state, RunState::Failed);
        assert_eq!(run.items[0].result, ItemResult::Failed);
    }

    #[test]
    fn build_output_in_use_stays_whole() {
        let home = Home::new();
        let object = home.build_output("app", DAY * 10);
        let library = home.build_output("lib", DAY * 10);
        let program = object.with_file_name("a-program.exe");
        fs::copy(env::current_exe().unwrap(), &program).unwrap();
        set_age(&program, DAY * 10);
        let _held = hold(&library);
        let mut helper = Helper::start(&program, "helper_only_runs", home.dir.path());
        helper.wait_for(&home.dir.path().join("ready"));
        let plan = home.plan(&["cargo-target"]);

        let run = home.apply(&plan, Consent::FreeOnly);
        drop(helper);

        assert_eq!(run.state, RunState::Done);
        assert_eq!(run.freed_bytes, 0);
        assert_eq!(run.items.len(), 2);
        for item in &run.items {
            assert_eq!(item.result, ItemResult::Skipped, "{item:?}");
        }
        assert!(object.exists() && library.exists() && program.exists());
    }
}

#[test]
fn run_empties_browser_caches_and_keeps_the_rest_of_the_profile() {
    let home = Home::new();
    let default = "Google/Chrome/User Data/Default";
    let second = "Google/Chrome/User Data/Profile 2";
    let zen = "zen/Profiles/2kv77bfj.Default (release)";
    let cached = [
        home.local(&format!("{default}/Cache/Cache_Data/a")),
        home.local(&format!("{second}/GPUCache/a")),
        home.local(&format!("{zen}/cache2/entries/a")),
    ];
    let kept: Vec<PathBuf> = [
        "Network/Cookies",
        "History",
        "Login Data",
        "Service Worker/CacheStorage/a",
        "IndexedDB/a",
        "AutofillAiModelCache/a",
    ]
    .iter()
    .map(|name| home.local(&format!("{default}/{name}")))
    .collect();

    let plan = home.plan(&["browser-cache"]);
    assert_eq!(plan.items.len(), 3);
    let run = home.apply(&plan, Consent::FreeOnly);

    assert_eq!(run.state, RunState::Done);
    for file in cached {
        assert!(!file.exists(), "{}", file.display());
    }
    for item in &plan.items {
        assert!(item.path.is_dir(), "{}", item.path.display());
        for file in &kept {
            assert!(!file.starts_with(&item.path), "{}", file.display());
        }
    }
    for file in kept {
        assert!(file.exists(), "{}", file.display());
    }
}

#[test]
fn a_plan_edited_to_name_another_profile_folder_deletes_nothing() {
    let home = Home::new();
    let default = "Google/Chrome/User Data/Default";
    let cached = home.local(&format!("{default}/Cache/a"));
    let cookies = home.local(&format!("{default}/Network/Cookies"));
    let plan = home.plan(&["browser-cache"]);
    home.edit_plan(&plan, |saved| {
        saved["items"][0]["path"] = json!(cookies.parent().unwrap());
    });

    let run = home.apply(&plan, Consent::FreeOnly);

    assert_eq!(run.items[0].result, ItemResult::Skipped);
    assert_eq!(run.freed_bytes, 0);
    assert!(cookies.exists() && cached.exists());
}
