//! `explore delete`: what a test home refuses, and what goes to its Recycle Bin after a yes.
#![cfg(windows)]

#[allow(dead_code)]
mod common;
#[path = "common/apps.rs"]
#[allow(dead_code)]
mod test_apps;

use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

use cclean::{StateFolder, TICKET_VARIABLE, make_ticket};
use common::{Home, asked, json, text};
use serde_json::Value;
use test_apps::TestApps;

fn junction(link: &Path, target: &Path) {
    let line = format!(
        "/C mklink /J \"{}\" \"{}\"",
        link.display(),
        target.display()
    );
    let output = Command::new("cmd").raw_arg(line).output().unwrap();
    assert!(output.status.success(), "mklink /J failed");
}

fn stand_in(home: &Home, name: &str, text: &str) {
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), text).unwrap();
}

/// The path as a plan has it: without the short names that Temp can have.
fn real(path: &Path) -> PathBuf {
    let real = fs::canonicalize(path).unwrap();
    PathBuf::from(real.to_str().unwrap().trim_start_matches(r"\\?\"))
}

fn message(output: &Output) -> String {
    let report = json(output, 2);
    assert_eq!(report["error"]["code"], "usage");
    report["error"]["message"].as_str().unwrap().to_owned()
}

/// Why a path is refused, which has to happen before there is a plan.
fn refused(home: &Home, path: &Path) -> String {
    let path = path.to_str().unwrap();
    message(&home.run(&["plan", "explore", "delete", path, "--json"]))
}

/// The refusal has this text for the path as it is, in capitals and with `..`, and there is one
/// through a junction.
#[track_caller]
fn refused_in_each_spelling(home: &Home, path: &Path, expected: &str) {
    let (parent, name) = (path.parent().unwrap(), path.file_name().unwrap());
    for spelling in [
        path.to_path_buf(),
        PathBuf::from(path.to_str().unwrap().to_uppercase()),
        parent.join("not-there").join("..").join(name),
    ] {
        let said = refused(home, &spelling);
        assert!(said.contains(expected), "{}: {said}", spelling.display());
    }
    let link = home.user_profile.join("a-link");
    junction(&link, parent);
    let said = refused(home, &link.join(name));
    fs::remove_dir(&link).unwrap();
    assert!(said.contains("which is a link"), "{said}");
}

fn plan_of(home: &Home, paths: &[&Path]) -> Value {
    let mut args = vec!["plan", "explore", "delete"];
    args.extend(paths.iter().map(|path| path.to_str().unwrap()));
    args.push("--json");
    json(&home.run(&args), 0)
}

fn id(plan: &Value) -> &str {
    plan["plan"].as_str().unwrap()
}

/// The run of a plan after a yes in the window.
fn yes(home: &Home, plan: &str) -> Value {
    let state = StateFolder::new(home.dir.path());
    let ticket = make_ticket(&state, plan, SystemTime::now()).unwrap();
    let input = home.dir.path().join("typed.txt");
    fs::write(&input, "yes\n").unwrap();
    home.command(&["ask", plan])
        .env(TICKET_VARIABLE, ticket.plain())
        .stdin(File::open(input).unwrap())
        .output()
        .unwrap();
    run_of(home, plan)
}

fn run_of(home: &Home, plan: &str) -> Value {
    let question = json(&home.run(&["history", plan, "--json"]), 0);
    let run = question["run"].as_str().unwrap();
    json(&home.run(&["history", run, "--json"]), 0)
}

fn edit_plan(home: &Home, plan: &str, change: impl FnOnce(&mut Value)) {
    let path = home.state().join(format!("plans/{plan}.json"));
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut saved);
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
}

/// How many things are in the Recycle Bin of the test home.
fn in_bin(home: &Home) -> usize {
    fs::read_dir(home.dir.path().join("RecycleBin")).map_or(0, Iterator::count)
}

#[test]
fn protected_paths_and_what_is_in_them_are_refused() {
    let home = Home::new();
    let profile = &home.user_profile;
    home.profile("vault/note.md", 1);
    home.profile(".ssh/key", 1);
    home.profile("Pictures/a.png", 1);
    home.profile("Documents/a.txt", 1);
    home.profile("Desktop/a.txt", 1);
    home.profile("projects/app/a.rs", 1);
    home.profile("worktrees/app/a.rs", 1);
    let windows = home.dir.path().join("Windows").join("System32");
    fs::create_dir_all(&windows).unwrap();

    for (path, expected) in [
        (profile.join("vault"), "It is "),
        (profile.join(r"vault\note.md"), "It lies in "),
        (profile.join(".ssh"), "It is "),
        (profile.join(r".ssh\key"), "It lies in "),
        (profile.join(r"Pictures\a.png"), "It lies in "),
        (profile.join(r"Documents\a.txt"), "It lies in "),
        (profile.join(r"Desktop\a.txt"), "It lies in "),
        (profile.join("projects"), "`cclean clean`"),
        (profile.join(r"projects\app"), "It lies in "),
        (profile.join("worktrees"), "It is "),
        (profile.join(r"worktrees\app"), "It lies in "),
        (windows, "It lies in "),
        (profile.clone(), "It is your user profile"),
    ] {
        refused_in_each_spelling(&home, &path, expected);
    }
    let said = refused(&home, home.dir.path());
    assert!(said.contains("It holds "), "{said}");
}

#[test]
fn the_state_the_bin_and_the_program_of_cclean_are_refused() {
    let home = Home::new();
    let kept = home.profile("kept/a.bin", 1);
    let plan = plan_of(&home, &[&kept]);
    let file = home.state().join(format!("plans/{}.json", id(&plan)));
    let bin = home.dir.path().join("RecycleBin");
    fs::create_dir_all(bin.join("old")).unwrap();

    refused_in_each_spelling(&home, &home.state(), "It is the plans and runs");
    refused_in_each_spelling(&home, &file, "It lies in the plans and runs");
    refused_in_each_spelling(&home, &bin, "It is the Recycle Bin");
    refused_in_each_spelling(&home, &bin.join("old"), "It lies in the Recycle Bin");
    let program = Path::new(env!("CARGO_BIN_EXE_cclean"));
    refused_in_each_spelling(&home, program, "It is cclean itself");
    let said = refused(&home, program.parent().unwrap());
    assert!(said.contains("It holds cclean itself"), "{said}");
}

#[test]
fn folders_of_winget_and_of_installed_apps_are_refused_without_a_name() {
    let home = Home::new();
    home.local("Microsoft/WinGet/Packages/tool/tool.txt", 1);
    home.local("Package Cache/setup/a.msi", 1);
    home.local("Vendor/Secret Game/data/a.bin", 1);
    let shared = home.dir.path().join(r"ProgramData\Package Cache\b");
    fs::create_dir_all(&shared).unwrap();
    let local = &home.local_appdata;
    let app = local.join(r"Vendor\Secret Game");
    let apps = TestApps::new(&home);
    apps.add(
        "user/game",
        &[
            ("DisplayName", "Secret Game"),
            ("InstallLocation", app.to_str().unwrap()),
            ("UninstallString", r"C:\Apps\uninstall.exe"),
        ],
    );

    for (path, expected) in [
        (local.join(r"Microsoft\WinGet"), "It holds "),
        (local.join(r"Microsoft\WinGet\Packages"), "It is "),
        (local.join(r"Microsoft\WinGet\Packages\tool"), "It lies in "),
        (local.join("Package Cache"), "It is "),
        (local.join(r"Package Cache\setup"), "It lies in "),
        (shared, "It lies in "),
        (app.clone(), "It is the folder of an installed app."),
        (app.join("data"), "It lies in the folder of an installed"),
        (local.join("Vendor"), "It holds the folder of an installed"),
    ] {
        refused_in_each_spelling(&home, &path, expected);
        let said = refused(&home, &path);
        assert!(said.contains("`cclean apps remove <app>`"), "{said}");
    }
    let said = refused(&home, &local.join("Vendor"));
    assert!(!said.contains("Secret Game"), "{said}");
}

#[test]
fn models_and_programs_of_the_ai_folder_are_refused() {
    let home = Home::new();
    home.profile("ai/models/big.gguf", 1);
    home.profile("ai/engine/bin/run.exe", 1);
    home.profile("ai/engine/lib.DLL", 1);
    home.profile("ai/notes/a.txt", 1);
    home.profile("tools/run.exe", 1);
    let ai = home.user_profile.join("ai");

    for (path, expected) in [
        (r"models\big.gguf", "It is an AI model."),
        ("models", "It holds an AI model."),
        (r"engine\bin\run.exe", "It is a program of your AI folder"),
        (r"engine\lib.DLL", "It is a program of your AI folder"),
        ("engine", "It holds a program of your AI folder"),
    ] {
        refused_in_each_spelling(&home, &ai.join(path), expected);
    }
    let said = refused(&home, &ai.join("models"));
    assert!(said.contains("`cclean clean ai-models"), "{said}");

    plan_of(&home, &[&ai.join("notes")]);
    plan_of(&home, &[&home.user_profile.join("tools")]);
}

#[test]
fn git_repositories_are_refused() {
    let home = Home::new();
    home.profile("code/app/.git/HEAD", 1);
    home.profile("code/app/a.txt", 1);
    let code = home.user_profile.join("code");

    for (path, expected) in [
        (r"app\.git", "It is a part of a git repository."),
        (r"app\.git\HEAD", "It is a part of a git repository."),
        ("app", "It is a git repository."),
    ] {
        refused_in_each_spelling(&home, &code.join(path), expected);
    }
    refused_in_each_spelling(&home, &code, "It holds a git repository: ");
}

#[test]
fn all_of_a_git_work_tree_is_refused() {
    let home = Home::new();
    home.profile("code/app/.git/HEAD", 1);
    home.profile("code/app/notes.txt", 1);
    home.profile("code/app/src/deep/down/a.rs", 1);
    home.profile("code/tree/.git", 1);
    home.profile("code/tree/a.txt", 1);
    home.profile("code/app-notes/a.txt", 1);
    let code = home.user_profile.join("code");

    for (repository, inside) in [
        ("app", "notes.txt"),
        ("app", "src"),
        ("app", r"src\deep\down\a.rs"),
        ("tree", "a.txt"),
    ] {
        let repository = code.join(repository);
        let expected = format!(
            "It lies in a git repository: {}.",
            real(&repository).display()
        );
        refused_in_each_spelling(&home, &repository.join(inside), &expected);
    }
    refused_in_each_spelling(&home, &code.join("tree"), "It is a git repository.");
    plan_of(&home, &[&code.join("app-notes")]);

    let app = code.join("app");
    let report = json(&home.run(&["explore", app.to_str().unwrap(), "--json"]), 0);
    let entries = report["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    for entry in entries {
        let why = entry["why_not"].as_str().unwrap();
        assert!(why.contains("git repository"), "{why}");
    }
}

#[test]
fn a_plan_made_before_git_init_moves_nothing() {
    let home = Home::new();
    let file = home.profile("code/a.txt", 4);

    let plan = plan_of(&home, &[&file]);
    home.profile("code/.git/HEAD", 1);
    let run = yes(&home, id(&plan));

    assert_eq!(run["state"], "failed");
    assert_eq!(run["items"][0]["result"], "failed");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("It lies in a git repository: "), "{error}");
    assert!(file.exists());
    assert_eq!(in_bin(&home), 0);
}

