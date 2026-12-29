//! Admin items and the copy of cclean that does them. In a test home the copy is a normal child
//! and its jobs answer from a file or work on the test key, so no test asks Windows for admin rights.

#[allow(dead_code)]
mod common;

use std::env;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use cclean::{
    ApplyError, Approval, Consent, Item, ItemResult, Place, ProtectedPaths, Roots, Run, RunState,
    StateFolder, Workplace, apply, find_items, plan_hash, read_plan, save_plan,
};
use common::{Home, asked, expect, json, text};
use serde_json::{Value, json};
use shared_roots::roots as roots_at;

#[path = "common/roots.rs"]
mod shared_roots;

#[cfg(windows)]
#[allow(dead_code)]
#[path = "common/apps.rs"]
mod test_apps;

const CCLEAN: &str = env!("CARGO_BIN_EXE_cclean");
const NUMBER: &str = "00112233445566778899aabbccddeeff";

fn stand_in(home: &Home, name: &str, content: &str) {
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), content).unwrap();
}

/// Plans `admin-test` and returns the plan with its hash.
fn plan_admin(home: &Home) -> (String, String) {
    let plan = json(&home.run(&["plan", "clean", "admin-test", "--json"]), 0);
    let id = plan["plan"].as_str().unwrap().to_owned();
    let state = StateFolder::new(home.dir.path());
    let hash = plan_hash(&read_plan(&state, &id).unwrap()).unwrap();
    (id, hash.to_string())
}

fn edit_json(path: &Path, change: impl FnOnce(&mut Value)) {
    let mut record: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    change(&mut record);
    fs::write(path, record.to_string()).unwrap();
}

/// Makes it look as if a run of the plan goes on, as long as the file is held.
fn start_run(home: &Home, plan: &str) -> fs::File {
    let state = home.state();
    edit_json(&state.join("plans").join(format!("{plan}.json")), |plan| {
        plan["used_by"] = json!("r1");
    });
    fs::create_dir_all(state.join("runs")).unwrap();
    let run = json!({
        "version": 1, "run": "r1", "plan": plan, "state": "running", "started_at_ms": 1,
        "ended_at_ms": null, "freed_bytes": 0, "items": []
    });
    fs::write(state.join("runs/r1.json"), run.to_string()).unwrap();
    let lock = fs::File::create(state.join("change.lock")).unwrap();
    lock.lock().unwrap();
    lock
}

/// The side of the normal cclean.
fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    (listener, port)
}

fn accept(listener: &TcpListener, copy: &mut Child) -> TcpStream {
    let started = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            Err(err) => assert_eq!(err.kind(), ErrorKind::WouldBlock),
        }
        assert!(copy.try_wait().unwrap().is_none(), "the copy ended");
        assert!(started.elapsed() < Duration::from_secs(20));
        sleep(Duration::from_millis(10));
    }
}

fn nobody_came(listener: &TcpListener) -> bool {
    listener
        .accept()
        .is_err_and(|err| err.kind() == ErrorKind::WouldBlock)
}

