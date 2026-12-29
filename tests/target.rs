use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use cclean::{Approval, Effect, Group, Item, Target, approval, source, targets};
use serde_json::json;
use shared_roots::roots;

#[path = "common/roots.rs"]
mod shared_roots;

const SECOND: Duration = Duration::from_secs(1);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn target(id: &str) -> &'static Target {
    targets().find(|target| target.id == id).unwrap()
}

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + DAY * 20_000
}

fn reason(approval: Approval) -> String {
    match approval {
        Approval::Ask { reason } => reason,
        Approval::Free => panic!("expected ask, got free"),
    }
}

#[test]
fn ids_are_unique() {
    let mut seen = HashSet::new();
    for target in targets() {
        assert!(seen.insert(target.id), "duplicate id {}", target.id);
    }
}

#[test]
fn every_target_says_why() {
    for target in targets() {
        assert!(!target.why.trim().is_empty(), "no why for {}", target.id);
    }
}

#[test]
fn every_folder_target_has_a_folder() {
    let roots = roots(PathBuf::from("local"), PathBuf::from("profile"));
    // Models are chosen one by one and are not found as a folder; apps and settings are no files.
    let cleaned = targets().filter(|target| target.group == Group::Clean);
    for target in cleaned.filter(|target| target.id != "ai-models") {
        assert!(source(target, &roots).is_some(), "no folder: {}", target.id);
    }
}

#[test]
fn caches_are_free_at_any_age() {
    for id in [
        "temp",
        "crashdumps",
        "dxcache",
        "npm-cache",
        "browser-cache",
        "editor-cache",
        "pip-cache",
        "uv-cache",
        "cargo-registry",
        "agent-browser",
        "pnpm-store",
    ] {
        let target = target(id);
        assert_eq!(target.effect, Effect::Changes, "{id}");
        assert_eq!(approval(target, None, now()), Approval::Free, "{id}");
        assert_eq!(approval(target, Some(now()), now()), Approval::Free, "{id}");
    }
}

#[test]
fn downloaded_models_always_ask() {
    for id in ["huggingface", "torch", "ai-models"] {
        let target = target(id);
        assert_eq!(target.effect, Effect::CannotUndo, "{id}");
        assert!(!reason(approval(target, Some(now() - DAY * 400), now())).is_empty());
    }
}

#[test]
fn what_a_person_may_still_use_asks_at_any_age_and_says_what_brings_it_back() {
    for (id, words) in [
        ("python-venv", "install the project again"),
        ("build-output", "building the project again"),
        ("old-installers", "stays installed"),
        ("windows-update-cache", "downloads the files again"),
    ] {
        let target = target(id);
        assert_eq!(target.effect, Effect::CannotUndo, "{id}");
        let text = reason(approval(target, Some(now() - DAY * 400), now()));
        assert!(text.contains(words), "{id}: {text}");
    }
}

#[test]
fn build_output_is_free_from_exactly_seven_days() {
    for id in ["cargo-target", "node-modules", "next-build"] {
        let target = target(id);
        let week_ago = now() - DAY * 7;
        assert_eq!(approval(target, Some(week_ago), now()), Approval::Free);
        let text = reason(approval(target, Some(week_ago + SECOND), now()));
        assert!(text.contains("6 days old"), "{id}: {text}");
    }
}

#[test]
fn young_build_output_names_its_age() {
    let target = target("cargo-target");
    for (age, words) in [
        (Duration::ZERO, "less than 1 day old"),
        (DAY, "1 day old"),
        (DAY * 3, "3 days old"),
    ] {
        let text = reason(approval(target, Some(now() - age), now()));
        assert!(text.contains(words), "{text}");
    }
}

#[test]
fn build_output_of_unknown_or_future_age_asks() {
    for id in ["cargo-target", "node-modules", "next-build"] {
        let target = target(id);
        assert!(reason(approval(target, None, now())).contains("unknown"));
        assert!(reason(approval(target, Some(now() + SECOND), now())).contains("future"));
    }
}

#[test]
fn json_has_the_agreed_fields() {
    let torch = target("torch");
    assert_eq!(
        serde_json::to_value(torch).unwrap(),
        json!({
            "id": "torch",
            "group": "clean",
            "title": "Torch cache",
            "why": torch.why,
            "effect": "cannot_undo",
            "undo": false,
            "admin": false,
        })
    );

    let free = Item {
        target: "temp".to_owned(),
        path: PathBuf::from("Temp"),
        bytes: 5,
        newest: None,
        unlisted: false,
        approval: Approval::Free,
        model: None,
        autostart: None,
        change: Vec::new(),
        package: None,
        startup: None,
        app: None,
    };
    let ask = Item {
        approval: Approval::Ask {
            reason: "young".to_owned(),
        },
        ..free.clone()
    };
    let free_json =
        json!({"target": "temp", "path": "Temp", "bytes": 5, "approval": "free", "reason": null});
    let ask_json =
        json!({"target": "temp", "path": "Temp", "bytes": 5, "approval": "ask", "reason": "young"});
    for (item, expected) in [(free, free_json), (ask, ask_json)] {
        assert_eq!(serde_json::to_value(&item).unwrap(), expected);
        assert_eq!(serde_json::from_value::<Item>(expected).unwrap(), item);
    }
}