#[test]
fn some_folders_are_refused_only_as_a_whole() {
    let home = Home::new();
    let profile = &home.user_profile;
    let program_data = home.dir.path().join("ProgramData");
    for folder in [
        profile.join("Downloads"),
        profile.join("Music"),
        profile.join("Videos"),
        profile.join("AppData"),
        profile.join(r"AppData\Local"),
        profile.join(r"AppData\LocalLow"),
        profile.join(r"AppData\Roaming"),
        profile.join(".claude"),
        profile.join(".cargo"),
        home.local_appdata.clone(),
        home.dir.path().join("AppData"),
        program_data,
    ] {
        let inside = folder.join("some thing");
        fs::create_dir_all(&inside).unwrap();
        fs::write(inside.join("a.bin"), "abc").unwrap();

        refused_in_each_spelling(&home, &folder, "It is ");
        let plan = plan_of(&home, &[&inside]);
        assert_eq!(plan["items"][0]["bytes"], 3, "{}", inside.display());
    }
}

#[test]
fn places_of_windows_and_of_other_users_are_refused() {
    let home = Home::new();
    let other = home.dir.path().join(r"Other\stuff");
    fs::create_dir_all(&other).unwrap();
    home.profile("$Recycle.Bin/a", 1);
    home.profile("System Volume Information/a", 1);

    refused_in_each_spelling(&home, &other, "the profile of another user");
    let profile = &home.user_profile;
    for name in ["$Recycle.Bin", "System Volume Information"] {
        refused_in_each_spelling(&home, &profile.join(name), "It belongs to Windows.");
        let inside = profile.join(name).join("a");
        refused_in_each_spelling(&home, &inside, "It belongs to Windows.");
    }
    let drive = home.dir.path().ancestors().last().unwrap();
    assert!(!refused(&home, drive).is_empty());
}

