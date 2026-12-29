//! `leftovers`: the folders that apps removed by cclean left behind.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

#[path = "common/apps.rs"]
mod test_apps;

#[path = "common/roots.rs"]
mod shared_roots;

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::SystemTime;

use cclean::{
    Consent, ItemResult, LEFTOVERS, Place, ProtectedPaths, Roots, StateFolder, Workplace, apply,
    find_items, plan_hash, read_plan, test_key,
};
use common::{Home, asked, json, text};
use serde_json::{Value, json as value};
use test_apps::TestApps;
use winreg::enums::{HKEY_CURRENT_USER, RegType};
use winreg::{RegKey, RegValue};

const GUID: &str = "{374DE290-123F-4565-9164-39C4925E467B}";

/// An app as a run remembers it.
fn app(name: &str, key: &str) -> Value {
    value!({"id": format!("user/{key}"), "name": name, "key": key,
        "folder": null, "uninstaller_folder": null})
}

/// Writes the run that removed these apps.
fn removed(home: &Home, apps: &[Value]) {
    saved_run(home, apps, &[]);
}

/// Writes a run that was to remove these apps and has these items.
fn saved_run(home: &Home, apps: &[Value], items: &[Value]) {
    let run = value!({"version": 1, "run": "r1", "plan": "p1", "state": "done",
        "started_at_ms": 1, "ended_at_ms": 2, "freed_bytes": 0, "items": items, "apps": apps});
    let folder = home.state().join("runs");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("r1.json"), run.to_string()).unwrap();
}

fn roaming(home: &Home, relative: &str) -> PathBuf {
    file(&home.dir.path().join("AppData").join(relative))
}

fn program_data(home: &Home, relative: &str) -> PathBuf {
    file(&home.dir.path().join("ProgramData").join(relative))
}

fn file(path: &Path) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, [0; 10]).unwrap();
    path.to_path_buf()
}

fn check(home: &Home) -> Value {
    json(&home.run(&["check", "leftovers", "--json"]), 0)
}

/// The leftovers that `check` lists, relative to the test home and sorted.
fn found(home: &Home) -> Vec<String> {
    let real = fs::canonicalize(home.dir.path()).unwrap();
    let doc = check(home);
    let mut paths: Vec<String> = doc["targets"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let path = Path::new(item["path"].as_str().unwrap());
            let path = fs::canonicalize(path).unwrap();
            let path = path.strip_prefix(&real).unwrap();
            path.to_str().unwrap().to_owned()
        })
        .collect();
    paths.sort();
    paths
}

/// Saves a plan for this leftover.
fn plan(home: &Home, folder: &Path) -> String {
    let folder = folder.to_str().unwrap();
    let args = ["plan", "clean", "leftovers", "--item", folder, "--json"];
    let plan = json(&home.run(&args), 0);
    plan["plan"].as_str().unwrap().to_owned()
}

fn stand_in(home: &Home, name: &str, lines: &str) {
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), lines).unwrap();
}

/// Applies the plan, which a person answers with yes. Returns the first item of its run.
fn apply_with_yes(home: &Home, plan: &str) -> Value {
    run_with_yes(home, plan)["items"][0].clone()
}

/// Applies the plan, which a person answers with yes. Returns its run.
fn run_with_yes(home: &Home, plan: &str) -> Value {
    stand_in(home, "answer.txt", "yes\n");
    asked(&home.run(&["apply", plan, "--json"]), 3);
    let question = json(&home.run(&["history", plan, "--json"]), 0);
    let run = question["run"].as_str().unwrap();
    json(&home.run(&["history", run, "--json"]), 0)
}

fn usage_error(home: &Home, args: &[&str]) -> String {
    let doc = json(&home.run(&[args, &["--json"]].concat()), 2);
    doc["error"]["message"].as_str().unwrap().to_owned()
}

