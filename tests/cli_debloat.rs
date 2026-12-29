//! `debloat`: the list of Windows settings that can go off and of Store apps that can be removed, and
//! doing that after a yes.
#![cfg(windows)]

#[allow(dead_code)]
mod common;

#[allow(dead_code)]
#[path = "common/apps.rs"]
mod test_apps;

#[path = "common/roots.rs"]
mod shared_roots;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cclean::{
    Consent, Hive, OldValue, Place, ProtectedPaths, RunState, SETTINGS, STORE_APPS, StateFolder,
    TICKET_VARIABLE, Value, Workplace, apply, make_ticket, plan_hash, read_plan, test_key,
};
use common::{Home, asked, expect, json, text};
use serde_json::{Value as Json, json as value};
use test_apps::TestApps;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS, REG_OPTION_VOLATILE};

const ADVERTISING: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo";

/// The path of `value` in the registry of the test home.
fn key_of(home: &Home, value: &Value) -> String {
    let hive = match value.hive {
        Hive::User => "HKCU",
        Hive::Machine => "HKLM",
    };
    let test = test_key(&fs::canonicalize(home.dir.path()).unwrap());
    format!(r"{test}\{hive}\{}", value.key)
}

fn set<T: winreg::types::ToRegValue>(home: &Home, value: &Value, data: &T) {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(key_of(home, value))
        .unwrap();
    key.set_value(value.name, data).unwrap();
}

/// The numbers of a setting as they are now, `None` for a missing value.
fn numbers(home: &Home, id: &str) -> Vec<Option<u32>> {
    let number = |value: &Value| {
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(key_of(home, value));
        key.and_then(|key| key.get_value(value.name)).ok()
    };
    values(id).iter().map(number).collect()
}

/// Makes this key of the test home one that is gone after a restart. Windows refuses to make a
/// lasting key below such a key, so cclean cannot write there.
fn refuse_new_keys_below(home: &Home, path: &str) {
    let test = test_key(&fs::canonicalize(home.dir.path()).unwrap());
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_options_flags(
            format!(r"{test}\HKCU\{path}"),
            REG_OPTION_VOLATILE,
            KEY_ALL_ACCESS,
        )
        .unwrap();
}

/// What the owner types in the yes window.
fn answers(home: &Home, typed: &str) {
    let folder = home.dir.path().join("stand-ins");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("answer.txt"), format!("{typed}\n")).unwrap();
}

/// Saves a plan that turns these settings off.
fn plan(home: &Home, ids: &[&str]) -> String {
    let args = [&["plan", "debloat", "--json"], ids].concat();
    let plan = json(&home.run(&args), 0);
    plan["plan"].as_str().unwrap().to_owned()
}

/// Changes the file of a saved plan.
fn edit_plan(home: &Home, plan: &str, change: impl Fn(&mut Json)) {
    let path = home.state().join("plans").join(format!("{plan}.json"));
    let mut saved: Json = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut saved);
    fs::write(&path, saved.to_string()).unwrap();
}

/// Applies the plan, which the owner answers with yes. Returns its run.
fn yes(home: &Home, plan: &str) -> Json {
    answers(home, "yes");
    asked(&home.run(&["apply", plan, "--json"]), 3);
    let question = json(&home.run(&["history", plan, "--json"]), 0);
    let run = question["run"].as_str().unwrap();
    json(&home.run(&["history", run, "--json"]), 0)
}

fn usage_error(home: &Home, args: &[&str]) -> String {
    let doc = json(&home.run(&[args, &["--json"]].concat()), 2);
    doc["error"]["message"].as_str().unwrap().to_owned()
}

fn values(id: &str) -> &'static [Value] {
    SETTINGS.iter().find(|s| s.id == id).unwrap().values
}

fn state(doc: &Json, id: &str) -> String {
    let items = doc["items"].as_array().unwrap();
    let item = items.iter().find(|item| item["id"] == id).unwrap();
    item["state"].as_str().unwrap().to_owned()
}

fn debloat(home: &Home) -> Json {
    json(&home.run(&["debloat", "--json"]), 0)
}

const PHONE: &str = "Microsoft.YourPhone_1.26112.114.0_x64__8wekyb3d8bbwe";
const MAPS: &str = "Microsoft.WindowsMaps_5.2_x64__8wekyb3d8bbwe";
/// Installed, but not on the list.
const CALCULATOR: &str = "Microsoft.WindowsCalculator_11.0_x64__8wekyb3d8bbwe";

fn stand_in(home: &Home, name: &str) -> PathBuf {
    home.dir.path().join("stand-ins").join(name)
}

/// The Store packages of the test home, one in each line.
fn install(home: &Home, lines: &[&str]) {
    fs::create_dir_all(home.dir.path().join("stand-ins")).unwrap();
    fs::write(stand_in(home, "store-apps.txt"), lines.join("\n")).unwrap();
}