#[test]
fn links_wildcards_and_missing_paths_are_refused() {
    let home = Home::new();
    home.profile("old/a.bin", 1);
    let profile = &home.user_profile;
    junction(&profile.join("link"), &profile.join("old"));

    for (path, expected) in [
        ("link", "It is a link"),
        (r"link\a.bin", "which is a link"),
        (r"old\*", "Wildcards are not allowed"),
        (r"old\?.bin", "Wildcards are not allowed"),
        ("gone", "It does not exist."),
        (r"gone\a.bin", "It does not exist."),
        ("old.", "ends with a dot or a space"),
        (r"old\a.bin:stream", "has a colon"),
    ] {
        let said = refused(&home, &profile.join(path));
        assert!(said.contains(expected), "{path}: {said}");
    }
}

#[test]
fn one_refusal_stops_the_whole_call_and_nothing_is_asked() {
    let home = Home::new();
    let old = home.profile("old/a.bin", 1);
    let note = home.profile("vault/note.md", 1);
    stand_in(&home, "answer.txt", "yes\n");
    let (old, note) = (old.to_str().unwrap(), note.to_str().unwrap());

    let said = message(&home.run(&["explore", "delete", old, note, "--json"]));

    assert!(
        said.contains("note.md") && !said.contains("a.bin"),
        "{said}"
    );
    assert!(Path::new(old).exists());
    assert!(!home.state().join("plans").exists());
}