#[test]
fn a_leftover_goes_for_good_after_yes() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    removed(&home, &[app("Claude", "Claude")]);
    let folder = roaming(&home, "Claude/logs/main.log");
    let folder = folder.parent().unwrap().parent().unwrap();
    home.profile(".claude/settings.json", 10);

    let doc = check(&home);
    let item = &doc["targets"][0]["items"][0];
    assert_eq!(item["path"], folder.to_str().unwrap());
    assert_eq!(item["approval"], "ask");
    let reason = item["reason"].as_str().unwrap();
    assert!(reason.contains("Claude"), "{reason}");
    assert_eq!(doc["targets"][0]["effect"], "cannot_undo");
    assert_eq!(doc["total_bytes"], 10);
    assert_eq!(doc["free_bytes"], 0);
    assert_eq!(found(&home), [r"AppData\Claude"]);

    // Another spelling names the same folder.
    let spelled = folder.to_str().unwrap().to_uppercase();
    let args = ["clean", "leftovers", "--item", &spelled, "--json"];
    let doc = asked(&home.run(&args), 3);
    assert_eq!(doc["asked"]["items"].as_array().unwrap().len(), 1);
    assert!(folder.exists());

    let item = apply_with_yes(&home, &plan(&home, folder));
    assert_eq!(item["result"], "done", "{item}");
    assert_eq!(item["freed_bytes"], 10);
    assert!(!folder.exists());
    assert!(home.user_profile.join(".claude/settings.json").exists());
}

#[test]
fn a_folder_that_another_version_still_uses_is_none() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    removed(&home, &[app("Python 3.11.9 (64-bit)", GUID)]);
    home.local("Python/pythoncore-3.14-64/python.exe", 10);
    home.local("Programs/Python/Python313/python.exe", 10);
    roaming(&home, "Python/Python313/site-packages/a.py");
    assert_eq!(found(&home).len(), 3, "no Python is left");

    apps.app("user/a", "Python 3.13.1 (64-bit)");
    apps.app("pc/b", "Python 3.14.0 (64-bit)");

    assert!(found(&home).is_empty());
}

#[test]
fn every_name_of_an_app_counts_in_every_place() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let mut tool = app("Tool version 5.6.1", "ToolKey_is1");
    tool["folder"] = value!(r"C:\Program Files\ToolFolder");
    removed(&home, &[tool, app("Ab", "Ab"), app("Guid App", GUID)]);
    home.local("Programs/Tool/tool.exe", 10);
    home.local("Tool version 5.6.1/a", 10);
    home.local("toolkey_is1/a", 10);
    home.profile(".tool/a", 10);
    program_data(&home, "ToolFolder/a");
    // Not a whole name, too short, a GUID, not directly in a place, without the dot.
    home.local("Tools/a", 10);
    home.local("Ab/a", 10);
    home.local(&format!("{GUID}/a"), 10);
    home.local("Vendor/Tool/a", 10);
    home.profile("Tool/a", 10);

    assert_eq!(
        found(&home),
        [
            r"LocalAppData\Programs\Tool",
            r"LocalAppData\Tool version 5.6.1",
            r"LocalAppData\toolkey_is1",
            r"ProgramData\ToolFolder",
            r"UserProfile\.tool",
        ]
    );
}

#[test]
fn folders_that_many_programs_share_are_never_one() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let shared = [
        "Package Cache",
        "Packages",
        "Microsoft",
        "NVIDIA",
        "Google",
        "Common",
        "Temp",
        "Programs",
    ];
    let tools = ["Claude", "Cargo", "Config"];
    let mut gone: Vec<Value> = shared.iter().chain(&tools).map(|n| app(n, n)).collect();
    gone.push(app("WinGet 1.0", "Microsoft.Winget.Source"));
    removed(&home, &gone);
    for name in shared {
        home.local(&format!("{name}/a"), 10);
        roaming(&home, &format!("{name}/a"));
        program_data(&home, &format!("{name}/a"));
    }
    home.local("Microsoft/WinGet/Packages/a", 10);
    for name in tools {
        home.profile(&format!(".{}/a", name.to_lowercase()), 10);
    }

    assert!(found(&home).is_empty(), "{:?}", found(&home));
}

