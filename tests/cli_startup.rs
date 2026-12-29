//! `startup`: what starts at sign-in, from each source of a test home.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

#[allow(dead_code)]
#[path = "common/apps.rs"]
mod test_apps;

#[path = "common/roots.rs"]
mod shared_roots;

use std::fs::{self, File};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

use cclean::{
    AppRegistry, StartupEntry, StateFolder, TICKET_VARIABLE, list_startup, make_ticket, test_key,
};
use common::{Home, asked, json, text};
use serde_json::{Value, json as value};
use test_apps::TestApps;
use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS, REG_OPTION_VOLATILE, RegType};
use winreg::{RegKey, RegValue};

const RUN: &str = "Run";
const PC_RUN: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run";
const PC_RUN_32: &str = r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const STORE: &str = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const FOLDER: &str = r"Microsoft\Windows\Start Menu\Programs\Startup";

/// A test home whose registry key is removed at the end.
struct Pc {
    home: Home,
    _key: TestApps,
}

impl Pc {
    fn new() -> Self {
        let home = Home::new();
        let _key = TestApps::new(&home);
        Self { home, _key }
    }

    fn key(&self, path: &str) -> RegKey {
        let test = test_key(&fs::canonicalize(self.home.dir.path()).unwrap());
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(format!(r"{test}\{path}"))
            .unwrap();
        key
    }

    fn run(&self, place: &str, name: &str, command: &str) {
        self.key(place).set_value(name, &command).unwrap();
    }

    /// The switch of Windows: 12 bytes, of which the first counts.
    fn approved(&self, hive: &str, list: &str, name: &str, first: u8) {
        let mut bytes = vec![0; 12];
        bytes[0] = first;
        let value = RegValue {
            bytes: bytes.into(),
            vtype: RegType::REG_BINARY,
        };
        self.key(&format!(r"{hive}\{APPROVED}\{list}"))
            .set_raw_value(name, &value)
            .unwrap();
    }

    fn store(&self, family: &str, task: &str, state: u32) {
        self.key(&format!(r"{STORE}\{family}\{task}"))
            .set_value("State", &state)
            .unwrap();
    }

    fn folder(&self, base: &str) -> PathBuf {
        let folder = self.home.dir.path().join(base).join(FOLDER);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn tasks(&self, tasks: &[(&str, String)]) {
        let list: String = tasks
            .iter()
            .map(|(name, xml)| format!("<!-- {name} -->\n{xml}\n\n"))
            .collect();
        let folder = self.home.dir.path().join("stand-ins");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("tasks.xml"),
            format!("<Tasks>\n\n{list}</Tasks>\n"),
        )
        .unwrap();
    }

    /// The bytes of a switch of the user, `None` when there is no value.
    fn switch(&self, list: &str, name: &str) -> Option<Vec<u8>> {
        self.switch_in("HKCU", list, name)
    }

    fn switch_in(&self, hive: &str, list: &str, name: &str) -> Option<Vec<u8>> {
        let key = self.key(&format!(r"{hive}\{APPROVED}\{list}"));
        let value = key.get_raw_value(name).ok()?;
        assert_eq!(value.vtype, RegType::REG_BINARY);
        Some(value.bytes.into_owned())
    }

