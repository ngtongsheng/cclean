use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use cclean::{
    Consent, Place, ProtectedPaths, Roots, RunState, StateFolder, Workplace, apply, find_items,
    plan_hash, save_plan,
};

fn write_file(base: &Path, relative: &str, bytes: usize) {
    let path = base.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
}

#[test]
fn only_cargo_output_counts_as_a_target_dir() {
    let dir = tempfile::tempdir().unwrap();
    let roots = Roots {
        local_appdata: dir.path().join("LocalAppData"),
        user_profile: dir.path().join("UserProfile"),
        processes: cclean::running_model_paths,
    };
    let projects = roots.user_profile.join("projects");
    write_file(&projects, "crate/Cargo.toml", 0);
    write_file(&projects, "crate/target/out", 10);
    write_file(&projects, "tagged/target/CACHEDIR.TAG", 20);
    write_file(&projects, "rustc/target/.rustc_info.json", 30);
    write_file(&projects, "py/cdp/target/commands.py", 40);
    write_file(&projects, "py/cdp/target/node_modules/m.js", 50);

    let state = StateFolder::new(&dir.path().join("cclean"));
    let made = SystemTime::now();
    let ids = ["cargo-target", "node-modules"];
    let items = find_items(&roots, &ids, made, |_| {}).items;
    let plan = save_plan(&state, items, None, made).unwrap();
    // So that the plan is later than the files on any clock.
    sleep(Duration::from_millis(30));
    let protected = ProtectedPaths::from_roots(&roots, &[]);
    let run = apply(
        &state,
        Workplace {
            roots: &roots,
            protected: &protected,
            place: &Place::MovedState,
            program: Path::new("cclean"),
        },
        &plan.plan,
        Consent::Person(plan_hash(&plan).unwrap()),
        SystemTime::now(),
        |_| {},
    )
    .unwrap();

    assert_eq!(run.state, RunState::Done, "{run:?}");
    assert_eq!(run.freed_bytes, 110);
    assert!(projects.join("py/cdp/target/commands.py").exists());
    assert!(!projects.join("py/cdp/target/node_modules").exists());
    assert!(!projects.join("crate/target").exists());
    assert!(!projects.join("tagged/target").exists());
    assert!(!projects.join("rustc/target").exists());
}