fn start_copy(home: &Home, arguments: &[&str]) -> Child {
    home.command(&[&["elevated"], arguments].concat())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[cfg(windows)]
fn hash_of(home: &Home, plan: &str) -> String {
    let state = StateFolder::new(home.dir.path());
    plan_hash(&read_plan(&state, plan).unwrap())
        .unwrap()
        .to_string()
}

/// One copy that gets its go. Returns what it said, line by line.
#[cfg(windows)]
fn run_copy(home: &Home, hash: &str, ids: &[&str]) -> Vec<Value> {
    let (listener, port) = listen();
    let mut copy = start_copy(home, &[&[hash, port.as_str(), NUMBER], ids].concat());
    let mut stream = accept(&listener, &mut copy);
    read_number(&mut stream);
    stream.write_all(b"go\n").unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    expect(&copy.wait_with_output().unwrap(), 0);
    said.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn read_number(stream: &mut TcpStream) -> String {
    let mut number = [0; NUMBER.len() + 1];
    stream.read_exact(&mut number).unwrap();
    String::from_utf8(number.to_vec()).unwrap()
}

fn refused(output: &Output, code: i32, why: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    assert!(stderr.contains(why), "{stderr}");
    assert_eq!(text(output), "");
}

/// Applies a plan with a yes, in the place and with the program that a test wants.
fn apply_with(home: &Home, items: Vec<Item>, place: &Place, program: &Path) -> Run {
    let roots = roots(home);
    let state = StateFolder::new(home.dir.path());
    let plan = save_plan(&state, items, None, SystemTime::now()).unwrap();
    // So that the plan is later than the files on any clock.
    sleep(Duration::from_millis(30));
    let workplace = Workplace {
        roots: &roots,
        protected: &ProtectedPaths::from_roots(&roots, &[]),
        place,
        program,
    };
    let consent = Consent::Person(plan_hash(&plan).unwrap());
    let now = SystemTime::now();
    apply(&state, workplace, &plan.plan, consent, now, |_| {}).unwrap()
}

fn roots(home: &Home) -> Roots {
    Roots {
        processes: || Ok(Vec::new()),
        windows: Some(home.dir.path().join("Windows")),
        ..roots_at(home.local_appdata.clone(), home.user_profile.clone())
    }
}

fn find(home: &Home, ids: &[&str]) -> Vec<Item> {
    find_items(&roots(home), ids, SystemTime::now(), |_| {}).items
}

fn test_home(home: &Home) -> Place {
    Place::TestHome(home.dir.path().to_path_buf())
}

#[test]
fn after_a_yes_the_admin_item_is_done_by_the_copy() {
    let home = Home::new();
    stand_in(&home, "answer.txt", "yes\n");
    stand_in(&home, "admin-test.txt", "done\n");

    let waits = asked(&home.run(&["clean", "admin-test", "--json"]), 3);
    let item = &waits["asked"]["items"][0];
    assert_eq!(item["path"], r"HKLM\SOFTWARE");
    assert_eq!(item["bytes"], 0);
    assert_eq!(item["approval"], "ask");

    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(run["state"], "done");
    assert_eq!(
        run["items"],
        json!([{
            "target": "admin-test", "path": r"HKLM\SOFTWARE", "result": "done",
            "freed_bytes": 0, "error": null
        }])
    );
}

/// 30 bytes of downloaded updates. Returns the file.
fn update_file(home: &Home) -> PathBuf {
    let folder = home
        .dir
        .path()
        .join("Windows/SoftwareDistribution/Download/a");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("update.cab");
    fs::write(&file, [b'x'; 30]).unwrap();
    file
}

#[test]
fn one_yes_and_one_copy_do_all_admin_items() {
    let home = Home::new();
    let file = update_file(&home);
    stand_in(&home, "answer.txt", "yes\n");
    stand_in(&home, "windows-update-cache.txt", "done\n");
    stand_in(&home, "admin-test.txt", "done\n");

    let waits = asked(
        &home.run(&["clean", "windows-update-cache", "admin-test", "--json"]),
        3,
    );
    let item = &waits["asked"]["items"][0];
    assert_eq!(item["target"], "windows-update-cache");
    assert_eq!(item["bytes"], 30);
    assert_eq!(item["approval"], "ask");

    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(run["state"], "done");
    let items = run["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for (item, target) in items.iter().zip(["windows-update-cache", "admin-test"]) {
        assert_eq!(item["target"], target);
        assert_eq!(item["result"], "done");
    }
    assert!(file.exists(), "a test home deletes nothing here");
}

#[test]
fn without_admin_rights_the_update_cache_stays_and_fails() {
    let home = Home::new();
    let file = update_file(&home);
    let program = home.dir.path().join("gone.exe");

    let items = find(&home, &["windows-update-cache"]);
    let run = apply_with(&home, items, &test_home(&home), &program);

    assert_eq!(run.state, RunState::Failed);
    assert_eq!(run.items[0].result, ItemResult::Failed);
    let error = run.items[0].error.as_deref().unwrap();
    assert!(error.contains("no admin rights"), "{error}");
    assert!(file.exists());
}

#[test]
fn a_job_that_fails_says_why_in_the_run() {
    let home = Home::new();
    stand_in(&home, "answer.txt", "yes\n");
    stand_in(&home, "admin-test.txt", "Windows said no.");

    asked(&home.run(&["clean", "admin-test", "--json"]), 3);

    let run = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(run["state"], "failed");
    assert_eq!(run["items"][0]["error"], "Windows said no.");
}

#[test]
fn the_copy_works_only_after_the_number_was_taken() {
    let home = Home::new();
    stand_in(&home, "admin-test.txt", "done");
    let (plan, hash) = plan_admin(&home);
    let _run = start_run(&home, &plan);
    let (listener, port) = listen();
    let arguments = [hash.as_str(), &port, NUMBER, "admin-test"];

    let mut copy = start_copy(&home, &arguments);
    let mut stream = accept(&listener, &mut copy);
    assert_eq!(read_number(&mut stream), format!("{NUMBER}\n"));
    stream.write_all(b"go\n").unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["target"], "admin-test");
    assert_eq!(said["result"], "done");
    expect(&copy.wait_with_output().unwrap(), 0);

    // Another program that listens there gets the number and no result.
    let mut copy = start_copy(&home, &arguments);
    let mut stream = accept(&listener, &mut copy);
    read_number(&mut stream);
    stream.write_all(b"no\n").unwrap();
    let mut said = String::new();
    // Windows may end such a connection with an error.
    let _ = stream.read_to_string(&mut said);
    assert_eq!(said, "");
    refused(&copy.wait_with_output().unwrap(), 1, "another program");
}

#[test]
fn the_copy_refuses_what_nobody_agreed_to() {
    let home = Home::new();
    stand_in(&home, "admin-test.txt", "done");
    let (plan, hash) = plan_admin(&home);
    let (listener, port) = listen();
    let call = |hash: &str, ids: &[&str]| {
        let arguments = [&[hash, port.as_str(), NUMBER], ids].concat();
        start_copy(&home, &arguments).wait_with_output().unwrap()
    };

    refused(&call(&hash, &["admin-test"]), 1, "no run of this plan");

    let run = start_run(&home, &plan);
    let only_admin = "only targets that need admin rights";
    refused(&call(&hash, &["no-such-target"]), 2, only_admin);
    refused(&call(&hash, &["temp"]), 2, only_admin);
    refused(&call(&hash, &["admin-test", "temp"]), 2, only_admin);
    refused(&call(&hash, &["admin-test", "admin-test"]), 2, "twice");
    refused(&call(&"0".repeat(64), &["admin-test"]), 1, "no such plan");
    refused(&call("p1", &["admin-test"]), 2, "not the hash");
    refused(&call(&hash, &[]), 2, "required");

    // Its run was cut off.
    drop(run);
    refused(&call(&hash, &["admin-test"]), 1, "no run of this plan");

    assert!(nobody_came(&listener));
}

#[test]
fn the_copy_refuses_a_target_that_is_not_in_the_plan() {
    let home = Home::new();
    home.local("Temp/a.tmp", 100);
    stand_in(&home, "admin-test.txt", "done");
    let plan = json(&home.run(&["plan", "clean", "temp", "--json"]), 0);
    let plan = plan["plan"].as_str().unwrap();
    let state = StateFolder::new(home.dir.path());
    let hash = plan_hash(&read_plan(&state, plan).unwrap()).unwrap();
    let _run = start_run(&home, plan);
    let (listener, port) = listen();

    let copy = start_copy(&home, &[&hash.to_string(), &port, NUMBER, "admin-test"]);

    refused(&copy.wait_with_output().unwrap(), 1, "other targets");
    assert!(nobody_came(&listener));
}

#[test]
fn the_copy_refuses_a_moved_state_folder() {
    let home = Home::new();
    let (plan, hash) = plan_admin(&home);
    let _run = start_run(&home, &plan);
    let (listener, port) = listen();
    let elsewhere = tempfile::tempdir().unwrap();

    let output = home
        .command(&["elevated", &hash, &port, NUMBER, "admin-test"])
        .env("APPDATA", elsewhere.path())
        .output()
        .unwrap();

    refused(&output, 1, "CCLEAN_HOME is set");
    assert!(nobody_came(&listener));
}

#[test]
fn a_copy_that_never_gets_in_touch_fails_after_the_other_items() {
    let home = Home::new();
    let temp = home.local("Temp/a.tmp", 100);
    let mut items = find(&home, &["admin-test", "temp"]);
    items.sort_by(|a, b| a.target.cmp(&b.target));
    assert_eq!(items[0].target, "admin-test");
    // It ends at once, as it does not know these arguments.
    let system = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32");

    let run = apply_with(&home, items, &test_home(&home), &system.join("whoami.exe"));

    assert!(!temp.exists());
    assert_eq!(run.state, RunState::Partial);
    let targets: Vec<&str> = run.items.iter().map(|item| item.target.as_str()).collect();
    assert_eq!(targets, ["temp", "admin-test"]);
    assert_eq!(run.items[1].result, ItemResult::Failed);
    let error = run.items[1].error.as_deref().unwrap();
    assert!(error.contains("did not get in touch"), "{error}");
}

#[test]
fn a_program_that_does_not_start_fails() {
    let home = Home::new();
    let program = home.dir.path().join("gone.exe");

    let items = find(&home, &["admin-test"]);
    let run = apply_with(&home, items, &test_home(&home), &program);

    assert_eq!(run.state, RunState::Failed);
    let error = run.items[0].error.as_deref().unwrap();
    assert!(error.contains("gone.exe"), "{error}");
}

#[test]
fn with_a_moved_state_folder_nothing_is_started() {
    let home = Home::new();

    let items = find(&home, &["admin-test"]);
    let run = apply_with(&home, items, &Place::MovedState, Path::new(CCLEAN));

    assert_eq!(run.state, RunState::Failed);
    let error = run.items[0].error.as_deref().unwrap();
    assert!(error.contains("CCLEAN_HOME is set"), "{error}");
}

/// The words after `elevated` when cclean started this test program as its copy.
fn arguments_of_a_copy() -> Option<Vec<String>> {
    let mut arguments = env::args().skip(1);
    (arguments.next()? == "elevated").then(|| arguments.collect())
}

/// The only test here with this word in its name, so it runs alone when this program is the copy.
/// It claims success with a wrong number, then takes the right one and dies in its answer.
#[test]
fn elevated_copy_that_lies_and_dies() {
    const DONE: &str = r#"{"target":"admin-test","result":"done","freed_bytes":7,"error":null}"#;
    if let Some(arguments) = arguments_of_a_copy() {
        let port: u16 = arguments[1].parse().unwrap();
        let connect = || TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let mut liar = connect();
        write!(liar, "{NUMBER}\n{DONE}\n").unwrap();
        let _silent = connect();

        let mut copy = connect();
        writeln!(copy, "{}", arguments[2]).unwrap();
        let mut answer = [0; 3];
        copy.read_exact(&mut answer).unwrap();
        assert_eq!(&answer, b"go\n");
        copy.write_all(&DONE.as_bytes()[..30]).unwrap();
        return;
    }
    let home = Home::new();
    let program = env::current_exe().unwrap();

    let items = find(&home, &["admin-test"]);
    let run = apply_with(&home, items, &test_home(&home), &program);

    assert_eq!(run.state, RunState::Failed);
    assert_eq!(run.freed_bytes, 0);
    let error = run.items[0].error.as_deref().unwrap();
    assert!(error.contains("ended without saying"), "{error}");
}

#[test]
fn an_admin_item_that_was_edited_to_be_free_still_needs_a_yes() {
    let home = Home::new();
    stand_in(&home, "admin-test.txt", "done");
    let mut items = find(&home, &["admin-test"]);
    items[0].approval = Approval::Free;
    let roots = roots(&home);
    let state = StateFolder::new(home.dir.path());
    let now = SystemTime::now();
    let plan = save_plan(&state, items, None, now).unwrap();
    let workplace = Workplace {
        roots: &roots,
        protected: &ProtectedPaths::from_roots(&roots, &[]),
        place: &test_home(&home),
        program: Path::new(CCLEAN),
    };

    let refused = apply(
        &state,
        workplace,
        &plan.plan,
        Consent::FreeOnly,
        now,
        |_| {},
    );

    assert!(matches!(refused, Err(ApplyError::NeedsYes { .. })));
}

#[test]
fn only_clean_and_plan_know_the_admin_test() {
    let home = Home::new();
    home.local("Temp/a.tmp", 100);

    for arguments in [["list", "--json"], ["check", "--json"], ["run", "--json"]] {
        let output = home.run(&arguments);
        expect(&output, 0);
        let said = text(&output);
        assert!(said.contains("temp"), "{said}");
        assert!(!said.contains("admin-test"), "{said}");
    }
    let help = text(&home.run(&["--help"]));
    assert!(!help.contains("elevated"), "{help}");
    refused(&home.run(&["check", "admin-test"]), 2, "unknown target");
    let typo = home.run(&["clean", "admin-tes"]);
    refused(&typo, 2, "unknown target");
    assert!(!String::from_utf8_lossy(&typo.stderr).contains("\"admin-test\""));

    let plan = home.run(&["plan", "clean", "admin-test"]);
    expect(&plan, 0);
    let said = text(&plan);
    assert!(
        said.contains("Windows asks for admin rights: Admin rights test."),
        "{said}"
    );
    assert!(!said.contains("Nothing that takes space"), "{said}");
}

/// The copy turns settings off for real, on the test key.
#[cfg(windows)]
mod settings {
    use cclean::{Hive, SETTINGS, Value as SettingValue, test_key};
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::test_apps::TestApps;
    use super::*;

    const ALL: [&str; 3] = ["diagnostic-data", "recall", "web-search"];

    fn value(id: &str) -> &'static SettingValue {
        let setting = SETTINGS.iter().find(|setting| setting.id == id).unwrap();
        assert!(setting.admin);
        &setting.values[0]
    }

    fn test_path(home: &Home, path: &str) -> String {
        let test = test_key(&fs::canonicalize(home.dir.path()).unwrap());
        format!(r"{test}\{path}")
    }

    fn key_of(home: &Home, value: &SettingValue) -> String {
        let hive = match value.hive {
            Hive::User => "HKCU",
            Hive::Machine => "HKLM",
        };
        test_path(home, &format!(r"{hive}\{}", value.key))
    }

    fn set<T: winreg::types::ToRegValue>(home: &Home, id: &str, data: &T) {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(key_of(home, value(id)))
            .unwrap();
        key.set_value(value(id).name, data).unwrap();
    }

    fn get<T: winreg::types::FromRegValue>(home: &Home, id: &str) -> Option<T> {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(key_of(home, value(id)));
        key.and_then(|key| key.get_value(value(id).name)).ok()
    }

    fn numbers(home: &Home) -> [Option<u32>; 3] {
        ALL.map(|id| get(home, id))
    }

    fn plan_settings(home: &Home, ids: &[&str]) -> String {
        let args = [&["plan", "debloat", "--json"], ids].concat();
        let plan = json(&home.run(&args), 0);
        plan["plan"].as_str().unwrap().to_owned()
    }

    #[test]
    fn one_copy_turns_all_three_off() {
        let home = Home::new();
        let _key = TestApps::new(&home);
        let plan = plan_settings(&home, &ALL);
        let _run = start_run(&home, &plan);

        let said = run_copy(&home, &hash_of(&home, &plan), &ALL);

        assert_eq!(said.len(), 3);
        for (report, id) in said.iter().zip(ALL) {
            assert_eq!(report["target"], id);
            assert_eq!(report["result"], "done", "{report}");
        }
        assert_eq!(numbers(&home), [Some(1); 3]);
    }

    #[test]
    fn a_part_of_the_plan_is_enough_but_nothing_else_is_taken() {
        let home = Home::new();
        let _key = TestApps::new(&home);
        let plan = plan_settings(&home, &["diagnostic-data", "recall"]);
        let hash = hash_of(&home, &plan);
        let _run = start_run(&home, &plan);
        let (listener, port) = listen();
        let call = |ids: &[&str]| {
            let arguments = [&[hash.as_str(), port.as_str(), NUMBER], ids].concat();
            start_copy(&home, &arguments).wait_with_output().unwrap()
        };

        refused(&call(&["web-search"]), 1, "other targets");
        refused(&call(&["recall", "web-search"]), 1, "other targets");
        refused(&call(&["recall", "advertising-id"]), 2, "only targets");
        assert!(nobody_came(&listener));
        assert_eq!(numbers(&home), [None; 3]);

        let said = run_copy(&home, &hash, &["recall"]);
        assert_eq!(said.len(), 1);
        assert_eq!(numbers(&home), [None, Some(1), None]);
    }

    #[test]
    fn an_edited_plan_leads_the_copy_to_no_other_key_or_value() {
        let home = Home::new();
        let _key = TestApps::new(&home);
        let plan = plan_settings(&home, &["recall"]);
        let path = home.state().join("plans").join(format!("{plan}.json"));
        edit_json(&path, |plan| {
            plan["items"][0]["path"] = json!(r"HKLM\SOFTWARE\Elsewhere");
            plan["items"][0]["change"] = json!([
                {"key": r"HKLM\SOFTWARE\Elsewhere", "name": "Other", "from": null, "to": 7}
            ]);
        });
        let _run = start_run(&home, &plan);

        let said = run_copy(&home, &hash_of(&home, &plan), &["recall"]);

        assert_eq!(said[0]["result"], "done");
        assert_eq!(numbers(&home), [None, Some(1), None]);
        let elsewhere = test_path(&home, r"HKLM\SOFTWARE\Elsewhere");
        assert!(
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(elsewhere)
                .is_err()
        );
    }

    #[test]
    fn the_copy_itself_looks_at_the_value_before_it_writes() {
        let home = Home::new();
        let _key = TestApps::new(&home);
        let plan = plan_settings(&home, &ALL);
        let _run = start_run(&home, &plan);
        set(&home, "diagnostic-data", &7_u32);
        set(&home, "recall", &"0");
        let hash = hash_of(&home, &plan);

        for report in run_copy(&home, &hash, &["diagnostic-data", "recall"]) {
            assert_eq!(report["result"], "failed", "{report}");
            let error = report["error"].as_str().unwrap();
            assert!(error.contains("could not put back"), "{error}");
        }
        assert_eq!(get::<u32>(&home, "diagnostic-data"), Some(7));
        assert_eq!(get::<String>(&home, "recall").as_deref(), Some("0"));

        // Off already, and stricter than what cclean writes.
        set(&home, "diagnostic-data", &0_u32);
        let said = run_copy(&home, &hash, &["diagnostic-data"]);
        assert_eq!(said[0]["result"], "done", "{said:?}");
        assert_eq!(get::<u32>(&home, "diagnostic-data"), Some(0));
    }
}