    /// What the owner types in the yes window.
    fn answers(&self, typed: &str) {
        let folder = self.home.dir.path().join("stand-ins");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("answer.txt"), format!("{typed}\n")).unwrap();
    }

    /// Runs a command that asks, and the owner says yes. Returns the run.
    fn yes(&self, args: &[&str]) -> Value {
        self.answers("yes");
        let doc = asked(&self.home.run(&[args, &["--json"]].concat()), 3);
        let plan = doc["asked"]["plan"].as_str().unwrap();
        let question = json(&self.home.run(&["history", plan, "--json"]), 0);
        let run = question["run"].as_str().unwrap();
        json(&self.home.run(&["history", run, "--json"]), 0)
    }

    fn plan(&self, action: &str, name: &str) -> String {
        let plan = json(
            &self.home.run(&["plan", "startup", action, name, "--json"]),
            0,
        );
        plan["plan"].as_str().unwrap().to_owned()
    }

    fn edit_plan(&self, plan: &str, change: impl FnOnce(&mut Value)) {
        let path = self.home.state().join(format!("plans/{plan}.json"));
        let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut saved);
        fs::write(&path, saved.to_string()).unwrap();
    }

    fn stand_in(&self, name: &str) -> PathBuf {
        self.home.dir.path().join("stand-ins").join(name)
    }

    /// One plan that turns all of these off. The command line takes one name for each plan.
    fn plan_off(&self, names: &[&str]) -> String {
        let plans: Vec<String> = names.iter().map(|name| self.plan("off", name)).collect();
        let items: Vec<Value> = plans
            .iter()
            .map(|plan| {
                let path = self.home.state().join(format!("plans/{plan}.json"));
                let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                saved["items"][0].clone()
            })
            .collect();
        self.edit_plan(&plans[0], |plan| plan["items"] = Value::Array(items));
        plans[0].clone()
    }

    fn usage_error(&self, args: &[&str]) -> String {
        let doc = json(&self.home.run(&[args, &["--json"]].concat()), 2);
        doc["error"]["message"].as_str().unwrap().to_owned()
    }

    fn list(&self) -> Value {
        json(&self.home.run(&["startup", "--json"]), 0)
    }

    /// As the library reads it, for what the JSON leaves out.
    fn entries(&self) -> Vec<StartupEntry> {
        let home = fs::canonicalize(self.home.dir.path()).unwrap();
        let mut roots = shared_roots::roots(
            self.home.local_appdata.clone(),
            self.home.user_profile.clone(),
        );
        roots.apps = AppRegistry::TestKey(test_key(&home));
        roots.state = Some(StateFolder::new(&home));
        list_startup(&roots).entries
    }
}

/// A task that starts `command` at sign-in.
fn task(command: &str, enabled: bool, trigger_enabled: bool) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task>\n  <Triggers>\n    <LogonTrigger>\n      \
         <Enabled>{trigger_enabled}</Enabled>\n    </LogonTrigger>\n  </Triggers>\n  <Principals>\n    \
         <Principal id=\"Author\">\n      <UserId>someone</UserId>\n    </Principal>\n  </Principals>\n  \
         <Settings>\n    <Enabled>{enabled}</Enabled>\n  </Settings>\n  <Actions Context=\"Author\">\n    \
         <Exec>\n      <Command>{command}</Command>\n    </Exec>\n  </Actions>\n</Task>"
    )
}

/// The id and state of each entry, in the order of the list.
fn states(doc: &Value) -> Vec<(String, String)> {
    doc["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let text = |field: &str| entry[field].as_str().unwrap().to_owned();
            (text("id"), text("state"))
        })
        .collect()
}

fn state_of(doc: &Value, id: &str) -> String {
    let found = states(doc).into_iter().find(|(found, _)| found == id);
    found.unwrap_or_else(|| panic!("no {id} in {doc}")).1
}

#[test]
fn every_source_is_listed_with_on_first() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");
    pc.run(PC_RUN, "Theirs", r"C:\Apps\theirs.exe");
    pc.run(PC_RUN_32, "Old", r"C:\Apps\old.exe");
    fs::write(pc.folder("AppData").join("a.cmd"), r"C:\Apps\a.exe").unwrap();
    fs::write(pc.folder("ProgramData").join("b.cmd"), r"C:\Apps\b.exe").unwrap();
    pc.store("Some.App_abc123", "StartIt", 2);
    pc.tasks(&[(r"\Tool", task(r"C:\Apps\tool.exe", true, true))]);
    pc.approved("HKCU", "Run", "Mine", 3);

    let doc = pc.list();

    let ids: Vec<String> = states(&doc).into_iter().map(|(id, _)| id).collect();
    assert_eq!(
        ids,
        [
            r"task/\Tool",
            "folder/a.cmd",
            "pc-folder/b.cmd",
            "pc32/Old",
            "store/Some.App_abc123/StartIt",
            "pc/Theirs",
            "user/Mine",
        ]
    );
    assert_eq!(state_of(&doc, "user/Mine"), "off");
    assert_eq!(
        doc["entries"][6],
        value!({"id": "user/Mine", "name": "Mine", "source": "user",
            "program": r"C:\Apps\mine.exe", "state": "off", "admin": false, "changeable": true})
    );
    assert_eq!(doc["entries"][4]["name"], "Some.App");
    assert_eq!(doc["entries"][4]["program"], Value::Null);
    let admin: Vec<bool> = doc["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["admin"].as_bool().unwrap())
        .collect();
    assert_eq!(admin, [true, false, true, true, false, true, false]);
    assert_eq!(doc["not_listed"], 0);
    assert_eq!(doc["unreadable"], 0);
}