fn installed(home: &Home) -> Vec<String> {
    let text = fs::read_to_string(stand_in(home, "store-apps.txt")).unwrap();
    text.lines().map(str::to_owned).collect()
}

/// The commands that would have run.
fn started(home: &Home) -> String {
    fs::read_to_string(stand_in(home, "started.txt")).unwrap_or_default()
}

/// The ids of the Store apps with this state.
fn store_apps(doc: &Json, state: &str) -> Vec<String> {
    let items = doc["items"].as_array().unwrap().iter();
    items
        .filter(|item| item["kind"] == "store_app" && item["state"] == state)
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn with_all_values_missing_every_setting_is_on() {
    let home = Home::new();
    let _key = TestApps::new(&home);

    let doc = debloat(&home);

    let items = doc["items"].as_array().unwrap();
    let (settings, apps) = items.split_at(SETTINGS.len());
    assert!(settings.iter().all(|item| item["state"] == "on"), "{doc}");
    assert_eq!(apps.len(), STORE_APPS.len());
    assert!(apps.iter().all(|item| item["state"] == "off"), "{doc}");
    assert_eq!(doc["unreadable"], 0);
    assert_eq!(
        items[0],
        serde_json::json!({
            "id": "advertising-id",
            "kind": "setting",
            "title": SETTINGS[0].title,
            "why": SETTINGS[0].why,
            "state": "on",
            "admin": false,
            "undo": true,
        })
    );
}

#[test]
fn a_setting_is_off_only_when_all_its_values_are() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let suggested = values("suggested-apps");
    set(&home, &suggested[0], &0_u32);

    assert_eq!(state(&debloat(&home), "suggested-apps"), "on");

    for value in suggested {
        set(&home, value, &value.off);
    }
    for value in values("typing-data") {
        set(&home, value, &value.off);
    }
    let doc = debloat(&home);
    assert_eq!(state(&doc, "suggested-apps"), "off");
    assert_eq!(state(&doc, "typing-data"), "off");
}

#[test]
fn a_stricter_diagnostic_value_is_off_already() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let value = &values("diagnostic-data")[0];

    for (data, wanted) in [(0_u32, "off"), (1, "off"), (3, "on")] {
        set(&home, value, &data);
        assert_eq!(state(&debloat(&home), "diagnostic-data"), wanted, "{data}");
    }
}

#[test]
fn a_text_where_a_number_belongs_is_not_off() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("advertising-id")[0], &"0");

    let doc = debloat(&home);

    assert_eq!(state(&doc, "advertising-id"), "on");
    assert_eq!(doc["unreadable"], 0);
}

#[test]
fn text_shows_what_is_on_and_names_what_is_off() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    for value in values("recall") {
        set(&home, value, &value.off);
    }

    let output = home.run(&["debloat"]);

    expect(&output, 0);
    let said = text(&output);
    for words in [
        "Ads and tips",
        "Tracking",
        "AI and search",
        "  web-search: ",
    ] {
        assert!(said.contains(words), "{words}: {said}");
    }
    assert!(said.contains("Off already: recall."), "{said}");
    assert!(!said.contains("  recall: "), "{said}");
}

#[test]
fn a_moved_state_folder_has_no_settings() {
    let home = Home::new();

    let mut command = home.command(&["debloat", "--json"]);
    // Inside the fake profile, so it only moves the state.
    let output = command
        .env("CCLEAN_HOME", &home.user_profile)
        .output()
        .unwrap();

    assert_eq!(
        json(&output, 0),
        serde_json::json!({"items": [], "unreadable": 0})
    );
}

#[test]
fn check_and_clean_never_take_a_setting_or_a_store_app() {
    let home = Home::new();

    for args in [
        &["clean", "recall"][..],
        &["check", "recall"],
        &["plan", "clean", "recall"],
        &["clean", "temp", "advertising-id"],
        &["clean", "phone-link"],
        &["check", "phone-link"],
        &["plan", "clean", "temp", "cortana"],
    ] {
        let mut args = args.to_vec();
        args.push("--json");
        let doc = json(&home.run(&args), 2);
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("cclean debloat"), "{message}");
    }

    let check = json(&home.run(&["check", "--json"]), 0).to_string();
    let list = json(&home.run(&["list", "--json"]), 0).to_string();
    let ids = SETTINGS.iter().map(|setting| setting.id);
    for id in ids.chain(STORE_APPS.iter().map(|app| app.id)) {
        let id = format!("\"{id}\"");
        assert!(!check.contains(&id), "{id}");
        assert!(list.contains(&id), "{id}");
    }
}