#[cfg(windows)]
mod startup {
    use cclean::test_key;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::test_apps::TestApps;
    use super::*;

    const RUN: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str =
        r"HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
    const TASK: &str = "<Task><Triggers><LogonTrigger/></Triggers><Settings><Enabled>true</Enabled>\
        </Settings><Actions><Exec><Command>C:\\Apps\\tool.exe</Command></Exec></Actions></Task>";

    /// `One` and `Two` in the `Run` key of the PC, and the task `\Tool`.
    struct Pc {
        home: Home,
        _key: TestApps,
    }

    impl Pc {
        fn new() -> Self {
            let home = Home::new();
            let _key = TestApps::new(&home);
            let pc = Self { home, _key };
            pc.command("One", r"C:\Apps\one.exe");
            pc.command("Two", r"C:\Apps\two.exe");
            pc.tasks(&format!("<!-- \\Tool -->\n{TASK}\n"));
            pc
        }

        fn key(&self, path: &str) -> RegKey {
            let test = test_key(&fs::canonicalize(self.home.dir.path()).unwrap());
            let path = format!(r"{test}\{path}");
            let key = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path);
            key.unwrap().0
        }

        fn command(&self, name: &str, command: &str) {
            self.key(RUN).set_value(name, &command).unwrap();
        }