#[test]
fn an_odd_first_byte_is_off_and_no_value_is_on() {
    let pc = Pc::new();
    let folder = pc.folder("AppData");
    let pc_folder = pc.folder("ProgramData");
    for first in 0..8 {
        let name = format!("n{first}");
        pc.run(RUN, &name, r"C:\Apps\a.exe");
        pc.approved("HKCU", "Run", &name, first);
    }
    let sources = [
        ("HKCU", "StartupFolder", "folder", &folder),
        ("HKLM", "StartupFolder", "pc-folder", &pc_folder),
    ];
    for (hive, list, prefix, folder) in sources {
        for (name, first) in [("on", 2), ("off", 1)] {
            let file = format!("{prefix}-{name}.cmd");
            fs::write(folder.join(&file), r"C:\Apps\a.exe").unwrap();
            pc.approved(hive, list, &file, first);
        }
        fs::write(folder.join(format!("{prefix}-unset.cmd")), "x").unwrap();
    }
    for (place, list, prefix) in [(PC_RUN, "Run", "pc"), (PC_RUN_32, "Run32", "pc32")] {
        pc.run(place, "Off", r"C:\Apps\a.exe");
        pc.run(place, "Unset", r"C:\Apps\a.exe");
        pc.approved("HKLM", list, "Off", 3);
        // A value without an entry is a leftover of Windows.
        pc.approved("HKLM", list, &format!("gone-{prefix}"), 3);
    }

    let doc = pc.list();

    for first in 0..8 {
        let wanted = if first % 2 == 0 { "on" } else { "off" };
        assert_eq!(state_of(&doc, &format!("user/n{first}")), wanted, "{first}");
    }
    for prefix in ["folder", "pc-folder"] {
        for (name, wanted) in [("on", "on"), ("off", "off"), ("unset", "on")] {
            let id = format!("{prefix}/{prefix}-{name}.cmd");
            assert_eq!(state_of(&doc, &id), wanted, "{id}");
        }
    }
    for prefix in ["pc", "pc32"] {
        assert_eq!(state_of(&doc, &format!("{prefix}/Off")), "off");
        assert_eq!(state_of(&doc, &format!("{prefix}/Unset")), "on");
    }
    assert_eq!(states(&doc).len(), 18);
}

#[test]
fn a_store_app_set_by_policy_cannot_be_changed() {
    let pc = Pc::new();
    for state in 0..5 {
        pc.store(&format!("App{state}_abc"), "Task", state);
    }
    // A key without a state is something else.
    pc.key(&format!(r"{STORE}\Other_abc\Schemas"))
        .set_value("Else", &1u32)
        .unwrap();

    let doc = pc.list();

    let mut found: Vec<(String, String, bool)> = doc["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let text = |field: &str| entry[field].as_str().unwrap().to_owned();
            let changeable = entry["changeable"].as_bool().unwrap();
            (text("name"), text("state"), changeable)
        })
        .collect();
    found.sort();
    let wanted = [
        ("App0", "off", true),
        ("App1", "off", true),
        ("App2", "on", true),
        ("App3", "off", false),
        ("App4", "on", false),
    ]
    .map(|(name, state, changeable)| (name.to_owned(), state.to_owned(), changeable));
    assert_eq!(found, wanted);
}

#[test]
fn a_task_is_off_by_its_settings_and_needs_a_logon_trigger() {
    let pc = Pc::new();
    let program = r"C:\Apps\a.exe";
    let at_boot = task(program, true, true).replace("LogonTrigger", "BootTrigger");
    pc.tasks(&[
        (r"\Quiet trigger", task(program, true, false)),
        (r"\Disabled", task(program, false, true)),
        (r"\At boot", at_boot),
    ]);

    let doc = pc.list();

    assert_eq!(
        states(&doc),
        [
            (r"task/\Quiet trigger".to_owned(), "on".to_owned()),
            (r"task/\Disabled".to_owned(), "off".to_owned()),
        ]
    );
}