#[test]
fn naming_a_setting_asks_and_changes_nothing() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("advertising-id")[0], &1_u32);

    let args = ["debloat", "advertising-id", "advertising-id", "--json"];
    let doc = asked(&home.run(&args), 3);

    assert_eq!(
        doc["asked"]["items"],
        value!([{
            "target": "advertising-id",
            "path": "Advertising id for apps",
            "bytes": 0,
            "approval": "ask",
            "reason": "It changes a setting of Windows.",
            "change": [{"key": ADVERTISING, "name": "Enabled", "from": 1, "to": 0}],
        }])
    );
    assert_eq!(numbers(&home, "advertising-id"), [Some(1)]);
    let history = json(&home.run(&["history", "--json"]), 0);
    assert_eq!(history["runs"], value!([]));
}

#[test]
fn after_yes_the_values_are_off_and_the_run_has_the_old_ones() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let [first, second, _] = values("typing-data") else {
        panic!("typing-data has three values");
    };
    set(&home, first, &"1");
    set(&home, second, &1_u32);

    let run = yes(&home, &plan(&home, &["typing-data"]));

    assert_eq!(run["state"], "done");
    assert_eq!(run["freed_bytes"], 0);
    assert_eq!(run["items"][0]["result"], "done", "{run}");
    let personalization = r"HKCU\Software\Microsoft\InputPersonalization";
    // The second one was off already.
    assert_eq!(
        run["changed_settings"],
        value!([{"target": "typing-data", "values": [
            {
                "key": r"HKCU\Software\Microsoft\Input\TIPC",
                "name": "Enabled",
                "from": {"type": 1, "data": [49, 0, 0, 0]},
                "to": 0,
            },
            {
                "key": personalization,
                "name": "RestrictImplicitInkCollection",
                "from": null,
                "to": 1,
            },
        ]}])
    );
    assert_eq!(numbers(&home, "typing-data"), [Some(0), Some(1), Some(1)]);
    assert_eq!(state(&debloat(&home), "typing-data"), "off");
}

#[test]
fn the_old_values_are_saved_before_the_first_one_is_written() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let plan = plan(&home, &["suggested-apps"]);
    let place = Place::TestHome(fs::canonicalize(home.dir.path()).unwrap());
    let mut roots = shared_roots::roots(home.local_appdata.clone(), home.user_profile.clone());
    roots.locate_folders(&place);
    let state = StateFolder::new(home.dir.path());
    let shown = plan_hash(&read_plan(&state, &plan).unwrap()).unwrap();
    let mut seen_before = false;

    apply(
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
        |run| {
            if run.items.is_empty()
                && let [saved] = run.changed_settings.as_slice()
            {
                assert_eq!(saved.values.len(), 3);
                assert!(saved.values.iter().all(|v| v.from == OldValue::Missing));
                assert_eq!(numbers(&home, "suggested-apps"), [None; 3]);
                seen_before = true;
            }
        },
    )
    .unwrap();

    assert!(seen_before);
    assert_eq!(numbers(&home, "suggested-apps"), [Some(0); 3]);
}

#[test]
fn after_no_nothing_is_changed() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    answers(&home, "no");

    let doc = asked(&home.run(&["debloat", "suggested-apps", "--json"]), 3);

    let plan = doc["asked"]["plan"].as_str().unwrap();
    let question = json(&home.run(&["history", plan, "--json"]), 0);
    assert_eq!(question["state"], "no");
    assert_eq!(numbers(&home, "suggested-apps"), [None; 3]);
}

#[test]
fn a_setting_that_changed_after_the_plan_is_left_as_it_is() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let plan = plan(&home, &["suggested-apps"]);
    set(&home, &values("suggested-apps")[2], &1_u32);

    let run = yes(&home, &plan);

    assert_eq!(run["items"][0]["result"], "skipped", "{run}");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert!(error.contains("changed"), "{error}");
    assert_eq!(run["changed_settings"], Json::Null);
    assert_eq!(numbers(&home, "suggested-apps"), [None, None, Some(1)]);
}

#[test]
fn a_plan_file_that_says_free_still_asks() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let plan = plan(&home, &["advertising-id"]);
    edit_plan(&home, &plan, |saved| {
        saved["items"][0]["approval"] = "free".into();
        saved["items"][0]["reason"] = Json::Null;
    });

    asked(&home.run(&["apply", &plan, "--json"]), 3);

    assert_eq!(numbers(&home, "advertising-id"), [None]);
}

#[test]
fn a_plan_file_cannot_name_another_key_or_value() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let edits: [(&str, Json); 4] = [
        ("key", r"HKCU\Software\Microsoft\Siuf\Rules".into()),
        ("name", "Other".into()),
        ("to", 7.into()),
        ("from", 5.into()),
    ];
    for (field, wrong) in edits {
        let plan = plan(&home, &["advertising-id"]);
        edit_plan(&home, &plan, |saved| {
            saved["items"][0]["change"][0][field] = wrong.clone();
        });

        let run = yes(&home, &plan);

        assert_eq!(run["items"][0]["result"], "skipped", "{field}: {run}");
        assert_eq!(numbers(&home, "advertising-id"), [None], "{field}");
        assert_eq!(numbers(&home, "feedback-questions"), [None; 2], "{field}");
    }
}