#[test]
fn what_the_bin_does_not_take_is_refused() {
    let home = Home::new();
    let old = home.profile("old/a.bin", 20);

    stand_in(&home, "recycle-limits.txt", "20");
    let said = refused(&home, old.parent().unwrap());
    assert!(said.contains("20 bytes"), "{said}");
    stand_in(&home, "recycle-limits.txt", "off");
    refused(&home, &old);
    stand_in(&home, "recycle-limits.txt", "21");
    plan_of(&home, &[&old]);
}

#[test]
fn with_only_the_state_moved_nothing_goes_to_the_bin() {
    let home = Home::new();
    let old = home.profile("old/a.bin", 1);
    let elsewhere = tempfile::tempdir().unwrap();

    let output = home
        .command(&["explore", "delete", old.to_str().unwrap(), "--json"])
        .env("CCLEAN_HOME", elsewhere.path())
        .output()
        .unwrap();

    assert!(message(&output).contains("CCLEAN_HOME is set"));
    assert!(old.exists());
}

#[test]
fn of_nested_paths_only_the_outer_one_stays() {
    let home = Home::new();
    let file = home.profile("old/deep/a.bin", 5);
    let other = home.profile("other.bin", 7);
    let old = home.user_profile.join("old");
    let capitals = PathBuf::from(old.to_str().unwrap().to_uppercase());

    let plan = plan_of(&home, &[&file, &old, &other, &capitals, &file]);

    let items = plan["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["path"], real(&old).to_str().unwrap());
    assert_eq!(items[0]["bytes"], 5);
    assert_eq!(items[0]["target"], "explore");
    assert_eq!(items[0]["approval"], "ask");
    assert_eq!(items[0]["reason"], "It goes to the Recycle Bin.");
    assert_eq!(items[1]["path"], real(&other).to_str().unwrap());
}

#[test]
fn a_yes_moves_a_folder_to_the_bin_and_undo_names_the_bin() {
    let home = Home::new();
    home.profile("old/deep/a.bin", 2048);
    let old = home.user_profile.join("old");
    let path = old.to_str().unwrap();

    let doc = asked(&home.run(&["explore", "delete", path, "--json"]), 3);
    assert!(old.exists() && in_bin(&home) == 0);

    stand_in(&home, "answer.txt", "yes\n");
    let doc_yes = asked(&home.run(&["explore", "delete", path, "--json"]), 3);
    assert_ne!(doc["asked"]["plan"], doc_yes["asked"]["plan"]);
    let run = run_of(&home, id(&doc_yes["asked"]));

    assert_eq!(run["state"], "done");
    assert_eq!(run["freed_bytes"], 0);
    assert_eq!(run["items"][0]["freed_bytes"], 0);
    assert_eq!(run["items"][0]["recycled_bytes"], 2048);
    assert!(!old.exists());
    assert_eq!(in_bin(&home), 1);

    let run = run["run"].as_str().unwrap();
    let said = text(&home.run(&["history", run]));
    assert!(said.contains("In the Recycle Bin: "), "{said}");
    assert!(said.contains("2.0 KB. You can restore it there."), "{said}");
    assert!(said.contains("`cclean clean recycle-bin`"), "{said}");
    assert!(!said.contains("Freed"), "{said}");

    let undo = home.run(&["undo", run]);
    let said = String::from_utf8(undo.stderr).unwrap() + &String::from_utf8_lossy(&undo.stdout);
    assert!(said.contains("Windows restores them there"), "{said}");
    assert_eq!(in_bin(&home), 1);
}

#[test]
fn the_question_tells_what_goes_and_when_the_space_is_free() {
    let home = Home::new();
    let old = home.profile("old.bin", 2048);

    let said = text(&home.run(&["plan", "explore", "delete", old.to_str().unwrap()]));

    let path = real(&old);
    assert!(
        said.contains(&format!("Move to the Recycle Bin: {}\n", path.display())),
        "{said}"
    );
    assert!(said.contains("Size: 2.0 KB\n"), "{said}");
    assert!(said.contains("You can restore it"), "{said}");
    assert!(said.contains("`cclean clean recycle-bin`"), "{said}");
}

#[test]
fn an_edited_plan_never_moves_a_protected_path() {
    let home = Home::new();
    let old = home.profile("old.bin", 4);
    let note = home.profile("vault/note.md", 4);

    let plan = plan_of(&home, &[&old]);
    edit_plan(&home, id(&plan), |saved| {
        saved["items"][0]["path"] = note.to_str().unwrap().into();
    });
    let run = yes(&home, id(&plan));
    assert_eq!(run["state"], "failed");
    assert_eq!(run["items"][0]["result"], "failed");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("which cclean never touches"), "{error}");

    let plan = plan_of(&home, &[&old]);
    edit_plan(&home, id(&plan), |saved| {
        saved["items"][0]["path"] = note.to_str().unwrap().into();
        saved["items"][0]["approval"] = "free".into();
    });
    let output = home.run(&["apply", id(&plan), "--json"]);
    assert_ne!(output.status.code(), Some(0));

    assert!(old.exists() && note.exists());
    assert_eq!(in_bin(&home), 0);
}

