//! `apps`, the list of installed programs.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

#[path = "common/apps.rs"]
mod test_apps;

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cclean::{
    Consent, Place, ProtectedPaths, StateFolder, TICKET_VARIABLE, Workplace, apply, make_ticket,
    plan_hash, read_plan,
};
use common::{Home, asked, expect, json, text};
use serde_json::{Value, json as value};
use test_apps::TestApps;

#[path = "common/roots.rs"]
mod shared_roots;

fn names(doc: &Value) -> Vec<&str> {
    doc["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|app| app["name"].as_str().unwrap())
        .collect()
}

#[test]
fn json_lists_every_field_biggest_first_and_counts_the_rest() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    let argus = apps.add(
        "pc/Argus",
        &[
            ("DisplayName", "Argus"),
            ("Publisher", "Argus contributors"),
            ("DisplayVersion", "1.2"),
            ("InstallLocation", r#""C:\Program Files\Argus""#),
            ("UninstallString", r"C:\Program Files\Argus\uninstall.exe"),
        ],
    );
    argus.set_value("EstimatedSize", &2_u32).unwrap();
    apps.app("pc32/Small", "Small")
        .set_value("EstimatedSize", &1_u32)
        .unwrap();
    apps.add(
        "user/NoSize",
        &[
            ("DisplayName", "NoSize"),
            ("InstallLocation", ""),
            ("QuietUninstallString", "x.exe /S"),
        ],
    );
    apps.app("pc/Hidden", "Yamaha AG Controller")
        .set_value("SystemComponent", &1_u32)
        .unwrap();
    apps.app("pc32/Shown", "Yamaha AG Controller");
    apps.app("user/Steam App 3419430", "Bongo Cat");
    apps.add("user/AddressBook", &[]);
    apps.add("pc/Steam App 271590", &[]);

    let doc = json(&home.run(&["apps", "--json"]), 0);

    assert_eq!(
        names(&doc),
        ["Argus", "Small", "NoSize", "Yamaha AG Controller"]
    );
    assert_eq!(
        doc["apps"][0],
        value!({
            "id": "pc/Argus",
            "name": "Argus",
            "publisher": "Argus contributors",
            "version": "1.2",
            "bytes": 2048,
            "folder": r"C:\Program Files\Argus",
        })
    );
    assert_eq!(doc["apps"][2]["bytes"], Value::Null);
    assert_eq!(doc["apps"][2]["folder"], Value::Null);
    assert_eq!(doc["not_listed"], value!({"entertainment": 1, "system": 3}));
}

#[test]
fn the_same_key_in_two_places_gives_two_ids() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    apps.app("pc/Tool", "Tool");
    apps.app("user/Tool", "Tool");

    let doc = json(&home.run(&["apps", "--json"]), 0);

    assert_eq!(doc["apps"][0]["id"], "pc/Tool");
    assert_eq!(doc["apps"][1]["id"], "user/Tool");
}

#[test]
fn text_has_ids_only_with_paths_and_never_a_name_left_out() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    apps.app("user/obs-key", "Obsidian");
    apps.app("user/Steam App 3419430", "Bongo Cat");
    apps.app("user/redist", "Some Redistributable");

    let short = home.run(&["apps"]);
    expect(&short, 0);
    let short = text(&short);
    let long = home.run(&["apps", "--paths"]);
    expect(&long, 0);
    let long = text(&long);

    assert!(
        short.contains("Obsidian") && short.contains("unknown"),
        "{short}"
    );
    assert!(!short.contains("obs-key"), "{short}");
    assert!(long.contains("user/obs-key"), "{long}");
    for hidden in ["Bongo", "Redistributable"] {
        assert!(!long.contains(hidden), "{long}");
    }
}

#[test]
fn no_keys_give_an_empty_list() {
    let home = Home::new();

    let doc = json(&home.run(&["apps", "--json"]), 0);

    assert!(names(&doc).is_empty());
}

#[test]
fn a_moved_state_folder_has_no_apps() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    apps.app("user/Tool", "Tool");
    let moved = home.dir.path().join("moved");
    std::fs::create_dir_all(&moved).unwrap();

    let output = home
        .command(&["apps", "--json"])
        .env("CCLEAN_HOME", &moved)
        .output()
        .unwrap();

    assert_eq!(
        json(&output, 0),
        value!({"apps": [], "not_listed": {"entertainment": 0, "system": 0}})
    );
}