        fn tasks(&self, tasks: &str) {
            stand_in(
                &self.home,
                "tasks.xml",
                &format!("<Tasks>\n{tasks}</Tasks>\n"),
            );
        }

        fn read_tasks(&self) -> String {
            fs::read_to_string(self.home.dir.path().join("stand-ins/tasks.xml")).unwrap()
        }

        /// The names that have a switch, whatever it says.
        fn switched(&self) -> Vec<String> {
            let mut names = Vec::new();
            for list in ["Run", "Run32", "StartupFolder"] {
                let key = self.key(&format!(r"{APPROVED}\{list}"));
                names.extend(key.enum_values().map(|value| value.unwrap().0));
            }
            names
        }

        /// A plan that turns `name` off, after `edit`, with a run of it that goes on and has the
        /// records of what the plan says. Returns what the copy reports.
        fn copy_with(
            &self,
            name: &str,
            between: impl FnOnce(&Self),
            edit: impl FnOnce(&mut Value),
        ) -> Vec<Value> {
            let (plan, _run) = self.start(name, edit);
            between(self);
            run_copy(&self.home, &hash_of(&self.home, &plan), &["startup-pc"])
        }

        fn start(&self, name: &str, edit: impl FnOnce(&mut Value)) -> (String, fs::File) {
            let args = ["plan", "startup", "off", name, "--json"];
            let plan = json(&self.home.run(&args), 0)["plan"].clone();
            let plan = plan.as_str().unwrap().to_owned();
            let path = self.home.state().join("plans").join(format!("{plan}.json"));
            let mut records = Vec::new();
            edit_json(&path, |plan| {
                edit(&mut plan["items"]);
                for item in plan["items"].as_array().unwrap() {
                    let mut record = item["startup"].clone();
                    record["target"] = item["target"].clone();
                    record["name"] = item["path"].clone();
                    records.push(record);
                }
            });
            let run = start_run(&self.home, &plan);
            edit_json(&self.home.state().join("runs/r1.json"), |run| {
                run["changed_startup"] = Value::Array(records);
            });
            (plan, run)
        }