#[test]
fn the_folder_with_the_state_of_cclean_is_none() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let place = Place::TestHome(fs::canonicalize(home.dir.path()).unwrap());
    let mut roots = shared_roots::roots(home.local_appdata.clone(), home.user_profile.clone());
    roots.locate_folders(&place);
    removed(&home, &[app("cclean", "cclean")]);
    home.local("cclean/state/runs/r1.json", 10);
    let count = |roots: &Roots| {
        find_items(roots, &[LEFTOVERS], SystemTime::now(), |_| {})
            .items
            .len()
    };
    assert_eq!(count(&roots), 1);

    let own = home.local_appdata.join("cclean");
    let run = home.state().join("runs").join("r1.json");
    fs::copy(run, own.join("state/runs/r1.json")).unwrap();
    roots.state = Some(StateFolder::new(&own));

    assert_eq!(count(&roots), 0);
}

#[test]
fn only_apps_that_cclean_removed_and_that_are_gone_leave_something() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    home.local("Tool/a", 10);
    assert!(found(&home).is_empty(), "removed without cclean");

    removed(&home, &[app("Tool", "Tool")]);
    assert_eq!(found(&home).len(), 1);

    apps.app("user/Tool", "Tool");
    assert!(found(&home).is_empty(), "installed again");
}

#[test]
fn an_installed_app_claims_its_folder_in_every_way() {
    let home = Home::new();
    removed(&home, &[app("Tool", "Tool")]);
    let folder = home.local("Tool/a", 10);
    let folder = folder.parent().unwrap().to_str().unwrap();
    let inside = format!(r"{folder}\app");
    let uninstaller = format!("\"{folder}\\un.exe\" /S");
    let msi = format!("rundll32 {folder}\\un.dll,Remove");
    let cases: [(&str, &[(&str, &str)]); 5] = [
        ("the name", &[("DisplayName", "Tool 2.0 (x64)")]),
        (
            "the folder",
            &[("DisplayName", "Other"), ("InstallLocation", &inside)],
        ),
        (
            "the uninstaller",
            &[("DisplayName", "Other"), ("UninstallString", &uninstaller)],
        ),
        (
            "a command that is not started",
            &[("DisplayName", "Other"), ("UninstallString", &msi)],
        ),
        ("no name", &[("InstallLocation", folder)]),
    ];
    for (how, texts) in cases {
        let apps = TestApps::new(&home);
        assert_eq!(found(&home).len(), 1, "{how}");
        let entry = apps.add("pc/Other", texts);
        // Hidden in the list of apps.
        entry.set_value("SystemComponent", &1_u32).unwrap();
        assert!(found(&home).is_empty(), "{how}");
    }
    let apps = TestApps::new(&home);
    apps.app("user/Steam App 5", "Tool");
    assert!(found(&home).is_empty(), "entertainment");
}

#[test]
fn a_folder_that_an_app_claims_after_the_plan_is_skipped() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    removed(&home, &[app("Tool", "Tool")]);
    let file = home.local("Tool/a", 10);
    let plan = plan(&home, file.parent().unwrap());
    apps.app("pc/New", "Tool 2");

    let item = apply_with_yes(&home, &plan);

    assert_eq!(item["result"], "skipped", "{item}");
    assert!(file.exists());
}

#[test]
fn a_file_that_changed_after_the_plan_stays() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    removed(&home, &[app("Tool", "Tool")]);
    let old = home.local("Tool/old", 10);
    let changed = home.local("Tool/changed", 10);
    let plan = plan(&home, old.parent().unwrap());
    let later = SystemTime::now() + std::time::Duration::from_secs(60);
    let handle = fs::File::options().write(true).open(&changed).unwrap();
    handle.set_modified(later).unwrap();
    drop(handle);

    apply_with_yes(&home, &plan);

    assert!(changed.exists());
    assert!(!old.exists());
}

