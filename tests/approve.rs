//! Who can say yes to what: the plan that was shown, tickets, declined plans and test homes.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use cclean::{
    ApplyError, Approval, Consent, Item, ModelUse, Place, Plan, PlannedApp, ProtectedPaths,
    QuestionState, Roots, Run, StateError, StateFolder, Ticket, Workplace, apply, decline,
    find_items, history, make_ticket, plan_hash, question_state, read_plan, save_plan, take_ticket,
    waiting_plans,
};
use serde_json::{Value, json};
use shared_roots::roots;
use tempfile::TempDir;

#[path = "common/roots.rs"]
mod shared_roots;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

struct Home {
    _dir: TempDir,
    roots: Roots,
    state: StateFolder,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots {
            processes: || Ok(Vec::new()),
            ..roots(dir.path().join("Local"), dir.path().join("Profile"))
        };
        let state = StateFolder::new(dir.path());
        Self {
            _dir: dir,
            roots,
            state,
        }
    }

    /// A model cache that needs a yes. Returns its one file.
    fn torch(&self) -> PathBuf {
        write_file(&self.roots.user_profile.join(".cache/torch/model.pt"))
    }

    fn plan(&self, ids: &[&str]) -> Plan {
        let made = SystemTime::now();
        let items = find_items(&self.roots, ids, made, |_| {}).items;
        let plan = save_plan(&self.state, items, None, made).unwrap();
        // So that whatever a test does next is later on any clock.
        thread::sleep(Duration::from_millis(30));
        plan
    }

    fn apply(&self, plan: &Plan, consent: Consent) -> Result<Run, ApplyError> {
        let protected = ProtectedPaths::from_roots(&self.roots, &[]);
        let now = SystemTime::now();
        apply(
            &self.state,
            Workplace {
                roots: &self.roots,
                protected: &protected,
                place: &Place::MovedState,
                program: Path::new("cclean"),
            },
            &plan.plan,
            consent,
            now,
            |_| {},
        )
    }

    fn ticket(&self, plan: &Plan) -> Ticket {
        make_ticket(&self.state, &plan.plan, SystemTime::now()).unwrap()
    }

    fn take(&self, plan: &Plan, ticket: &Ticket) -> Option<Plan> {
        take_ticket(&self.state, &plan.plan, ticket).unwrap()
    }

    fn question(&self, plan: &Plan) -> Option<QuestionState> {
        question_state(&self.state, &plan.plan, SystemTime::now()).unwrap()
    }

    fn waiting(&self) -> Vec<String> {
        waiting_plans(&self.state, SystemTime::now())
            .unwrap()
            .into_iter()
            .map(|plan| plan.plan)
            .collect()
    }

    fn file(&self, folder: &str, plan: &Plan) -> PathBuf {
        let name = format!("{}.json", plan.plan);
        self.state.path().join(folder).join(name)
    }

    fn edit_plan(&self, plan: &Plan, change: impl FnOnce(&mut Value)) {
        let path = self.file("plans", plan);
        let mut saved = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut saved);
        fs::write(&path, saved.to_string()).unwrap();
    }
}

fn write_file(path: &Path) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, [b'x'; 10]).unwrap();
    path.to_path_buf()
}

fn yes_to(plan: &Plan) -> Consent {
    Consent::Person(plan_hash(plan).unwrap())
}

/// Every file below `folder`.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(files_in(&path));
        } else {
            files.push(path);
        }
    }
    files
}

/// The place of each single value in a JSON document.
fn leaves(value: &Value, at: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                leaves(value, &format!("{at}/{name}"), found);
            }
        }
        Value::Array(entries) => {
            assert!(!entries.is_empty(), "{at} is empty, so it is not tested");
            for (index, value) in entries.iter().enumerate() {
                leaves(value, &format!("{at}/{index}"), found);
            }
        }
        _ => found.push(at.to_owned()),
    }
}