#[test]
fn a_write_that_fails_is_told_and_the_old_values_are_saved() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("advertising-id")[0], &1_u32);
    refuse_new_keys_below(&home, r"Software\Microsoft\Siuf");

    let run = yes(
        &home,
        &plan(&home, &["advertising-id", "feedback-questions"]),
    );

    assert_eq!(run["state"], "partial", "{run}");
    assert_eq!(run["items"][0]["result"], "done");
    assert_eq!(run["items"][1]["result"], "failed");
    let error = run["items"][1]["error"].as_str().unwrap();
    assert!(error.contains("could not be written"), "{error}");
    // Nothing of it was written, so there is nothing to undo.
    let saved = run["changed_settings"].as_array().unwrap();
    assert_eq!(saved.len(), 1, "{run}");
    assert_eq!(saved[0]["target"], "advertising-id");
    assert_eq!(numbers(&home, "advertising-id"), [Some(0)]);

    let run = yes(&home, &plan(&home, &["feedback-questions"]));
    assert_eq!(run["state"], "failed", "{run}");
}

#[test]
fn a_setting_that_is_written_in_part_makes_the_run_partial() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    // The first value fits in this key, the other two need a new one next to it.
    let advanced = values("start-suggestions")[0].key;
    refuse_new_keys_below(&home, advanced);

    let run = yes(&home, &plan(&home, &["start-suggestions"]));

    assert_eq!(run["state"], "partial", "{run}");
    assert_eq!(run["items"][0]["result"], "failed");
    let old = run["changed_settings"][0]["values"].as_array().unwrap();
    assert_eq!(old.len(), 3);
    assert_eq!(numbers(&home, "start-suggestions"), [Some(0), None, None]);
}

#[test]
fn a_setting_that_is_off_gives_no_item() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("advertising-id")[0], &0_u32);
    set(&home, &values("recall")[0], &1_u32);

    let run = json(
        &home.run(&["debloat", "advertising-id", "recall", "--json"]),
        0,
    );
    assert_eq!(run["state"], "done");
    assert_eq!(run["items"], value!([]));
    for args in [
        &["debloat", "advertising-id"][..],
        &["plan", "debloat", "advertising-id"],
    ] {
        let output = home.run(args);
        expect(&output, 0);
        let said = text(&output);
        assert!(said.contains("Off already: advertising-id."), "{said}");
    }

    let args = [
        "plan",
        "debloat",
        "advertising-id",
        "explorer-ads",
        "--json",
    ];
    let plan = json(&home.run(&args), 0);
    let items = plan["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["target"], "explorer-ads");
}

#[test]
fn an_unknown_setting_is_a_usage_error() {
    let home = Home::new();
    let _key = TestApps::new(&home);

    for args in [
        &["debloat", "advertising"][..],
        &["plan", "debloat", "advertising"],
    ] {
        let message = usage_error(&home, args);
        assert!(message.contains("\"advertising-id\""), "{message}");
    }
}

#[test]
fn a_user_setting_renamed_to_an_admin_one_in_the_plan_file_changes_nothing() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let plan = plan(&home, &["advertising-id"]);
    edit_plan(&home, &plan, |saved| {
        saved["items"][0]["target"] = "recall".into();
    });

    let run = yes(&home, &plan);

    assert_eq!(run["items"][0]["target"], "recall");
    assert_eq!(run["items"][0]["result"], "skipped", "{run}");
    assert_eq!(run["changed_settings"], Json::Null);
    assert_eq!(numbers(&home, "recall"), [None]);
    assert_eq!(numbers(&home, "advertising-id"), [None]);
}

#[test]
fn user_and_admin_settings_go_off_after_one_yes() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("diagnostic-data")[0], &3_u32);
    set(&home, &values("web-search")[0], &0_u32);

    let ids = ["recall", "advertising-id", "web-search", "diagnostic-data"];
    let run = yes(&home, &plan(&home, &ids));

    assert_eq!(run["state"], "done", "{run}");
    // The admin settings go last.
    let done = ["advertising-id", "recall", "web-search", "diagnostic-data"];
    let items = run["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    for (item, id) in items.iter().zip(done) {
        assert_eq!(item["target"], id);
        assert_eq!(item["result"], "done", "{run}");
        assert_eq!(item["error"], Json::Null);
    }
    let old: Vec<(&Json, &Json)> = run["changed_settings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|saved| (&saved["target"], &saved["values"][0]["from"]))
        .collect();
    let (null, zero, three) = (Json::Null, value!(0), value!(3));
    let names = done.map(Json::from);
    assert_eq!(
        old,
        [
            (&names[0], &null),
            (&names[1], &null),
            (&names[2], &zero),
            (&names[3], &three)
        ]
    );
    for (id, off) in [
        ("advertising-id", 0),
        ("recall", 1),
        ("web-search", 1),
        ("diagnostic-data", 1),
    ] {
        assert_eq!(numbers(&home, id), [Some(off)], "{id}");
    }
}