#[test]
fn a_running_program_keeps_its_folder() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    removed(&home, &[app("Tool", "Tool")]);
    let program = home.local("Tool/bin/tool.exe", 10);
    let folder = home.local_appdata.join("Tool");
    let plan = plan(&home, &folder);
    stand_in(&home, "running.txt", program.to_str().unwrap());

    let item = apply_with_yes(&home, &plan);

    assert_eq!(item["result"], "skipped", "{item}");
    let error = item["error"].as_str().unwrap();
    assert!(error.contains("tool.exe is running"), "{error}");
    assert!(program.exists());
}

static LOADED_MODEL: OnceLock<PathBuf> = OnceLock::new();

#[test]
fn a_folder_with_a_model_in_use_is_refused() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    removed(&home, &[app("Tool", "Tool")]);
    let model = home.local("Tool/models/a.gguf", 10);
    let other = home.local("Tool/settings.json", 10);
    let plan = plan(&home, &home.local_appdata.join("Tool"));
    LOADED_MODEL.set(model.clone()).unwrap();

    let place = Place::TestHome(fs::canonicalize(home.dir.path()).unwrap());
    let mut roots = shared_roots::roots(home.local_appdata.clone(), home.user_profile.clone());
    roots.locate_folders(&place);
    roots.processes = || Ok(LOADED_MODEL.get().cloned().into_iter().collect());
    let state = StateFolder::new(home.dir.path());
    let shown = plan_hash(&read_plan(&state, &plan).unwrap()).unwrap();
    let run = apply(
        &state,
        Workplace {
            roots: &roots,
            protected: &ProtectedPaths::from_roots(&roots, &[]),
            place: &place,
            program: Path::new("cclean"),
        },
        &plan,
        Consent::Person(shown),
        SystemTime::now(),
        |_| {},
    )
    .unwrap();

    assert_eq!(run.items[0].result, ItemResult::Failed);
    assert!(model.exists() && other.exists());
}

#[test]
fn a_leftover_is_only_taken_by_its_path() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    removed(&home, &[app("Tool", "Tool")]);
    let file = home.local("Tool/a", 10);
    let other = home.local("Other/a", 10);

    let run = home.run(&["run", "--json"]);
    assert!(!text(&run).contains("leftovers"));
    let clean = home.run(&["clean", "--json"]);
    assert!(!text(&clean).contains("leftovers"));

    let error = usage_error(&home, &["clean", "leftovers"]);
    assert!(error.contains("--item"), "{error}");
    for wrong in [&other, &file] {
        let wrong = wrong.to_str().unwrap();
        let error = usage_error(&home, &["clean", "leftovers", "--item", wrong]);
        assert!(error.contains("check leftovers"), "{error}");
    }
    let other = other.parent().unwrap().to_str().unwrap();
    usage_error(&home, &["clean", "leftovers", "--item", other]);
    assert!(file.exists());
}

#[test]
fn a_link_with_the_right_name_is_none() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    removed(&home, &[app("Tool", "Tool")]);
    let target = home.local("Elsewhere/a", 10);
    let link = home.local_appdata.join("Tool");
    let made = Command::new("cmd")
        .raw_arg(format!(
            "/C mklink /J \"{}\" \"{}\"",
            link.display(),
            target.parent().unwrap().display()
        ))
        .output()
        .unwrap();
    assert!(made.status.success());

    assert!(found(&home).is_empty());
    let link = link.to_str().unwrap();
    usage_error(&home, &["clean", "leftovers", "--item", link]);
    assert!(target.exists());
}