#[test]
fn parts_of_windows_are_only_counted() {
    let pc = Pc::new();
    // cclean names a test home by its real path, and TEMP may be a short 8.3 name. The Windows
    // folder of a real PC has no short name.
    let home = fs::canonicalize(pc.home.dir.path()).unwrap();
    let guard = home
        .join(r"Windows\System32\guard.exe")
        .display()
        .to_string();
    // No command of Windows is written with this prefix.
    let inside = guard.trim_start_matches(r"\\?\").to_owned();
    pc.run(PC_RUN, "Guard", &inside);
    pc.run(PC_RUN_32, "Guard", &inside);
    fs::write(pc.folder("ProgramData").join("g.cmd"), &inside).unwrap();
    pc.tasks(&[(r"\Microsoft\Windows\Thing", task(&inside, true, true))]);
    // What the user added is shown, wherever its program is.
    pc.run(RUN, "Own", &inside);

    let doc = pc.list();

    assert_eq!(states(&doc), [("user/Own".to_owned(), "on".to_owned())]);
    assert_eq!(doc["not_listed"], 4);
}

#[test]
fn a_source_that_cannot_be_read_does_not_hide_the_others() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");
    let folder = pc.home.dir.path().join("AppData").join(FOLDER);
    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    fs::write(folder, "a file where the folder belongs").unwrap();
    fs::create_dir_all(pc.home.dir.path().join("stand-ins/tasks.xml")).unwrap();

    let doc = pc.list();

    assert_eq!(states(&doc), [("user/Mine".to_owned(), "on".to_owned())]);
    assert_eq!(doc["unreadable"], 2);
}

#[test]
fn the_digest_follows_what_is_run_and_not_the_state() {
    let pc = Pc::new();
    let digest = |command: &str, enabled: bool| {
        pc.tasks(&[(r"\Tool", task(command, enabled, true))]);
        pc.entries()[0].digest.clone()
    };

    let first = digest(r"C:\Apps\a.exe", true);

    assert_eq!(digest(r"C:\Apps\a.exe", false), first);
    assert_ne!(digest(r"C:\Apps\b.exe", true), first);
}

#[test]
fn text_lists_one_line_each_and_paths_adds_id_and_program() {
    let pc = Pc::new();
    pc.run(RUN, "Zed", r"C:\Apps\zed.exe");
    pc.run(RUN, "Alf", r"C:\Apps\alf.exe");
    pc.approved("HKCU", "Run", "Alf", 3);

    let short = text(&pc.home.run(&["startup"]));
    let long = text(&pc.home.run(&["startup", "--paths"]));

    assert!(short.contains("  on   Zed\n  off  Alf\n"), "{short}");
    assert!(!short.contains("zed.exe"), "{short}");
    assert!(long.contains("user/Zed\n"), "{long}");
    assert!(long.contains(r"C:\Apps\zed.exe"), "{long}");
}

#[test]
fn every_file_that_windows_starts_is_listed() {
    let pc = Pc::new();
    let folder = pc.folder("AppData");
    fs::write(folder.join("tool.exe"), "MZ").unwrap();
    fs::write(folder.join("run.bat"), r"C:\Apps\a.exe").unwrap();
    fs::write(folder.join("page.url"), "[InternetShortcut]").unwrap();
    fs::write(folder.join("plain"), "x").unwrap();
    fs::write(folder.join("big.lnk"), vec![0; 2 * 1024 * 1024]).unwrap();
    fs::write(folder.join("desktop.ini"), "x").unwrap();
    fs::create_dir(folder.join("sub")).unwrap();
    let hidden = folder.join("hidden.exe");
    fs::write(&hidden, "MZ").unwrap();
    let hide = Command::new("attrib").arg("+h").arg(&hidden).status();
    assert!(hide.unwrap().success());

    let doc = pc.list();

    let found: Vec<(&str, bool)> = doc["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let name = entry["name"].as_str().unwrap();
            (name, entry["program"].is_string())
        })
        .collect();
    assert_eq!(
        found,
        [
            ("big.lnk", false),
            ("page.url", false),
            ("plain", false),
            ("run.bat", true),
            ("tool.exe", true),
        ]
    );
    assert_eq!(doc["unreadable"], 0);
}