#[test]
fn what_changed_or_is_in_use_stays() {
    let home = Home::new();
    let file = home.profile("old/a.bin", 4);
    let old = home.user_profile.join("old");

    let plan = plan_of(&home, &[&old]);
    fs::write(&file, "new text").unwrap();
    let run = yes(&home, id(&plan));
    assert_eq!(run["items"][0]["result"], "skipped");

    let plan = plan_of(&home, &[&file]);
    fs::write(&file, "text").unwrap();
    let run = yes(&home, id(&plan));
    assert_eq!(run["items"][0]["result"], "skipped");

    for path in [&old, &file] {
        let plan = plan_of(&home, &[path]);
        let held = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        let run = yes(&home, id(&plan));
        drop(held);
        assert_eq!(run["items"][0]["result"], "failed", "{}", path.display());
    }

    let plan = plan_of(&home, &[&old]);
    let program = real(&old).join("tool.exe");
    stand_in(&home, "running.txt", program.to_str().unwrap());
    let run = yes(&home, id(&plan));
    assert_eq!(run["items"][0]["result"], "skipped");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("A program runs from it"), "{error}");

    assert!(file.exists());
    assert_eq!(in_bin(&home), 0);
}

#[test]
fn one_item_that_fails_makes_the_run_partial() {
    let home = Home::new();
    let gone = home.profile("gone.bin", 4);
    let old = home.profile("old.bin", 6);

    let plan = plan_of(&home, &[&gone, &old]);
    fs::remove_file(&gone).unwrap();
    let run = yes(&home, id(&plan));

    assert_eq!(run["state"], "partial");
    assert_eq!(run["items"][0]["result"], "failed");
    assert!(run["items"][0]["recycled_bytes"].is_null());
    assert_eq!(run["items"][1]["result"], "done");
    assert_eq!(run["items"][1]["recycled_bytes"], 6);
    assert_eq!(in_bin(&home), 1);
}