        fn nothing_written(&self, said: &[Value], result: &str, why: &str) {
            assert_eq!(said.len(), 1, "{said:?}");
            assert_eq!(said[0]["result"], result, "{said:?}");
            let error = said[0]["error"].as_str().unwrap();
            assert!(error.contains(why), "{error}");
            assert_eq!(self.switched(), [""; 0]);
            assert!(!self.read_tasks().contains("false"));
        }
    }

    #[test]
    fn the_copy_reports_each_entry_by_its_digest() {
        let pc = Pc::new();
        let mut digest = Value::Null;

        let said = pc.copy_with(
            "One",
            |_| {},
            |items| {
                digest = items[0]["startup"]["digest"].clone();
                let mut unknown = items[0].clone();
                unknown["startup"]["digest"] = json!("0".repeat(64));
                items.as_array_mut().unwrap().insert(0, unknown);
            },
        );

        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0]["digest"], "0".repeat(64));
        assert_eq!(said[0]["result"], "failed");
        assert_eq!(said[1]["digest"], digest);
        assert_eq!(said[1]["result"], "done", "{said:?}");
        assert_eq!(pc.switched(), ["One"]);
    }

    #[test]
    fn what_the_copy_does_not_find_as_planned_is_not_written() {
        let pc = Pc::new();
        let said = pc.copy_with(
            "One",
            |_| {},
            |items| {
                items[0]["startup"]["digest"] = json!("0".repeat(64));
            },
        );
        pc.nothing_written(&said, "failed", "It is gone");

        let pc = Pc::new();
        let said = pc.copy_with("One", |pc| pc.command("One", r"C:\Apps\new.exe"), |_| {});
        pc.nothing_written(&said, "failed", "it was changed");

        let pc = Pc::new();
        let said = pc.copy_with(
            "One",
            |_| {},
            |items| {
                items[0]["startup"]["from"] = json!("off");
                items[0]["startup"]["to"] = json!("on");
            },
        );
        pc.nothing_written(&said, "skipped", "It is on already");

        let pc = Pc::new();
        let said = pc.copy_with(
            "One",
            |_| {},
            |items| {
                let twice = items[0].clone();
                items.as_array_mut().unwrap().push(twice);
            },
        );
        pc.nothing_written(&said, "failed", "twice");
    }

    #[test]
    fn two_entries_that_fit_are_both_left_alone() {
        let pc = Pc::new();
        let twice = |pc: &Pc| {
            let one = format!("<!-- \\Tool -->\n{TASK}\n");
            pc.tasks(&format!("{one}{one}"));
        };

        let said = pc.copy_with(r"\Tool", twice, |_| {});

        pc.nothing_written(&said, "failed", "Two entries fit");
    }

    #[test]
    fn the_copy_switches_no_task_of_windows() {
        let pc = Pc::new();
        let windows_task = |pc: &Pc| {
            // The same task, so with the same command, under a name of Windows.
            pc.tasks(&format!("<!-- \\Microsoft\\Windows\\Tool -->\n{TASK}\n"));
        };

        let said = pc.copy_with(r"\Tool", windows_task, |_| {});

        pc.nothing_written(&said, "failed", "It is gone");
    }

    #[test]
    fn names_paths_and_keys_in_the_plan_lead_the_copy_nowhere() {
        let pc = Pc::new();

        let said = pc.copy_with(
            "One",
            |_| {},
            |items| {
                items[0]["path"] = json!("Two");
                items[0]["startup"]["id"] = json!("pc/Two");
                for (field, value) in [
                    ("name", "Two"),
                    ("path", r"C:\Apps\two.exe"),
                    ("key", r"HKLM\SOFTWARE\Elsewhere"),
                ] {
                    items[0]["startup"][field] = json!(value);
                }
            },
        );

        assert_eq!(said[0]["result"], "done", "{said:?}");
        assert_eq!(pc.switched(), ["One"]);
        let test = test_key(&fs::canonicalize(pc.home.dir.path()).unwrap());
        let elsewhere = format!(r"{test}\HKLM\SOFTWARE\Elsewhere");
        let elsewhere = RegKey::predef(HKEY_CURRENT_USER).open_subkey(elsewhere);
        assert!(elsewhere.is_err());
    }

    #[test]
    fn the_copy_leaves_out_what_the_run_has_no_record_of() {
        let pc = Pc::new();
        let (plan, _run) = pc.start("One", |_| {});
        edit_json(&pc.home.state().join("runs/r1.json"), |run| {
            run["changed_startup"] = json!([]);
        });

        let said = run_copy(&pc.home, &hash_of(&pc.home, &plan), &["startup-pc"]);

        assert_eq!(said, [Value::Null; 0]);
        assert_eq!(pc.switched(), [""; 0]);
    }
}