#[test]
fn an_entertainment_leftover_is_only_taken_by_its_exact_path() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let mut gone = app("Ultimate Vocal Remover version 5.6.1", GUID);
    gone["entertainment"] = value!(true);
    removed(&home, &[gone]);
    let file = home.local("Programs/Ultimate Vocal Remover/a", 10);
    let folder = file.parent().unwrap();

    let doc = check(&home);
    assert!(!doc.to_string().contains("Vocal"), "{doc}");
    assert_eq!(doc["total_bytes"], 0);
    let shown = text(&home.run(&["check", "leftovers"]));
    assert!(!shown.contains("Vocal"), "{shown}");
    let error = usage_error(&home, &["clean", "leftovers"]);
    assert!(!error.contains("Vocal"), "{error}");

    let item = apply_with_yes(&home, &plan(&home, folder));
    assert_eq!(item["result"], "done", "{item}");
    assert!(!folder.exists());
}

#[test]
fn the_folder_of_a_developer_or_ai_tool_is_none() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let names = ["Ollama", "LMStudio", "Cursor", "opencode", "conda"];
    let mut apps = vec![app("Ollama version 1.2", "Ollama_is1")];
    apps.extend(names[1..].iter().map(|name| app(name, name)));
    removed(&home, &apps);
    for name in names {
        home.profile(&format!(".{}/a", name.to_lowercase()), 10);
    }

    assert!(found(&home).is_empty());
}

#[test]
fn the_folder_of_the_publisher_of_an_installed_app_is_none() {
    let home = Home::new();
    let apps = TestApps::new(&home);
    removed(&home, &[app("Acme", "Acme"), app("Pal Works", "PalWorks")]);
    home.local("Acme/a", 10);
    roaming(&home, "Pal Works/a");
    assert_eq!(found(&home).len(), 2);

    for (id, name, publisher) in [
        ("user/a", "Editor", "Acme Co., Ltd."),
        ("pc/b", "Viewer", "Pal Works"),
    ] {
        let entry = apps.app(id, name);
        entry.set_value("Publisher", &publisher).unwrap();
    }

    assert!(found(&home).is_empty());
}

#[test]
fn an_app_that_a_run_did_not_remove_leaves_nothing() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let item = |name: &str, result: &str| {
        value!({"target": "apps", "path": name, "result": result,
            "freed_bytes": 0, "error": null})
    };
    let names = ["Gone", "Skipped", "Failed", "Unreached"];
    saved_run(
        &home,
        &names.map(|name| app(name, name)),
        &[
            item("Gone", "done"),
            item("Skipped", "skipped"),
            item("Failed", "failed"),
        ],
    );
    for name in names {
        home.local(&format!("{name}/a"), 10);
    }

    assert_eq!(
        found(&home),
        [r"LocalAppData\Gone", r"LocalAppData\Unreached"]
    );
}

#[test]
fn an_empty_leftover_is_in_the_text() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    removed(&home, &[app("Tool", "Tool")]);
    let folder = home.local_appdata.join("Tool");
    fs::create_dir_all(&folder).unwrap();

    let shown = text(&home.run(&["check", "leftovers"]));

    assert!(shown.contains(folder.to_str().unwrap()), "{shown}");
    assert!(!shown.contains("Nothing that takes space"), "{shown}");
}

/// The folder of an app that is removed. It is not there, so its programs are gone.
fn gone(home: &Home, name: &str) -> PathBuf {
    home.dir.path().join("AppData").join(format!("Gone {name}"))
}

/// Writes the run that removed an app with this install folder.
fn removed_from(home: &Home, name: &str, folder: &Path, entertainment: bool) {
    let mut removed_app = app(name, name);
    removed_app["folder"] = value!(folder.to_str().unwrap());
    removed_app["entertainment"] = value!(entertainment);
    removed(home, &[removed_app]);
}

/// The `Run` key of the test home. It goes with the `TestApps` of the home.
fn run_key(home: &Home) -> RegKey {
    let real = fs::canonicalize(home.dir.path()).unwrap();
    let path = format!(r"{}\Run", test_key(&real));
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(path)
        .unwrap()
        .0
}

fn run_value(home: &Home, name: &str, command: &str) {
    run_key(home).set_value(name, &command).unwrap();
}