#[test]
fn stricter_diagnostic_data_is_no_item() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("diagnostic-data")[0], &0_u32);

    let args = ["plan", "debloat", "diagnostic-data", "recall", "--json"];
    let plan = json(&home.run(&args), 0);
    let items = plan["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["target"], "recall");

    let run = yes(&home, plan["plan"].as_str().unwrap());
    assert_eq!(run["state"], "done", "{run}");
    assert_eq!(numbers(&home, "diagnostic-data"), [Some(0)]);
}

#[test]
fn an_admin_value_that_could_not_be_put_back_fails_and_stays() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let recall = &values("recall")[0];
    set(&home, &values("diagnostic-data")[0], &7_u32);
    set(&home, recall, &"0");

    let run = yes(&home, &plan(&home, &["diagnostic-data", "recall"]));

    assert_eq!(run["state"], "failed", "{run}");
    for item in run["items"].as_array().unwrap() {
        assert_eq!(item["result"], "failed", "{run}");
        let error = item["error"].as_str().unwrap();
        assert!(error.contains("could not put back"), "{error}");
    }
    assert_eq!(run["changed_settings"], Json::Null);
    assert_eq!(numbers(&home, "diagnostic-data"), [Some(7)]);
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(key_of(&home, recall));
    let kept: String = key.unwrap().get_value(recall.name).unwrap();
    assert_eq!(kept, "0");
}

#[test]
fn an_admin_setting_that_fails_and_changes_nothing_is_not_undone() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("recall")[0], &0_u32);
    let plan = plan(&home, &["recall", "web-search"]);
    answers(&home, "yes");
    fs::write(home.dir.path().join("stand-ins/recall.txt"), "Declined.").unwrap();

    let run = yes(&home, &plan);

    assert_eq!(run["state"], "partial", "{run}");
    assert_eq!(run["items"][0]["result"], "failed");
    assert_eq!(run["items"][0]["error"], "Declined.");
    assert_eq!(run["items"][1]["result"], "done");
    let saved = run["changed_settings"].as_array().unwrap();
    assert_eq!(saved.len(), 1, "{run}");
    assert_eq!(saved[0]["target"], "web-search");
    assert_eq!(numbers(&home, "recall"), [Some(0)]);
    assert_eq!(numbers(&home, "web-search"), [Some(1)]);

    // Someone else turns it off, and the undo of the run leaves that alone.
    set(&home, &values("recall")[0], &1_u32);
    let undo = json(
        &home.run(&["plan", "undo", run["run"].as_str().unwrap(), "--json"]),
        0,
    );
    let items = undo["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{undo}");
    assert_eq!(items[0]["target"], "web-search");
}

#[test]
fn an_admin_setting_that_changed_after_the_plan_is_left_out() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let plan = plan(&home, &["recall", "web-search"]);
    set(&home, &values("recall")[0], &0_u32);

    let run = yes(&home, &plan);

    assert_eq!(run["state"], "done", "{run}");
    assert_eq!(run["items"][0]["target"], "recall");
    assert_eq!(run["items"][0]["result"], "skipped");
    assert_eq!(run["items"][1]["result"], "done");
    let saved = run["changed_settings"].as_array().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["target"], "web-search");
    assert_eq!(numbers(&home, "recall"), [Some(0)]);
    assert_eq!(numbers(&home, "web-search"), [Some(1)]);
}

/// The old values are in the run before the copy is started, and go when it did nothing.
#[test]
fn without_admin_rights_nothing_changes_and_nothing_stays_saved() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let plan = plan(&home, &["recall"]);
    let place = Place::TestHome(fs::canonicalize(home.dir.path()).unwrap());
    let mut roots = shared_roots::roots(home.local_appdata.clone(), home.user_profile.clone());
    roots.locate_folders(&place);
    let state = StateFolder::new(home.dir.path());
    let shown = plan_hash(&read_plan(&state, &plan).unwrap()).unwrap();
    let mut saved_first = false;

    let run = apply(
        &state,
        Workplace {
            roots: &roots,
            protected: &ProtectedPaths::from_roots(&roots, &[]),
            place: &place,
            program: &home.dir.path().join("gone.exe"),
        },
        &plan,
        Consent::Person(shown),
        SystemTime::now(),
        |run| saved_first |= run.items.is_empty() && run.changed_settings.len() == 1,
    )
    .unwrap();

    assert!(saved_first);
    assert_eq!(run.state, RunState::Failed);
    assert_eq!(run.items.len(), 1);
    let error = run.items[0].error.as_deref().unwrap();
    assert!(error.contains("no admin rights"), "{error}");
    assert!(run.changed_settings.is_empty());
    assert_eq!(numbers(&home, "recall"), [None]);
}