/// No `..` here: a new field of the plan has to be filled in, and then it is tested.
fn full_plan() -> Plan {
    Plan {
        plan: "p1".to_owned(),
        made_at_ms: 1,
        used_by: Some("r1".to_owned()),
        declined: true,
        items: vec![Item {
            target: "ai-models".to_owned(),
            path: PathBuf::from("a.gguf"),
            bytes: 1,
            newest: None,
            unlisted: false,
            approval: Approval::Ask {
                reason: "a reason".to_owned(),
            },
            model: Some(ModelUse {
                active: Some(false),
                launchers: vec![PathBuf::from("start.bat")],
            }),
            autostart: None,
            change: Vec::new(),
            package: Some("Tool_1.2_x64__publisher".to_owned()),
            startup: None,
            app: Some(PlannedApp {
                id: "user/Tool".to_owned(),
                publisher: Some("Publisher".to_owned()),
                version: Some("1.2".to_owned()),
                program: "un.exe /S".to_owned(),
                uninstall: Some("un.exe".to_owned()),
                quiet_uninstall: Some("un.exe /S".to_owned()),
            }),
        }],
        repoint_to: Some(PathBuf::from("b.gguf")),
        undo_of: Some("r0".to_owned()),
    }
}

#[test]
fn every_saved_field_but_two_changes_the_hash() {
    let plan = full_plan();
    let hash = plan_hash(&plan).unwrap();
    let saved = serde_json::to_value(&plan).unwrap();
    let mut places = Vec::new();
    leaves(&saved, "", &mut places);
    assert_eq!(places.len(), 20, "{places:?}");

    for place in places {
        let mut changed = saved.clone();
        let value = changed.pointer_mut(&place).unwrap();
        *value = match &*value {
            Value::String(text) => json!(format!("{text}x")),
            Value::Number(number) => json!(number.as_u64().unwrap() + 1),
            Value::Bool(flag) => json!(!*flag),
            other => panic!("{place} is {other}, so it is not tested"),
        };
        match serde_json::from_value::<Plan>(changed) {
            Ok(changed) => {
                let same = plan_hash(&changed).unwrap() == hash;
                assert_eq!(
                    same,
                    ["/used_by", "/declined"].contains(&&*place),
                    "{place}"
                );
            }
            // The only word with a fixed set of values.
            Err(err) => assert_eq!(place, "/items/0/approval", "{err}"),
        }
    }

    let mut free = plan;
    free.items[0].approval = Approval::Free;
    assert_ne!(plan_hash(&free).unwrap(), hash);
}

#[test]
fn a_saved_plan_has_the_hash_it_had_before() {
    let home = Home::new();
    home.torch();
    let plan = home.plan(&["torch", "temp"]);

    let read = read_plan(&home.state, &plan.plan).unwrap();

    assert_eq!(plan_hash(&read).unwrap(), plan_hash(&plan).unwrap());
}

#[test]
fn a_plan_edited_after_it_was_shown_is_refused() {
    let home = Home::new();
    let model = home.torch();
    let shown = home.plan(&["torch"]);
    let other = write_file(&home.roots.user_profile.join(".cache/huggingface/other.bin"));
    home.edit_plan(&shown, |saved| {
        let mut added = saved["items"][0].clone();
        added["target"] = json!("huggingface");
        added["path"] = json!(other.parent().unwrap());
        saved["items"].as_array_mut().unwrap().push(added);
    });

    let refused = home.apply(&shown, yes_to(&shown));

    assert!(
        matches!(refused, Err(ApplyError::NotAsShown { .. })),
        "{refused:?}"
    );
    assert!(model.exists() && other.exists());
    assert!(history(&home.state).unwrap().runs.is_empty());
}

#[test]
fn a_yes_to_one_plan_is_none_to_another() {
    let home = Home::new();
    let model = home.torch();
    let shown = home.plan(&["temp"]);
    let other = home.plan(&["torch"]);

    let refused = home.apply(&other, yes_to(&shown));

    assert!(matches!(refused, Err(ApplyError::NotAsShown { .. })));
    assert!(model.exists());
    home.apply(&other, yes_to(&other)).unwrap();
    assert!(!model.exists());
}