fn startup(home: &Home, name: &str, bytes: &[u8]) -> PathBuf {
    let folder = home
        .dir
        .path()
        .join(r"AppData\Microsoft\Windows\Start Menu\Programs\Startup");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

/// The bytes of a shortcut as far as cclean reads them: the path between other bytes.
fn shortcut(program: &Path) -> Vec<u8> {
    let mut bytes = vec![0x4c, 0, 0, 0, 1, 0x14, 2, 0];
    let program = program.to_str().unwrap().encode_utf16();
    bytes.extend(program.flat_map(u16::to_le_bytes));
    bytes.extend([0, 0, 9, 9]);
    bytes
}

fn task(program: &Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task>\n  <Actions>\n    <Exec>\n      \
         <Command>\"{}\"</Command>\n    </Exec>\n  </Actions>\n</Task>",
        program.display()
    )
}

fn tasks(home: &Home, tasks: &[(&str, &str)]) {
    let list: String = tasks
        .iter()
        .map(|(name, xml)| format!("<!-- {name} -->\n{xml}\n\n"))
        .collect();
    stand_in(home, "tasks.xml", &format!("<Tasks>\n\n{list}</Tasks>\n"));
}

/// The names under which `check` lists leftovers, sorted.
fn listed(home: &Home) -> Vec<String> {
    let doc = check(home);
    let items = doc["targets"][0]["items"].as_array().unwrap();
    let mut paths: Vec<String> = items
        .iter()
        .map(|item| item["path"].as_str().unwrap().to_owned())
        .collect();
    paths.sort();
    paths
}

fn plan_entries(home: &Home, names: &[&str]) -> String {
    let mut args = vec!["plan", "clean", "leftovers", "--json"];
    for name in names {
        args.extend(["--item", name]);
    }
    let plan = json(&home.run(&args), 0);
    plan["plan"].as_str().unwrap().to_owned()
}

#[test]
fn an_entry_of_each_kind_goes_and_its_copy_is_in_the_run() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let folder = gone(&home, "Tool");
    removed_from(&home, "Tool", &folder, false);
    let program = folder.join("tool.exe");
    let wrapped = format!(
        r#""C:\Windows\System32\conhost.exe" --headless "{}" sweep"#,
        program.display()
    );
    run_value(&home, "Tool", &wrapped);
    let command = r"%APPDATA%\Gone Tool\tool.exe --hidden";
    let expanding = RegValue {
        bytes: command
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<u8>>()
            .into(),
        vtype: RegType::REG_EXPAND_SZ,
    };
    run_key(&home)
        .set_raw_value("ToolUpdate", &expanding)
        .unwrap();
    let wrapped_data = run_key(&home).get_raw_value("Tool").unwrap().bytes;
    let link_bytes = shortcut(&program);
    let link = startup(&home, "Tool.lnk", &link_bytes);
    let script_bytes = format!("@echo off\r\nstart \"\" \"{}\"\r\n", program.display());
    let script = startup(&home, "tool.cmd", script_bytes.as_bytes());
    let xml = task(&program);
    let other = task(Path::new(r"C:\Apps\other.exe"));
    tasks(&home, &[(r"\Tool Update", &xml), (r"\Other", &other)]);

    let names = [
        "Run: Tool",
        "Run: ToolUpdate",
        "Startup: Tool.lnk",
        "Startup: tool.cmd",
        r"Task: \Tool Update",
    ];
    assert_eq!(listed(&home), names);
    let doc = check(&home);
    assert_eq!(doc["targets"][0]["items"][0]["bytes"], 0);
    let shown = home.run(&["check", "leftovers"]);
    assert!(text(&shown).contains("5 autostart entries"), "{shown:?}");

    let run = run_with_yes(&home, &plan_entries(&home, &names));

    for item in run["items"].as_array().unwrap() {
        assert_eq!(item["result"], "done", "{item}");
    }
    assert_eq!(run["items"].as_array().unwrap().len(), 5);
    let copies = run["removed_autostart"].as_array().unwrap();
    let copy = |name: &str| copies.iter().find(|copy| copy["name"] == name).unwrap();
    assert_eq!(copy("Tool")["value_type"], "REG_SZ");
    assert_eq!(copy("Tool")["data"], value!(wrapped_data.to_vec()));
    assert_eq!(copy("ToolUpdate")["value_type"], "REG_EXPAND_SZ");
    assert_eq!(copy("ToolUpdate")["data"], value!(expanding.bytes.to_vec()));
    assert_eq!(copy("Tool.lnk")["bytes"], value!(link_bytes));
    assert_eq!(copy("tool.cmd")["bytes"], value!(script_bytes.as_bytes()));
    assert_eq!(copy(r"\Tool Update")["xml"], value!(xml));

    assert!(run_key(&home).enum_values().next().is_none());
    assert!(!link.exists() && !script.exists());
    let left = fs::read_to_string(home.dir.path().join("stand-ins/tasks.xml")).unwrap();
    assert!(!left.contains("Tool Update") && left.contains(&other));
    assert!(listed(&home).is_empty());
}