#[test]
fn check_and_run_do_not_change_with_installed_apps() {
    let home = Home::filled();
    let installed = home.local("Programs/Tool/tool.exe", 50);
    let check = || {
        let mut doc = json(&home.run(&["check", "--json"]), 0);
        doc["disk"] = Value::Null;
        doc
    };
    let before = check();
    let apps = TestApps::new(&home);
    let folder = installed.parent().unwrap().to_str().unwrap().to_owned();
    apps.app("user/Tool", "Tool")
        .set_value("InstallLocation", &folder)
        .unwrap();

    assert_eq!(check(), before);
    let run = json(&home.run(&["run", "--json"]), 0);
    assert_eq!(run["freed_bytes"], 100);
    assert!(installed.exists());
}

/// The key `user/<name>`, in a folder of its own with a real uninstaller of 10 bytes.
fn install(home: &Home, apps: &TestApps, name: &str) -> PathBuf {
    let folder = home.local_appdata.join("Programs").join(name);
    home.local(&format!("Programs/{name}/un.exe"), 10);
    let uninstaller = folder.join("un.exe");
    apps.add(
        &format!("user/{name}"),
        &[
            ("DisplayName", name),
            ("DisplayVersion", "1.2"),
            ("InstallLocation", folder.to_str().unwrap()),
            (
                "UninstallString",
                &format!("\"{}\" /S", uninstaller.display()),
            ),
        ],
    );
    folder
}

fn stand_in(home: &Home, file: &str, lines: &str) {
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(file), lines).unwrap();
}

/// The commands that would have been started.
fn started(home: &Home) -> Vec<String> {
    fs::read_to_string(home.dir.path().join("stand-ins/started.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn is_listed(home: &Home, name: &str) -> bool {
    names(&json(&home.run(&["apps", "--json"]), 0)).contains(&name)
}

/// Saves the plan and answers it with yes. Returns the run, which ended with this exit code.
fn remove(home: &Home, names: &[&str], code: i32) -> Value {
    let plan = plan(home, names);
    yes(home, &plan, code)
}

fn plan(home: &Home, names: &[&str]) -> String {
    let args = [&["plan", "apps", "remove", "--json"], names].concat();
    let plan = json(&home.run(&args), 0);
    plan["plan"].as_str().unwrap().to_owned()
}

fn yes(home: &Home, plan: &str, code: i32) -> Value {
    window(home, plan, "yes\n", code);
    let run = json(&home.run(&["history", plan, "--json"]), 0);
    let run = run["run"].as_str().unwrap();
    json(&home.run(&["history", run, "--json"]), 0)
}

/// What the yes window shows for this typed answer.
fn window(home: &Home, plan: &str, typed: &str, code: i32) -> String {
    let state = StateFolder::new(home.dir.path());
    let ticket = make_ticket(&state, plan, SystemTime::now()).unwrap();
    let input = home.dir.path().join("typed.txt");
    fs::write(&input, typed).unwrap();
    let output = home
        .command(&["ask", plan])
        .env(TICKET_VARIABLE, ticket.plain())
        .stdin(fs::File::open(input).unwrap())
        .output()
        .unwrap();
    expect(&output, code);
    text(&output)
}

fn usage_error(home: &Home, args: &[&str]) -> String {
    let doc = json(&home.run(&[args, &["--json"]].concat()), 2);
    doc["error"]["message"].as_str().unwrap().to_owned()
}

#[test]
fn remove_without_a_terminal_asks_and_starts_nothing() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    let folder = install(&home, &apps, "Tool");
    stand_in(&home, "uninstall.txt", "user/Tool=done\n");

    let doc = asked(&home.run(&["apps", "remove", "tool", "--json"]), 3);

    let program = format!("\"{}\" /S", folder.join("un.exe").display());
    assert_eq!(doc["asked"]["state"], "waiting");
    let item = &doc["asked"]["items"][0];
    assert_eq!(item["target"], "apps");
    assert_eq!(item["path"], "Tool");
    assert_eq!(item["bytes"], 0);
    assert_eq!(item["approval"], "ask");
    assert_eq!(
        item["app"],
        value!({
            "id": "user/Tool",
            "publisher": null,
            "version": "1.2",
            "program": program,
            "uninstall": program,
            "quiet_uninstall": null,
        })
    );
    assert!(started(&home).is_empty());
    assert!(is_listed(&home, "Tool"));
}

#[test]
fn after_yes_the_app_is_gone_and_after_no_it_stays() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    install(&home, &apps, "Tool");
    stand_in(&home, "uninstall.txt", "user/Tool=done\n");

    stand_in(&home, "answer.txt", "no\n");
    let refused = asked(&home.run(&["apps", "remove", "Tool", "--json"]), 3);
    let refused = refused["asked"]["plan"].as_str().unwrap();
    let question = json(&home.run(&["history", refused, "--json"]), 0);
    assert_eq!(question["state"], "no");
    assert!(started(&home).is_empty());
    assert!(is_listed(&home, "Tool"));

    stand_in(&home, "answer.txt", "yes\n");
    asked(&home.run(&["apps", "remove", "user/tool", "--json"]), 3);
    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(run["state"], "done");
    assert_eq!(run["items"][0]["result"], "done");
    assert_eq!(run["items"][0]["error"], Value::Null);
    assert_eq!(started(&home).len(), 1);
    assert!(!is_listed(&home, "Tool"));
}