#[test]
fn a_declined_plan_is_refused() {
    let home = Home::new();
    let model = home.torch();
    let plan = home.plan(&["torch"]);
    let old_file = fs::read_to_string(home.file("plans", &plan)).unwrap();
    assert!(!old_file.contains("declined"));
    assert!(!read_plan(&home.state, &plan.plan).unwrap().declined);

    decline(&home.state, &plan.plan).unwrap();
    decline(&home.state, &plan.plan).unwrap();

    for consent in [yes_to(&plan), Consent::FreeOnly] {
        let refused = home.apply(&plan, consent).unwrap_err();
        assert!(matches!(refused, ApplyError::Declined { .. }));
        assert!(refused.to_string().contains("make a new plan"));
    }
    let refused = make_ticket(&home.state, &plan.plan, SystemTime::now());
    assert!(matches!(refused, Err(ApplyError::Declined { .. })));
    assert!(model.exists());
}

#[test]
fn a_plan_is_not_declined_while_a_change_goes_on_or_after_it() {
    let home = Home::new();
    home.torch();
    let plan = home.plan(&["torch"]);
    let lock = File::create(home.state.path().join("change.lock")).unwrap();
    lock.lock().unwrap();
    let refused = decline(&home.state, &plan.plan);
    assert!(matches!(refused, Err(ApplyError::Busy { .. })));
    drop(lock);
    assert!(!read_plan(&home.state, &plan.plan).unwrap().declined);

    home.apply(&plan, yes_to(&plan)).unwrap();
    let refused = decline(&home.state, &plan.plan);
    assert!(matches!(refused, Err(ApplyError::AlreadyUsed { .. })));
}

#[test]
fn a_ticket_works_once_and_only_for_its_plan() {
    let home = Home::new();
    home.torch();
    let plan = home.plan(&["torch"]);
    let other = home.plan(&["torch"]);
    let without = home.plan(&["torch"]);
    let ticket = home.ticket(&plan);
    let other_ticket = home.ticket(&other);
    let saved = fs::read(home.file("tickets", &plan)).unwrap();

    let wrong = Ticket::from("0".repeat(32));
    let empty = Ticket::from(String::new());
    for wrong in [&wrong, &empty, &other_ticket] {
        assert_eq!(home.take(&plan, wrong), None);
    }
    assert_eq!(home.take(&without, &ticket), None);
    assert_eq!(fs::read(home.file("tickets", &plan)).unwrap(), saved);
    assert!(!home.file("tickets", &without).exists());

    let taken = home.take(&plan, &ticket).unwrap();
    assert_eq!(yes_to(&taken), yes_to(&plan));
    assert_eq!(home.take(&plan, &ticket), None);
    assert_eq!(home.take(&plan, &empty), None);
    assert!(home.take(&other, &other_ticket).is_some());
}

#[test]
fn a_newer_ticket_or_an_edited_plan_ends_a_ticket() {
    let home = Home::new();
    home.torch();
    let plan = home.plan(&["torch"]);
    let first = home.ticket(&plan);
    let second = home.ticket(&plan);
    assert_eq!(home.take(&plan, &first), None);

    home.edit_plan(&plan, |saved| saved["items"][0]["bytes"] = json!(1));
    assert_eq!(home.take(&plan, &second), None);
    assert_eq!(home.question(&plan), None);
}

#[test]
fn two_windows_cannot_use_the_same_ticket() {
    let home = Home::new();
    home.torch();
    let plan = home.plan(&["torch"]);
    let ticket = home.ticket(&plan);

    let taken = thread::scope(|scope| {
        let windows: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| home.take(&plan, &ticket).is_some()))
            .collect();
        windows
            .into_iter()
            .map(|window| window.join().unwrap())
            .filter(|taken| *taken)
            .count()
    });

    assert_eq!(taken, 1);
}