#[test]
fn a_moved_state_folder_turns_nothing_off() {
    let home = Home::new();
    let _key = TestApps::new(&home);

    let output = home
        .command(&["debloat", "advertising-id", "--json"])
        .env("CCLEAN_HOME", &home.user_profile)
        .output()
        .unwrap();

    let doc = json(&output, 1);
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("moved state folder"), "{message}");

    let output = home
        .command(&["debloat", "phone-link", "--json"])
        .env("CCLEAN_HOME", &home.user_profile)
        .output()
        .unwrap();
    let doc = json(&output, 1);
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains("moved state folder"), "{message}");
}

#[test]
fn text_names_the_setting_and_with_paths_its_values() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    set(&home, &values("advertising-id")[0], &1_u32);
    let setting = SETTINGS.iter().find(|s| s.id == "advertising-id").unwrap();
    let change = format!(r"{ADVERTISING}\Enabled: 1 -> 0");
    // The window breaks long lines.
    let flat = |said: &str| said.split_whitespace().collect::<Vec<_>>().join(" ");
    let show = |args: &[&str]| {
        let output = home.run(args);
        expect(&output, 0);
        flat(&text(&output))
    };
    let check = |said: &str, with_values: bool| {
        assert!(said.contains(setting.title), "{said}");
        assert!(said.contains(setting.why), "{said}");
        assert_eq!(said.contains(&change), with_values, "{said}");
        for word in ["Freed", " 0 B", "takes space", "delete"] {
            assert!(!said.contains(word), "{word}: {said}");
        }
    };

    check(&show(&["plan", "debloat", "advertising-id"]), false);
    check(
        &show(&["plan", "debloat", "advertising-id", "--paths"]),
        true,
    );

    let window = |plan: &str, options: &[&str], typed: &str| {
        let state = StateFolder::new(home.dir.path());
        let ticket = make_ticket(&state, plan, SystemTime::now()).unwrap();
        let input = home.dir.path().join("typed.txt");
        fs::write(&input, typed).unwrap();
        let output = home
            .command(&[&["ask", plan], options].concat())
            .env(TICKET_VARIABLE, ticket.plain())
            .stdin(fs::File::open(input).unwrap())
            .output()
            .unwrap();
        expect(&output, 0);
        flat(&text(&output))
    };
    let said = window("p1", &[], "no\n");
    assert!(said.contains("may it turn this off?"), "{said}");
    check(&said, false);
    check(&window("p2", &["--paths"], "yes\n"), true);

    check(&show(&["history", "r1"]), false);
    check(&show(&["history", "r1", "--paths"]), true);
    let list = show(&["history"]);
    assert!(list.contains("r1 done plan p2"), "{list}");
}

#[test]
fn files_from_before_the_settings_are_still_read() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let temp = home.local("Temp/a.tmp", 100);
    let run = value!({"version": 1, "run": "r1", "plan": "p1", "state": "done",
    "started_at_ms": 1, "ended_at_ms": 2, "freed_bytes": 5, "items": [
        {"target": "temp", "path": "a", "result": "done", "freed_bytes": 5, "error": null}
    ]});
    // Rounded up: a file that is newer than its plan is left alone.
    let made = 1 + SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let plan = value!({"version": 1, "plan": "p1", "made_at_ms": made, "used_by": null, "items": [
        {"target": "temp", "path": temp.parent().unwrap(), "bytes": 100, "approval": "free", "reason": null}
    ]});
    for (folder, name, doc) in [("runs", "r1.json", &run), ("plans", "p1.json", &plan)] {
        let folder = home.state().join(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(name), doc.to_string()).unwrap();
    }

    let old = json(&home.run(&["history", "r1", "--json"]), 0);
    assert_eq!(old["freed_bytes"], 5);
    let run = json(&home.run(&["apply", "p1", "--json"]), 0);
    assert_eq!(run["freed_bytes"], 100, "{run}");
}