#[test]
fn what_vanishes_on_the_way_to_the_bin_is_failed() {
    let home = Home::new();
    let old = home.profile("old.bin", 6);
    stand_in(&home, "recycle-lost.txt", "");

    let plan = plan_of(&home, &[&old]);
    let run = yes(&home, id(&plan));

    // Not "failed": that says that nothing changed.
    assert_eq!(run["state"], "partial");
    assert_eq!(run["items"][0]["result"], "failed");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("it is not in the Recycle Bin"), "{error}");
    assert!(run["items"][0]["recycled_bytes"].is_null());
}

#[test]
fn check_and_clean_name_the_command_that_deletes() {
    let home = Home::new();

    for args in [
        &["check", "explore", "--json"][..],
        &["clean", "explore", "--json"][..],
        &["plan", "clean", "explore", "--json"][..],
    ] {
        let said = message(&home.run(args));
        assert!(said.contains("`cclean explore delete <path>`"), "{said}");
    }
}

#[test]
fn the_json_lists_say_what_is_never_deleted() {
    let home = Home::new();
    home.profile("vault/note.md", 30);
    home.profile("old/a.bin", 20);

    let report = json(&home.run(&["explore", "--json"]), 0);
    let entries = &report["entries"];
    assert_eq!(entries[0]["kind"], "folder");
    let why = entries[0]["why_not"].as_str().unwrap();
    assert!(why.contains("which cclean never touches"), "{why}");
    assert_eq!(entries[1]["bytes"], 20);
    assert_eq!(entries[1].get("why_not"), Some(&Value::Null));

    let args = ["explore", "--files", "--min-size", "1", "--json"];
    let report = json(&home.run(&args), 0);
    let why = report["files"][0]["why_not"].as_str().unwrap();
    assert!(why.contains("It lies in "), "{why}");
    assert_eq!(report["files"][1].get("why_not"), Some(&Value::Null));
}

#[test]
fn a_folder_with_the_name_delete_can_still_be_listed() {
    let home = Home::new();
    home.profile("delete/a.bin", 3);

    let output = home
        .command(&["explore", r".\delete", "--json"])
        .current_dir(&home.user_profile)
        .output()
        .unwrap();

    assert_eq!(json(&output, 0)["bytes"], 3);
}
