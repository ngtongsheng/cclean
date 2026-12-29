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

use cclean::{AppRegistry, StartupEntry, StateFolder, list_startup, test_key};
use common::{Home, json, text};
use serde_json::{Value, json as value};
use test_apps::TestApps;
use winreg::enums::{HKEY_CURRENT_USER, RegType};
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
    let windows = pc.home.dir.path().join("Windows").join("System32");
    let inside = windows.join("guard.exe").display().to_string();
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