#[test]
fn installed_store_apps_of_the_list_are_on() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    install(
        &home,
        &[
            &PHONE.to_uppercase(),
            MAPS,
            CALCULATOR,
            // These only start like one of the list, or have another publisher.
            "Microsoft.CopilotPlus_1.0_x64__8wekyb3d8bbwe",
            "Microsoft.GetHelp_1.0_x64__abcdefghjkmnp",
        ],
    );

    let doc = debloat(&home);

    assert_eq!(store_apps(&doc, "on"), ["phone-link", "maps"]);
    assert_eq!(store_apps(&doc, "off").len(), STORE_APPS.len() - 2);
    assert!(!doc.to_string().contains("Calculator"), "{doc}");
    let entry = |id: &str| {
        let items = doc["items"].as_array().unwrap();
        items.iter().find(|item| item["id"] == id).unwrap().clone()
    };
    let app = STORE_APPS
        .iter()
        .find(|app| app.id == "phone-link")
        .unwrap();
    assert_eq!(
        entry("phone-link"),
        value!({
            "id": "phone-link",
            "kind": "store_app",
            "title": app.title,
            "why": app.why,
            "state": "on",
            "admin": false,
            "undo": true,
        })
    );
    assert_eq!(entry("maps")["undo"], false);

    let output = home.run(&["debloat"]);
    expect(&output, 0);
    let said = text(&output);
    assert!(said.contains("  phone-link: Phone Link"), "{said}");
    assert!(said.contains("can bring it back"), "{said}");
    assert!(!said.contains("teams"), "{said}");
    assert!(!said.to_lowercase().contains("entertainment"), "{said}");
}

#[test]
fn settings_are_listed_when_the_store_apps_cannot_be_read() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    // A folder cannot be read as a file.
    fs::create_dir_all(stand_in(&home, "store-apps.txt")).unwrap();

    let doc = debloat(&home);
    assert_eq!(doc["items"].as_array().unwrap().len(), SETTINGS.len());
    assert_eq!(doc["unreadable"], 1);

    let said = text(&home.run(&["debloat"]));
    assert!(said.contains("Store apps could not be read"), "{said}");
    json(&home.run(&["debloat", "phone-link", "--json"]), 1);
}

#[test]
fn a_store_app_goes_after_yes_and_is_in_the_run() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    install(&home, &[CALCULATOR, PHONE]);

    let args = ["debloat", "phone-link", "phone-link", "teams", "--json"];
    let doc = asked(&home.run(&args), 3);
    let app = STORE_APPS
        .iter()
        .find(|app| app.id == "phone-link")
        .unwrap();
    assert!(app.asks().contains("`undo`"));
    assert_eq!(
        doc["asked"]["items"],
        value!([{
            "target": "phone-link",
            "path": "Phone Link",
            "bytes": 0,
            "approval": "ask",
            "reason": app.asks(),
            "package": PHONE,
        }])
    );
    assert_eq!(installed(&home), [CALCULATOR, PHONE]);
    assert_eq!(started(&home), "");

    let run = yes(&home, &plan(&home, &["phone-link"]));

    assert_eq!(run["state"], "done", "{run}");
    assert_eq!(run["items"][0]["result"], "done");
    assert_eq!(
        run["removed_store_apps"],
        value!([{
            "target": "phone-link",
            "family": "Microsoft.YourPhone_8wekyb3d8bbwe",
            "package": PHONE,
        }])
    );
    assert_eq!(installed(&home), [CALCULATOR]);
    assert_eq!(
        started(&home).trim_end(),
        format!("Remove-AppxPackage -Package {PHONE}")
    );
    assert!(store_apps(&debloat(&home), "on").is_empty());

    let said = text(&home.run(&["debloat", "phone-link"]));
    assert!(said.contains("Not installed: phone-link."), "{said}");
}

#[test]
fn the_app_is_saved_in_the_run_before_it_goes() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    install(&home, &[PHONE]);
    let plan = plan(&home, &["phone-link"]);
    let place = Place::TestHome(fs::canonicalize(home.dir.path()).unwrap());
    let mut roots = shared_roots::roots(home.local_appdata.clone(), home.user_profile.clone());
    roots.locate_folders(&place);
    let state = StateFolder::new(home.dir.path());
    let shown = plan_hash(&read_plan(&state, &plan).unwrap()).unwrap();
    let mut saved_first = false;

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
        |run| {
            saved_first |= run.items.is_empty()
                && run.removed_store_apps.len() == 1
                && installed(&home) == [PHONE];
        },
    )
    .unwrap();

    assert!(saved_first);
    assert_eq!(run.state, RunState::Done);
    assert!(installed(&home).is_empty());
}

#[test]
fn a_store_app_that_stays_is_failed() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    let stays = format!("{PHONE}=stays");
    install(&home, &[&stays, MAPS]);

    let run = yes(&home, &plan(&home, &["phone-link", "maps"]));

    assert_eq!(run["state"], "partial", "{run}");
    assert_eq!(run["items"][0]["result"], "failed");
    let error = run["items"][0]["error"].as_str().unwrap();
    assert_eq!(error, "Windows cannot remove the app.");
    assert_eq!(run["items"][1]["result"], "done");
    assert_eq!(installed(&home), [stays]);
}