#[test]
fn an_entry_stays_when_its_program_is_there_or_of_another_app_or_it_changed() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let folder = gone(&home, "Tool");
    removed_from(&home, "Tool", &folder, false);
    let there = file(&folder.join("there.exe"));
    run_value(&home, "There", &format!("\"{}\"", there.display()));
    run_value(&home, "Other", r"C:\Apps\Gone Tool\tool.exe");
    let gone_program = folder.join("tool.exe").display().to_string();
    run_value(&home, "Tool", &format!("\"{gone_program}\""));
    // The folder is listed too, since it holds the program that is still there.
    let entries: Vec<String> = listed(&home)
        .into_iter()
        .filter(|name| name.starts_with("Run: "))
        .collect();
    assert_eq!(entries, ["Run: Tool"]);
    let message = usage_error(
        &home,
        &["plan", "clean", "leftovers", "--item", "Run: There"],
    );
    assert!(message.contains("check leftovers"), "{message}");

    let plan = plan_entries(&home, &["Run: Tool"]);
    run_value(&home, "Tool", &format!("\"{gone_program}\" --changed"));
    let run = run_with_yes(&home, &plan);

    assert_eq!(run["items"][0]["result"], "skipped", "{run}");
    assert!(run["removed_autostart"].is_null(), "{run}");
    assert_eq!(run_key(&home).enum_values().count(), 3);
}

#[test]
fn a_task_that_cannot_be_deleted_is_failed() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let folder = gone(&home, "Tool");
    removed_from(&home, "Tool", &folder, false);
    let xml = task(&folder.join("tool.exe"));
    tasks(&home, &[(r"\Tool", &xml)]);
    stand_in(&home, "tasks-denied.txt", "\\Tool\n");

    let run = run_with_yes(&home, &plan_entries(&home, &[r"Task: \Tool"]));

    let item = &run["items"][0];
    assert_eq!(item["result"], "failed", "{run}");
    let error = item["error"].as_str().unwrap();
    assert!(error.contains("admin rights"), "{error}");
    assert_eq!(run["removed_autostart"][0]["xml"], value!(xml));
    assert_eq!(listed(&home), [r"Task: \Tool"]);
}

#[test]
fn an_entry_of_an_entertainment_app_is_taken_only_by_its_name() {
    let home = Home::new();
    let _apps = TestApps::new(&home);
    let folder = gone(&home, "Game");
    removed_from(&home, "Game", &folder, true);
    run_value(
        &home,
        "Game",
        &folder.join("game.exe").display().to_string(),
    );
    assert!(listed(&home).is_empty());

    let run = run_with_yes(&home, &plan_entries(&home, &["Run: Game"]));

    assert_eq!(run["items"][0]["result"], "done", "{run}");
    let old = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(old["run"], "r1", "a run without copies is still read");
}