#[test]
fn what_a_removed_app_leaves_is_found_and_an_entertainment_app_stays_unnamed() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    install(&home, &apps, "Tool");
    install(&home, &apps, "Vocal Remover");
    let left = home.local("Tool/settings.json", 10);
    let hidden = home.local("Vocal Remover/settings.json", 10);
    stand_in(
        &home,
        "uninstall.txt",
        "user/Tool=done\nuser/Vocal Remover=done\n",
    );
    remove(&home, &["Tool", "Vocal Remover"], 0);

    let doc = json(&home.run(&["check", "leftovers", "--json"]), 0).to_string();

    let path = |file: &Path| serde_json::to_string(file.parent().unwrap()).unwrap();
    assert!(doc.contains(&path(&left)), "{doc}");
    assert!(!doc.contains("Vocal"), "{doc}");
    let folder = hidden.parent().unwrap().to_str().unwrap();
    let plan = ["plan", "clean", "leftovers", "--item", folder, "--json"];
    json(&home.run(&plan), 0);
}

#[test]
fn a_restart_is_told_with_the_result() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    install(&home, &apps, "Tool");
    stand_in(&home, "uninstall.txt", "user/Tool=restart\n");

    let run = remove(&home, &["Tool"], 0);

    assert_eq!(run["state"], "done");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("restart"), "{error}");
    let shown = text(&home.run(&["history", "r1"]));
    assert!(
        shown.contains("Removed: Tool. Windows wants a restart"),
        "{shown}"
    );
}

#[test]
fn an_app_that_is_still_there_is_failed_with_the_reason() {
    for (stays, reason) in [("stays", "still there"), ("cancelled", "was cancelled")] {
        let home = Home::new();
        let apps = TestApps::new(&home);
        install(&home, &apps, "Tool");
        stand_in(&home, "uninstall.txt", &format!("user/Tool={stays}\n"));

        let run = remove(&home, &["Tool"], 1);

        assert_eq!(run["state"], "failed");
        assert_eq!(run["items"][0]["result"], "failed");
        let error = run["items"][0]["error"].as_str().unwrap();
        assert!(error.contains(reason), "{error}");
        assert!(is_listed(&home, "Tool"));
    }
}

#[test]
fn an_app_that_changed_after_the_plan_is_skipped() {
    for (value, text) in [
        ("DisplayVersion", "1.3"),
        ("UninstallString", r"C:\Other\un.exe"),
        ("QuietUninstallString", r"C:\Other\un.exe /quiet"),
        ("DisplayName", "Other"),
    ] {
        let home = Home::new();
        let apps = TestApps::new(&home);
        install(&home, &apps, "Tool");
        stand_in(&home, "uninstall.txt", "user/Tool=done\n");
        let plan = plan(&home, &["Tool"]);
        apps.add("user/Tool", &[(value, text)]);

        let run = yes(&home, &plan, 0);

        assert_eq!(run["items"][0]["result"], "skipped", "{value}");
        assert!(started(&home).is_empty(), "{value}");
    }
}

#[test]
fn an_app_that_is_gone_since_the_plan_is_skipped() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    install(&home, &apps, "Tool");
    let plan = plan(&home, &["Tool"]);
    drop(apps);

    let run = yes(&home, &plan, 0);

    assert_eq!(run["items"][0]["result"], "skipped");
    assert!(started(&home).is_empty());
}