#[test]
fn a_store_app_that_changed_after_the_plan_is_left() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    install(&home, &[PHONE, MAPS]);
    let plan = plan(&home, &["phone-link", "maps"]);
    let updated = PHONE.replace("1.26112", "1.26120");
    install(&home, &[&updated]);

    let run = yes(&home, &plan);

    for (item, word) in run["items"]
        .as_array()
        .unwrap()
        .iter()
        .zip(["changed", "not installed"])
    {
        assert_eq!(item["result"], "skipped", "{run}");
        let error = item["error"].as_str().unwrap();
        assert!(error.contains(word), "{error}");
    }
    assert_eq!(run["removed_store_apps"], Json::Null);
    assert_eq!(installed(&home), [updated]);
    assert_eq!(started(&home), "");
}

#[test]
fn an_edited_plan_removes_no_package_that_is_not_on_the_list() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    install(&home, &[PHONE, CALCULATOR]);
    let edits: [&[(&str, &str)]; 3] = [
        &[("package", CALCULATOR)],
        &[("target", "calculator"), ("package", CALCULATOR)],
        &[("target", "teams"), ("package", CALCULATOR)],
    ];
    for edit in edits {
        let plan = plan(&home, &["phone-link"]);
        edit_plan(&home, &plan, |saved| {
            for (field, wrong) in edit {
                saved["items"][0][field] = (*wrong).into();
            }
            // It asks all the same.
            saved["items"][0]["approval"] = "free".into();
            saved["items"][0]["reason"] = Json::Null;
        });

        let run = if edit[0].1 == "calculator" {
            // No target of cclean, so there is nothing to ask about.
            json(&home.run(&["apply", &plan, "--json"]), 0)
        } else {
            yes(&home, &plan)
        };
        assert_eq!(run["items"][0]["result"], "skipped", "{run}");
        assert_eq!(installed(&home), [PHONE, CALCULATOR]);
        assert_eq!(started(&home), "");
    }
}

#[test]
fn an_id_that_is_not_on_the_list_is_told_without_other_names() {
    let home = Home::new();
    let _key = TestApps::new(&home);

    for id in ["xbox", "solitaire", "spotify"] {
        for args in [&["debloat", id][..], &["plan", "debloat", id]] {
            let message = usage_error(&home, args);
            assert!(message.contains("Windows Settings"), "{message}");
            let others = message.replacen(id, "", 1).to_lowercase();
            for name in [
                "xbox",
                "solitaire",
                "spotify",
                "game",
                "zune",
                "entertainment",
            ] {
                assert!(!others.contains(name), "{message}");
            }
        }
    }
}

#[test]
fn text_names_the_store_app_and_what_is_lost() {
    let home = Home::new();
    let _key = TestApps::new(&home);
    install(&home, &[PHONE, MAPS]);
    let flat = |said: &str| said.split_whitespace().collect::<Vec<_>>().join(" ");
    let show = |args: &[&str]| {
        let output = home.run(args);
        expect(&output, 0);
        flat(&text(&output))
    };
    let ask = |plan: &str| {
        let state = StateFolder::new(home.dir.path());
        let ticket = make_ticket(&state, plan, SystemTime::now()).unwrap();
        let input = home.dir.path().join("typed.txt");
        fs::write(&input, "yes\n").unwrap();
        let output = home
            .command(&["ask", plan])
            .env(TICKET_VARIABLE, ticket.plain())
            .stdin(fs::File::open(input).unwrap())
            .output()
            .unwrap();
        expect(&output, 0);
        flat(&text(&output))
    };

    let said = show(&["plan", "debloat", "phone-link", "maps"]);
    assert!(said.contains("Remove: Phone Link"), "{said}");
    assert!(!said.contains(PHONE), "{said}");
    let said = show(&["plan", "debloat", "phone-link", "--paths"]);
    assert!(said.contains(PHONE), "{said}");
    show(&["plan", "debloat", "phone-link", "advertising-id"]);

    let said = ask("p1");
    for words in [
        "may it remove this?",
        "only on this PC is deleted",
        "from the Store",
        "Cannot be brought back: Windows Maps.",
        "Total: 2 Store apps.",
        "Removed: Phone Link",
    ] {
        assert!(said.contains(words), "{words}: {said}");
    }
    for word in ["Freed", " 0 B", "takes space"] {
        assert!(!said.contains(word), "{word}: {said}");
    }
    let said = ask("p3");
    for words in [
        "may it do this?",
        "Total: 2 items.",
        "Turned off: Advertising id",
        "Left: Phone Link: It is not installed any more.",
    ] {
        assert!(said.contains(words), "{words}: {said}");
    }
}