#[test]
fn a_file_that_cannot_be_opened_is_counted() {
    let pc = Pc::new();
    let folder = pc.folder("AppData");
    fs::write(folder.join("a.exe"), "MZ").unwrap();
    fs::write(folder.join("locked.exe"), "MZ").unwrap();
    // No one else may open it while this is held.
    let _lock = File::options()
        .read(true)
        .share_mode(0)
        .open(folder.join("locked.exe"))
        .unwrap();

    let doc = pc.list();

    assert_eq!(states(&doc), [("folder/a.exe".to_owned(), "on".to_owned())]);
    assert_eq!(doc["unreadable"], 1);
}

#[test]
fn a_task_that_cannot_be_read_is_counted() {
    let pc = Pc::new();
    let program = r"C:\Apps\a.exe";
    let good = task(program, true, true);
    let garbled = good.replace("someone", "some\u{FFFD}ne");
    let cut = good.replace("</Task>", "");
    let at_boot = garbled.replace("LogonTrigger", "BootTrigger");
    pc.tasks(&[
        (r"\Good", good),
        (r"\Garbled", garbled.clone()),
        (r"\Cut", cut),
        (r"\Garbled at boot", at_boot),
        (r"\Microsoft\Windows\Garbled", garbled),
    ]);

    let doc = pc.list();

    assert_eq!(states(&doc), [(r"task/\Good".to_owned(), "on".to_owned())]);
    assert_eq!(doc["unreadable"], 2);
    assert_eq!(doc["not_listed"], 1);
}

#[test]
fn off_waits_for_a_yes_and_a_no_changes_nothing() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");

    // Nobody has answered yet.
    let doc = asked(&pc.home.run(&["startup", "off", "Mine", "--json"]), 3);
    assert!(doc["run"].is_null(), "{doc}");
    assert_eq!(doc["asked"]["items"][0]["target"], "startup");
    assert_eq!(pc.switch("Run", "Mine"), None);

    pc.answers("no");
    asked(&pc.home.run(&["startup", "off", "Mine", "--json"]), 3);
    assert_eq!(pc.switch("Run", "Mine"), None);
    assert_eq!(state_of(&pc.list(), "user/Mine"), "on");
}

#[test]
fn a_yes_switches_as_windows_does_and_keeps_the_entry() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");
    fs::write(pc.folder("AppData").join("a.cmd"), r"C:\Apps\a.exe").unwrap();
    pc.store("Some.App_abc123", "StartIt", 2);

    // By name in any case, by id, and one of them twice.
    let run = pc.yes(&[
        "startup",
        "off",
        "mINE",
        "user/Mine",
        "folder/a.cmd",
        "Some.App",
    ]);

    assert_eq!(run["state"], "done", "{run}");
    assert_eq!(run["items"].as_array().unwrap().len(), 3);
    let changed = &run["changed_startup"][0];
    assert_eq!(changed["target"], "startup");
    assert_eq!(changed["id"], "user/Mine");
    assert_eq!(changed["from"], "on");
    assert_eq!(changed["to"], "off");
    for (list, name) in [("Run", "Mine"), ("StartupFolder", "a.cmd")] {
        let bytes = pc.switch(list, name).unwrap();
        assert_eq!(bytes.len(), 12);
        assert_eq!(bytes[..4], [3, 0, 0, 0]);
        // Any time after 2020, as Windows counts it.
        let time = u64::from_le_bytes(bytes[4..].try_into().unwrap());
        assert!(time > 132_223_104_000_000_000, "{time}");
    }
    let store = pc.key(&format!(r"{STORE}\Some.App_abc123\StartIt"));
    assert_eq!(store.get_value::<u32, _>("State").unwrap(), 1);
    let command: String = pc.key(RUN).get_value("Mine").unwrap();
    assert_eq!(command, r"C:\Apps\mine.exe");
    assert!(pc.folder("AppData").join("a.cmd").exists());

    let run = pc.yes(&["startup", "on", "Mine", "Some.App"]);

    assert_eq!(run["state"], "done", "{run}");
    let mut on = vec![0; 12];
    on[0] = 2;
    assert_eq!(pc.switch("Run", "Mine"), Some(on));
    assert_eq!(store.get_value::<u32, _>("State").unwrap(), 2);
    let said = text(&pc.home.run(&["history", run["run"].as_str().unwrap()]));
    assert!(said.contains("Turned on: Mine\n"), "{said}");
    assert!(!said.contains("Freed"), "{said}");
}