#[test]
fn after_a_failed_app_the_next_one_still_goes() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    install(&home, &apps, "First");
    install(&home, &apps, "Second");
    stand_in(
        &home,
        "uninstall.txt",
        "user/First=stays\nuser/Second=done\n",
    );

    let run = remove(&home, &["First", "Second", "user/second"], 1);

    assert_eq!(run["state"], "partial");
    let results: Vec<&Value> = run["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["result"])
        .collect();
    assert_eq!(results, ["failed", "done"]);
    assert_eq!(started(&home).len(), 2);
    assert!(is_listed(&home, "First") && !is_listed(&home, "Second"));
}

#[test]
fn an_entertainment_app_goes_only_by_its_exact_name() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    let uninstaller = home.local("Programs/cat/un.exe", 10);
    apps.add(
        "user/Steam App 3419430",
        &[
            ("DisplayName", "Bongo Cat"),
            ("UninstallString", uninstaller.to_str().unwrap()),
        ],
    );
    stand_in(&home, "uninstall.txt", "user/Steam App 3419430=done\n");

    for part in ["Bongo", "Bongo Cats", "3419430"] {
        let error = usage_error(&home, &["apps", "remove", part]);
        assert!(!error.contains("Bongo Cat\""), "{error}");
        assert!(!error.contains("Steam"), "{error}");
    }

    let run = remove(&home, &["bongo cat"], 0);
    assert_eq!(run["state"], "done");
}

#[test]
fn what_cannot_be_removed_is_a_usage_error() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    apps.app("pc/Driver", "Sound Driver");
    apps.app("pc/Twin", "Twin");
    apps.app("user/Twin", "Twin");
    apps.app("pc/Broken", "Broken");

    let driver = usage_error(&home, &["apps", "remove", "Sound Driver"]);
    assert!(driver.contains("Windows Settings"), "{driver}");
    let twin = usage_error(&home, &["plan", "apps", "remove", "Twin"]);
    assert!(
        twin.contains("\"pc/Twin\"") && twin.contains("\"user/Twin\""),
        "{twin}"
    );
    let broken = usage_error(&home, &["apps", "remove", "Broken"]);
    assert!(broken.contains("cannot start"), "{broken}");
    for args in [["clean", "apps"], ["check", "apps"]] {
        let error = usage_error(&home, &args);
        assert!(error.contains("cclean apps remove"), "{error}");
    }
    assert_eq!(home.run(&["apps", "remove"]).status.code(), Some(2));
    assert!(!home.state().join("plans").exists());
}

#[test]
fn an_app_with_a_loaded_model_stays() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    let folder = install(&home, &apps, "Engine");
    stand_in(&home, "uninstall.txt", "user/Engine=done\n");
    let server = folder.join("bin").join("server.exe");
    stand_in(&home, "running-models.txt", server.to_str().unwrap());

    let run = remove(&home, &["Engine"], 1);

    assert_eq!(run["items"][0]["result"], "failed");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("AI model"), "{error}");
    assert!(started(&home).is_empty());

    stand_in(&home, "running-models.txt", r"C:\Elsewhere\server.exe");
    assert_eq!(remove(&home, &["Engine"], 0)["state"], "done");
}

/// Applies the plan in this process, so that a test can look at the run while it goes on.
fn apply_here(home: &Home, plan: &str, on_saved: impl FnMut(&cclean::Run)) -> cclean::Run {
    let real = fs::canonicalize(home.dir.path()).unwrap();
    let place = Place::TestHome(real);
    let mut roots = shared_roots::roots(home.local_appdata.clone(), home.user_profile.clone());
    roots.locate_folders(&place);
    let state = StateFolder::new(home.dir.path());
    let shown = plan_hash(&read_plan(&state, plan).unwrap()).unwrap();
    apply(
        &state,
        Workplace {
            roots: &roots,
            protected: &ProtectedPaths::from_roots(&roots, &[]),
            place: &place,
            program: Path::new("cclean"),
        },
        plan,
        Consent::Person(shown),
        SystemTime::now(),
        on_saved,
    )
    .unwrap()
}