#[test]
fn the_ticket_text_is_nowhere_to_read() {
    let home = Home::new();
    home.torch();
    let plan = home.plan(&["torch"]);
    let ticket = home.ticket(&plan);
    let plain = ticket.plain().to_owned();
    assert_eq!(plain.len(), 32);
    assert!(plain.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_ne!(home.ticket(&home.plan(&["torch"])).plain(), plain);
    assert!(!format!("{ticket:?}").contains(&plain));

    let is_saved = || {
        let files = files_in(home.state.path());
        assert!(files.contains(&home.file("tickets", &plan)));
        files.iter().any(|file| {
            let text = fs::read(file).unwrap();
            String::from_utf8_lossy(&text).contains(&plain)
        })
    };
    assert!(!is_saved());
    home.take(&plan, &ticket).unwrap();
    assert!(!is_saved());
}

#[test]
fn a_ticket_file_goes_with_its_plan() {
    let home = Home::new();
    home.torch();
    let plan = home.plan(&["torch"]);
    home.ticket(&plan);
    assert!(home.file("tickets", &plan).exists());

    for _ in 0..50 {
        save_plan(&home.state, Vec::new(), None, SystemTime::now()).unwrap();
    }

    assert!(!home.file("plans", &plan).exists());
    assert!(!home.file("tickets", &plan).exists());
    assert_eq!(home.question(&plan), Some(QuestionState::Expired));
}

#[test]
fn a_question_is_waiting_only_after_somebody_was_asked() {
    let home = Home::new();
    home.torch();
    write_file(&home.roots.local_appdata.join("Temp/a.tmp"));
    let saved = home.plan(&["torch"]);
    let free = home.plan(&["temp"]);
    let first = home.plan(&["torch"]);
    let second = home.plan(&["torch"]);
    home.ticket(&free);
    let ticket = home.ticket(&first);
    home.ticket(&second);

    assert_eq!(home.question(&saved), None);
    assert_eq!(home.question(&free), None);
    assert_eq!(home.question(&first), Some(QuestionState::Waiting));
    assert_eq!(home.waiting(), ["p4", "p3"]);

    // A window that was closed without an answer leaves the question open.
    home.take(&first, &ticket).unwrap();
    assert_eq!(home.question(&first), Some(QuestionState::Waiting));
    assert_eq!(home.waiting(), ["p4", "p3"]);

    // A damaged plan does not hide the others.
    fs::write(home.file("plans", &second), "{").unwrap();
    assert_eq!(home.waiting(), ["p3"]);
}

#[test]
fn a_question_is_answered_or_expires() {
    let home = Home::new();
    home.torch();
    let yes = home.plan(&["torch"]);
    let no = home.plan(&["torch"]);
    let old = home.plan(&["torch"]);
    for plan in [&yes, &no, &old] {
        home.ticket(plan);
    }

    let run = home.apply(&yes, yes_to(&yes)).unwrap().run;
    decline(&home.state, &no.plan).unwrap();

    assert_eq!(home.question(&yes), Some(QuestionState::Yes { run }));
    assert_eq!(home.question(&no), Some(QuestionState::No));
    assert_eq!(home.waiting(), ["p3"]);

    let later = SystemTime::now() + DAY;
    let state = |plan: &Plan| question_state(&home.state, &plan.plan, later).unwrap();
    assert_eq!(state(&old), Some(QuestionState::Expired));
    assert_eq!(state(&no), Some(QuestionState::No));
    assert!(waiting_plans(&home.state, later).unwrap().is_empty());

    for unknown in ["p4", "p0", "r1", "../plans/p1"] {
        let result = question_state(&home.state, unknown, later);
        assert!(
            matches!(result, Err(StateError::NotFound { .. })),
            "{unknown}: {result:?}"
        );
    }
}

#[cfg(windows)]
mod place {
    use super::*;
    use std::env;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use cclean::Place;

    /// A folder with the three folders of a user in `home`, and room beside it.
    struct Folders {
        dir: TempDir,
        home: PathBuf,
        roots: Roots,
        appdata: PathBuf,
    }

    impl Folders {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().join("a home with a long name");
            let roots = Roots {
                processes: || Ok(Vec::new()),
                ..roots(home.join("Local"), home.join("Profile"))
            };
            let appdata = home.join("Roaming");
            for folder in [&roots.local_appdata, &roots.user_profile, &appdata] {
                fs::create_dir_all(folder).unwrap();
            }
            Self {
                dir,
                home,
                roots,
                appdata,
            }
        }

        fn outside(&self) -> PathBuf {
            let outside = self.dir.path().join("a home with a long name, but outside");
            fs::create_dir_all(&outside).unwrap();
            outside
        }

        fn place(&self) -> Place {
            Place::of(Some(&self.home), &self.roots, Some(&self.appdata))
        }
    }

    fn create_junction(link: &Path, target: &Path) {
        let output = Command::new("cmd")
            .raw_arg(format!(
                "/C mklink /J \"{}\" \"{}\"",
                link.display(),
                target.display()
            ))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    #[test]
    fn a_home_around_all_folders_is_a_test_home() {
        let folders = Folders::new();
        let real = fs::canonicalize(&folders.home).unwrap();
        assert_eq!(folders.place(), Place::TestHome(real));

        let without = Place::of(None, &folders.roots, Some(&folders.appdata));
        assert_eq!(without, Place::Pc);
    }

    #[test]
    fn a_folder_outside_the_home_makes_it_no_test_home() {
        for change in [
            (|f, outside| f.roots.user_profile = outside) as fn(&mut Folders, PathBuf),
            |f, outside| f.roots.local_appdata = outside,
            |f, outside| f.appdata = outside,
            |f, _| f.appdata = f.home.join("missing"),
            |f, _| f.appdata = f.home.join("../a home with a long name, but outside"),
            |f, _| f.home = f.home.join("missing"),
        ] {
            let mut folders = Folders::new();
            let outside = folders.outside();
            change(&mut folders, outside);
            assert_eq!(folders.place(), Place::MovedState);
        }
        let folders = Folders::new();
        let unset = Place::of(Some(&folders.home), &folders.roots, None);
        assert_eq!(unset, Place::MovedState);
    }

    #[test]
    fn a_junction_does_not_fool_it() {
        let mut folders = Folders::new();
        let outside = folders.outside();
        let link = folders.home.join("Link");
        create_junction(&link, &outside);
        folders.roots.user_profile = link;
        assert_eq!(folders.place(), Place::MovedState);

        // A home that is named through a junction is still the same folder.
        let mut folders = Folders::new();
        let link = folders.dir.path().join("Link");
        create_junction(&link, &folders.home);
        folders.home = link;
        assert!(matches!(folders.place(), Place::TestHome(_)));
    }

    /// Only looks at the real folders, changes nothing in them.
    #[test]
    fn the_real_profile_is_no_test_home() {
        let real = |name| PathBuf::from(env::var_os(name).unwrap());
        let profile = real("USERPROFILE");
        let roots = Roots {
            processes: || Ok(Vec::new()),
            ..roots(real("LOCALAPPDATA"), profile.clone())
        };
        let appdata = real("APPDATA");
        for home in [profile.as_path(), profile.parent().unwrap()] {
            let place = Place::of(Some(home), &roots, Some(&appdata));
            assert_eq!(place, Place::MovedState, "{}", home.display());
        }

        // Also when only the profile is a made-up one.
        let mut roots = roots;
        let home = appdata.parent().unwrap();
        roots.user_profile = roots.local_appdata.clone();
        let place = Place::of(Some(home), &roots, Some(&appdata));
        assert_eq!(place, Place::MovedState);
    }
}