#[test]
fn the_plan_and_the_yes_window_say_what_would_change() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");

    let said = text(&pc.home.run(&["plan", "startup", "off", "Mine"]));

    let wanted = "Turn off: Mine\n  Entry: user/Mine\n  What changes: It does not start at sign-in";
    assert!(said.starts_with(wanted), "{said}");

    let state = StateFolder::new(pc.home.dir.path());
    let ticket = make_ticket(&state, "p1", SystemTime::now()).unwrap();
    let input = pc.home.dir.path().join("typed.txt");
    fs::write(&input, "no\n").unwrap();
    let window = pc
        .home
        .command(&["ask", "p1"])
        .env(TICKET_VARIABLE, ticket.plain())
        .stdin(File::open(input).unwrap())
        .output()
        .unwrap();
    let said = text(&window);
    for words in [
        "may it turn this off?",
        wanted,
        "Why it asks: It changes what starts",
        "Total: 1 startup entry.",
    ] {
        assert!(said.contains(words), "{words}: {said}");
    }
    assert_eq!(pc.switch("Run", "Mine"), None);
}

#[test]
fn an_entry_as_wanted_gives_no_change() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");

    for args in [
        &["startup", "on", "Mine"][..],
        &["plan", "startup", "on", "Mine"],
    ] {
        let said = text(&pc.home.run(args));
        assert_eq!(said.trim_end(), "On already: Mine. Nothing was changed.");
    }
    let run = json(&pc.home.run(&["startup", "on", "Mine", "--json"]), 0);

    assert!(run.get("asked").is_none(), "{run}");
    assert_eq!(pc.switch("Run", "Mine"), None);
}

#[test]
fn names_that_cannot_be_switched_are_usage_errors() {
    let pc = Pc::new();
    pc.run(RUN, "Twice", r"C:\Apps\a.exe");
    pc.run(PC_RUN, "Twice", r"C:\Apps\b.exe");
    pc.store("Policy_abc", "Task", 4);

    let twice = pc.usage_error(&["startup", "off", "twice"]);
    assert!(
        twice.contains("\"user/Twice\"") && twice.contains("\"pc/Twice\""),
        "{twice}"
    );
    let policy = pc.usage_error(&["plan", "startup", "off", "Policy"]);
    assert!(policy.contains("policy"), "{policy}");
    let unknown = pc.usage_error(&["startup", "off", "Twi"]);
    assert!(unknown.contains("cclean startup --paths"), "{unknown}");
    for command in ["check", "clean"] {
        for target in ["startup", "startup-pc"] {
            let error = pc.usage_error(&[command, target]);
            assert!(error.contains("cclean startup off"), "{error}");
        }
    }
}

#[test]
fn what_changed_after_the_plan_is_skipped() {
    let pc = Pc::new();
    for name in ["Command", "Gone", "State"] {
        pc.run(RUN, name, r"C:\Apps\a.exe");
    }
    let plans = ["Command", "Gone", "State"].map(|name| pc.plan("off", name));
    pc.run(RUN, "Command", r"C:\Apps\b.exe");
    pc.key(RUN).delete_value("Gone").unwrap();
    pc.approved("HKCU", "Run", "State", 1);

    let words = ["was changed", "is gone", "is off already"];
    for (plan, why) in plans.iter().zip(words) {
        let run = pc.yes(&["apply", plan]);

        assert_eq!(run["items"][0]["result"], "skipped", "{run}");
        let error = run["items"][0]["error"].as_str().unwrap();
        assert!(error.contains(why), "{error}");
        assert!(run.get("changed_startup").is_none(), "{run}");
    }
    assert_eq!(pc.switch("Run", "Command"), None);
    assert_eq!(pc.switch("Run", "Gone"), None);
    assert_eq!(pc.switch("Run", "State").unwrap()[0], 1);
}