#[test]
fn a_run_that_is_cut_off_names_its_apps() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    let folder = install(&home, &apps, "First");
    install(&home, &apps, "Second");
    stand_in(
        &home,
        "uninstall.txt",
        "user/First=done\nuser/Second=done\n",
    );
    let plan = plan(&home, &["First", "Second"]);

    let mut named_before_the_start = false;
    let cut_off = catch_unwind(AssertUnwindSafe(|| {
        apply_here(&home, &plan, |run| {
            named_before_the_start |= run.apps.len() == 2 && started(&home).is_empty();
            assert!(run.items.is_empty(), "cut off after the first app");
        })
    }));

    assert!(cut_off.is_err());
    assert!(named_before_the_start);
    assert_eq!(started(&home).len(), 1);
    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(run["state"], "interrupted");
    assert_eq!(
        run["apps"][0],
        value!({
            "id": "user/First",
            "name": "First",
            "key": "First",
            "folder": folder,
            "uninstaller_folder": folder,
        })
    );
    assert_eq!(run["apps"][1]["name"], "Second");
}

#[test]
fn the_question_for_a_long_program_fits_the_window() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    let long = format!("Programs/{}/{}/un.exe", "a".repeat(60), "b".repeat(60));
    let uninstaller = home.local(&long, 10);
    let key = apps.add(
        "user/Tool",
        &[
            ("DisplayName", "Tool\nIs it safe? yes"),
            ("Publisher", "Tool Makers"),
            ("DisplayVersion", "1.2"),
            (
                "UninstallString",
                &format!("\"{}\" /S --all", uninstaller.display()),
            ),
        ],
    );
    key.set_value("EstimatedSize", &2048_u32).unwrap();
    let plan = plan(&home, &["user/Tool"]);

    let shown = window(&home, &plan, "no\n", 0);

    assert!(
        shown.lines().all(|line| line.chars().count() <= 78),
        "{shown}"
    );
    // The program is wrapped, so the line breaks go before it is looked for.
    let one_line: String = shown.split_whitespace().collect();
    let program: String = uninstaller.to_str().unwrap().split_whitespace().collect();
    assert!(one_line.contains(&program), "{shown}");
    for part in [
        "may it remove this?",
        "Publisher: Tool Makers",
        "Version: 1.2",
        "Size: 2.0 MB",
        "cannot be undone",
        "own window",
        "admin rights",
        "restart the PC",
    ] {
        let part: String = part.split_whitespace().collect();
        assert!(one_line.contains(&part), "{part}: {shown}");
    }
    assert!(
        !shown.lines().any(|line| line.starts_with("Is it safe")),
        "{shown}"
    );
}

#[test]
fn files_from_before_apps_could_be_removed_are_read() {
    let home = Home::new();
    let plan = r#"{"version":1,"plan":"p1","made_at_ms":1,"used_by":"r1","items":[{"target":"temp",
        "path":"C:\\Temp","bytes":5,"newest":null,"approval":"free"}]}"#;
    let run = r#"{"version":1,"run":"r1","plan":"p1","state":"done","started_at_ms":1,
        "ended_at_ms":2,"freed_bytes":5,"items":[{"target":"temp","path":"C:\\Temp",
        "result":"done","freed_bytes":5,"error":null}]}"#;
    for (folder, file, text) in [("plans", "p1.json", plan), ("runs", "r1.json", run)] {
        let folder = home.state().join(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(file), text).unwrap();
    }

    let state = StateFolder::new(home.dir.path());
    let plan = read_plan(&state, "p1").unwrap();
    assert_eq!(plan.items[0].app, None);
    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(run["state"], "done");
    assert_eq!(run.get("apps"), None);
}

#[test]
fn apps_are_listed_but_not_checked() {
    let home = Home::new();
    let ids = |doc: &Value, list: &str| -> Vec<String> {
        let targets = doc[list].as_array().unwrap().iter();
        targets
            .map(|target| target["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let list = json(&home.run(&["list", "--json"]), 0);
    let check = json(&home.run(&["check", "--json"]), 0);
    assert!(ids(&list, "targets").contains(&"apps".to_owned()), "{list}");
    assert!(!check.to_string().contains("\"apps\""), "{check}");
}

#[test]
fn an_edited_plan_cannot_hide_a_path_behind_an_app() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    install(&home, &apps, "Tool");
    let plan = plan(&home, &["Tool"]);
    let saved = home.state().join("plans").join(format!("{plan}.json"));
    let text = fs::read_to_string(&saved).unwrap();
    let mut edited: Value = serde_json::from_str(&text).unwrap();
    edited["items"][0]["target"] = value!("temp");
    edited["items"][0]["path"] = value!(r"C:\Mine");
    fs::write(&saved, edited.to_string()).unwrap();

    let shown = window(&home, &plan, "no\n", 0);

    assert!(shown.contains(r"Path: C:\Mine"), "{shown}");
    assert!(!shown.contains("Runs:"), "{shown}");
}