#[test]
fn an_edited_plan_still_asks_and_writes_nothing_else() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");
    pc.run(PC_RUN, "Theirs", r"C:\Apps\theirs.exe");

    // A plan that calls itself free.
    let free = pc.plan("off", "Mine");
    pc.edit_plan(&free, |plan| {
        plan["items"][0]["approval"] = value!("free");
        plan["items"][0]["reason"] = Value::Null;
    });
    asked(&pc.home.run(&["apply", &free, "--json"]), 3);
    assert_eq!(pc.switch("Run", "Mine"), None);

    type Edit = fn(&mut Value);
    let edits: [(&str, Edit); 5] = [
        ("skipped", |item| {
            item["startup"]["id"] = value!("user/Nobody");
        }),
        ("failed", |item| {
            item["path"] = value!("Something harmless");
        }),
        ("failed", |item| {
            item.as_object_mut().unwrap().remove("startup");
        }),
        // The digest is still that of the other entry.
        ("skipped", |item| {
            item["target"] = value!("startup-pc");
            item["startup"]["id"] = value!("pc/Theirs");
        }),
        // An entry of the user does not get to the copy with admin rights, and the other way round.
        ("skipped", |item| {
            item["target"] = value!("startup-pc");
        }),
    ];
    for (result, edit) in edits {
        let plan = pc.plan("off", "Mine");
        pc.edit_plan(&plan, |plan| edit(&mut plan["items"][0]));

        let run = pc.yes(&["apply", &plan]);

        assert_eq!(run["items"][0]["result"], result, "{run}");
        assert!(run.get("changed_startup").is_none(), "{run}");
    }
    let doc = pc.list();
    assert_eq!(state_of(&doc, "user/Mine"), "on");
    assert_eq!(state_of(&doc, "pc/Theirs"), "on");
    for name in ["Nobody", "Something harmless"] {
        assert_eq!(pc.switch("Run", name), None);
    }
}

#[test]
fn a_refused_write_is_failed_and_leaves_nothing_to_undo() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");
    let test = test_key(&fs::canonicalize(pc.home.dir.path()).unwrap());
    // Windows refuses to make a lasting key below one that is gone at the next start.
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_options_flags(
            format!(r"{test}\HKCU\{APPROVED}"),
            REG_OPTION_VOLATILE,
            KEY_ALL_ACCESS,
        )
        .unwrap();

    let run = pc.yes(&["startup", "off", "Mine"]);

    assert_eq!(run["items"][0]["result"], "failed", "{run}");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("could not be written"), "{error}");
    assert!(run.get("changed_startup").is_none(), "{run}");
    let undo = pc.usage_error(&["undo", run["run"].as_str().unwrap()]);
    assert!(!undo.contains("deleted files"), "{undo}");
    assert_eq!(state_of(&pc.list(), "user/Mine"), "on");
}

#[test]
fn plans_and_runs_without_startup_keep_their_old_form() {
    let pc = Pc::new();
    pc.home.local("Temp/a.tmp", 100);

    let plan = json(&pc.home.run(&["plan", "clean", "temp", "--json"]), 0);
    let plan = plan["plan"].as_str().unwrap();
    let run = json(&pc.home.run(&["apply", plan, "--json"]), 0);
    let run = run["run"].as_str().unwrap();

    // So the files of an older cclean, which have none of the new names, are read and hashed alike.
    for (kind, id) in [("plans", plan), ("runs", run)] {
        let saved = fs::read_to_string(pc.home.state().join(format!("{kind}/{id}.json"))).unwrap();
        assert!(!saved.contains("startup"), "{saved}");
        json(&pc.home.run(&["history", id, "--json"]), 0);
    }
}

#[test]
fn entries_of_the_pc_go_off_and_come_back() {
    let pc = Pc::new();
    pc.run(PC_RUN, "Theirs", r"C:\Apps\theirs.exe");
    pc.run(PC_RUN_32, "Old", r"C:\Apps\old.exe");
    let file = pc.folder("ProgramData").join("b.cmd");
    fs::write(&file, r"C:\Apps\b.exe").unwrap();
    pc.tasks(&[
        (r"\Other", task(r"C:\Apps\other.exe", true, true)),
        (r"\Tool", task(r"C:\Apps\tool.exe", true, true)),
    ]);
    let tasks = fs::read_to_string(pc.stand_in("tasks.xml")).unwrap();

    let entries = [
        ("Theirs", "pc/Theirs", Some("Run")),
        ("Old", "pc32/Old", Some("Run32")),
        ("b.cmd", "pc-folder/b.cmd", Some("StartupFolder")),
        (r"\Tool", r"task/\Tool", None),
    ];
    for (name, id, list) in entries {
        let run = pc.yes(&["startup", "off", name]);

        assert_eq!(run["state"], "done", "{run}");
        assert_eq!(run["items"].as_array().unwrap().len(), 1, "{run}");
        assert_eq!(run["items"][0]["target"], "startup-pc");
        assert_eq!(run["changed_startup"][0]["id"], id, "{run}");
        let doc = pc.list();
        for (_, other, _) in entries {
            let wanted = if other == id { "off" } else { "on" };
            assert_eq!(state_of(&doc, other), wanted, "{other} after {id}");
        }
        assert_eq!(state_of(&doc, r"task/\Other"), "on");
        if let Some(list) = list {
            let bytes = pc.switch_in("HKLM", list, name).unwrap();
            assert_eq!((bytes.len(), bytes[0] % 2), (12, 1));
            assert_eq!(pc.switch(list, name), None);
        }

        let undone = pc.yes(&["undo", run["run"].as_str().unwrap()]);

        assert_eq!(undone["state"], "done", "{undone}");
        assert_eq!(state_of(&pc.list(), id), "on");
    }
    assert!(file.exists());
    let after = fs::read_to_string(pc.stand_in("tasks.xml")).unwrap();
    let words = |text: &str| text.split_whitespace().collect::<String>();
    assert_eq!(words(&after), words(&tasks));
}

#[test]
fn a_denied_entry_fails_alone_and_only_the_other_can_be_undone() {
    let pc = Pc::new();
    pc.tasks(&[
        (r"\First", task(r"C:\Apps\a.exe", true, true)),
        (r"\Second", task(r"C:\Apps\b.exe", true, true)),
    ]);
    fs::write(pc.stand_in("tasks-denied.txt"), "\\First\n").unwrap();
    let plan = pc.plan_off(&[r"\First", r"\Second"]);

    let run = pc.yes(&["apply", &plan]);

    assert_eq!(run["state"], "partial", "{run}");
    let items = run["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{run}");
    assert_eq!(items[0]["path"], r"\First");
    assert_eq!(items[0]["result"], "failed");
    let error = items[0]["error"].as_str().unwrap();
    assert!(error.contains("Access is denied"), "{error}");
    assert_eq!(items[1]["path"], r"\Second");
    assert_eq!(items[1]["result"], "done");
    let changed = run["changed_startup"].as_array().unwrap();
    assert_eq!(changed.len(), 1, "{run}");
    assert_eq!(changed[0]["name"], r"\Second");

    pc.yes(&["undo", run["run"].as_str().unwrap()]);

    let doc = pc.list();
    assert_eq!(state_of(&doc, r"task/\First"), "on");
    assert_eq!(state_of(&doc, r"task/\Second"), "on");
}

#[test]
fn an_entry_of_the_pc_that_is_not_as_planned_stays_out_of_the_copy() {
    let pc = Pc::new();
    for name in ["Changed", "Fine", "Renamed"] {
        pc.run(PC_RUN, name, &format!(r"C:\Apps\{name}.exe"));
    }
    let plan = pc.plan_off(&["Changed", "Fine", "Renamed"]);
    pc.run(PC_RUN, "Changed", r"C:\Apps\b.exe");
    pc.edit_plan(&plan, |plan| {
        plan["items"][2]["path"] = value!("Something harmless");
    });

    let run = pc.yes(&["apply", &plan]);

    let result = |name: &str| {
        let items = run["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["path"] == name).unwrap();
        item["result"].as_str().unwrap()
    };
    assert_eq!(result("Changed"), "skipped", "{run}");
    assert_eq!(result("Fine"), "done", "{run}");
    assert_eq!(result("Something harmless"), "failed", "{run}");
    let doc = pc.list();
    assert_eq!(state_of(&doc, "pc/Changed"), "on");
    assert_eq!(state_of(&doc, "pc/Fine"), "off");
    assert_eq!(state_of(&doc, "pc/Renamed"), "on");
    assert_eq!(run["changed_startup"].as_array().unwrap().len(), 1);
}

#[test]
fn the_question_says_that_windows_asks_for_admin_rights() {
    let pc = Pc::new();
    pc.run(RUN, "Mine", r"C:\Apps\mine.exe");
    pc.run(PC_RUN, "Theirs", r"C:\Apps\theirs.exe");
    let note = "Windows asks for admin rights";

    let theirs = text(&pc.home.run(&["plan", "startup", "off", "Theirs"]));
    let mine = text(&pc.home.run(&["plan", "startup", "off", "Mine"]));

    assert!(theirs.contains(note), "{theirs}");
    assert!(!mine.contains(note), "{mine}");
}
