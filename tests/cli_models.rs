//! The `ai-models` target through the command. Without a terminal nothing is deleted.

#[allow(dead_code)]
mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Home, expect, json, text};
use serde_json::{Value, json as value};

const LAUNCHER: &[u8] = b"@echo off\r\nllama-server.exe --model Name.basalt\r\n";

fn arg(path: &Path) -> String {
    path.components().collect::<PathBuf>().display().to_string()
}

fn launcher(home: &Home) -> PathBuf {
    let path = home.profile("ai/qwen/start.bat", 1);
    fs::write(&path, LAUNCHER).unwrap();
    path.components().collect()
}

fn model(home: &Home, relative: &str, bytes: usize) -> PathBuf {
    home.profile(relative, bytes).components().collect()
}

fn items(doc: &Value) -> &Vec<Value> {
    doc["targets"][0]["items"].as_array().unwrap()
}

#[test]
fn check_lists_only_the_models_with_active_and_launchers() {
    let home = Home::filled();
    let name = model(&home, "ai/qwen/Name.basalt", 100);
    let launcher = launcher(&home);

    let doc = json(&home.run(&["check", "ai-models", "--json"]), 0);

    assert_eq!(doc["targets"].as_array().unwrap().len(), 1);
    assert_eq!(doc["targets"][0]["id"], "ai-models");
    assert_eq!(doc["targets"][0]["effect"], "cannot_undo");
    assert_eq!(doc["targets"][0]["undo"], false);
    assert_eq!(doc["total_bytes"], 700);
    let found = items(&doc)
        .iter()
        .find(|item| item["path"] == arg(&name))
        .unwrap();
    assert_eq!(found["bytes"], 100);
    assert_eq!(found["approval"], "ask");
    assert_eq!(found["active"], false);
    assert_eq!(found["launchers"], value!([arg(&launcher)]));
}

#[test]
fn check_shows_the_models_as_text() {
    let home = Home::new();
    let name = model(&home, "ai/qwen/Name.basalt", 100);
    let launcher = launcher(&home);

    let output = home.run(&["check", "ai-models"]);
    expect(&output, 0);
    let text = text(&output);

    for wanted in [
        "Size",
        "Active",
        "Model",
        "Launchers",
        "100 B",
        &arg(&name),
        &arg(&launcher),
    ] {
        assert!(text.contains(wanted), "missing {wanted:?} in:\n{text}");
    }
    assert!(!text.contains("temp"), "{text}");
}

#[test]
fn a_model_in_a_cache_is_counted_once() {
    let home = Home::new();
    model(&home, ".cache/torch/model.pt", 600);
    model(
        &home,
        ".cache/huggingface/hub/models--a--b/snapshots/1/model.gguf",
        300,
    );
    model(&home, "ai/qwen/Name.basalt", 100);

    let all = json(&home.run(&["check", "--json"]), 0);
    assert_eq!(all["total_bytes"], 1000);

    let models = json(&home.run(&["check", "ai-models", "--json"]), 0);
    assert_eq!(items(&models).len(), 3);
    assert_eq!(models["total_bytes"], 1000);

    let listed = json(&home.run(&["list", "--json"]), 0);
    assert!(listed.to_string().contains("counted"), "{listed}");
}

#[test]
fn naming_no_model_is_a_usage_error_that_names_check() {
    let home = Home::new();
    let name = model(&home, "ai/qwen/Name.basalt", 100);

    for args in [&["clean", "ai-models"][..], &["plan", "clean", "ai-models"]] {
        let mut args = args.to_vec();
        args.push("--json");
        let doc = json(&home.run(&args), 2);
        assert_eq!(doc["error"]["code"], "usage");
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("cclean check ai-models"), "{message}");
    }
    assert!(name.exists());
}

#[test]
fn a_path_that_is_no_model_is_a_usage_error() {
    let home = Home::new();
    let name = model(&home, "ai/qwen/Name.basalt", 100);
    let exe = model(&home, "ai/engine/server.exe", 10);
    let folder = exe.parent().unwrap().to_path_buf();
    let missing = home.user_profile.join("ai").join("missing.gguf");

    for path in [&missing, &folder, &exe] {
        let args = ["clean", "ai-models", "--item", &arg(path), "--json"];
        let doc = json(&home.run(&args), 2);
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains(&arg(path)), "{message}");
    }
    let same = arg(&name);
    for args in [
        vec!["clean", "ai-models", "--item", &same, "--repoint-to", &same],
        vec!["clean", "temp", "--item", &same],
        vec!["plan", "clean", "temp", "--repoint-to", &same],
    ] {
        let mut args = args;
        args.push("--json");
        assert_eq!(json(&home.run(&args), 2)["error"]["code"], "usage");
    }
    assert!(name.exists() && exe.exists());
}

#[test]
fn a_saved_plan_keeps_the_choice_and_needs_a_person() {
    let home = Home::new();
    let name = model(&home, "ai/qwen/Name.basalt", 100);
    let one = model(&home, "ai/bonsai/One.gguf", 200);
    let two = model(&home, "ai/bonsai/Two.gguf", 300);
    let launcher = launcher(&home);
    let (item, to) = (arg(&name), arg(&two));
    let plan = [
        "plan",
        "clean",
        "ai-models",
        "--item",
        &item,
        "--repoint-to",
        &to,
    ];

    let output = home.run(&plan);
    expect(&output, 0);
    let shown = text(&output);
    let line = format!("Repoint: {} -> {to}", arg(&launcher));
    assert!(shown.contains(&line), "missing {line:?} in:\n{shown}");

    let mut args = plan.to_vec();
    args.push("--json");
    let doc = json(&home.run(&args), 0);
    assert_eq!(doc["repoint_to"], to);
    assert_eq!(doc["items"].as_array().unwrap().len(), 1);
    assert_eq!(doc["items"][0]["path"], item);

    let id = doc["plan"].as_str().unwrap();
    let refused = json(&home.run(&["apply", id, "--json"]), 3);
    assert_eq!(refused["error"]["code"], "needs-yes");
    assert!(name.exists() && one.exists() && two.exists());
    assert_eq!(fs::read(&launcher).unwrap(), LAUNCHER);
}

#[test]
fn clean_without_a_terminal_deletes_nothing_and_names_the_command() {
    let home = Home::new();
    let name = model(&home, "ai/qwen/Name.basalt", 100);
    let kept = model(&home, "ai/bonsai/Kept.gguf", 200);
    let (item, to) = (arg(&name), arg(&kept));

    let args = [
        "clean",
        "ai-models",
        "--item",
        &item,
        "--repoint-to",
        &to,
        "--json",
    ];
    let doc = json(&home.run(&args), 3);

    assert_eq!(doc["error"]["code"], "needs-yes");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(message.contains(&format!("--item \"{item}\"")), "{message}");
    assert!(
        message.contains(&format!("--repoint-to \"{to}\"")),
        "{message}"
    );
    assert!(name.exists() && kept.exists());
}

#[test]
fn a_plan_says_what_would_fail() {
    let home = Home::new();
    let name = model(&home, "ai/qwen/Name.basalt", 100);
    model(&home, "ai/bonsai/One.gguf", 200);
    model(&home, "ai/bonsai/Two.gguf", 300);
    launcher(&home);

    let output = home.run(&["plan", "clean", "ai-models", "--item", &arg(&name)]);
    expect(&output, 0);
    let shown = text(&output);

    assert!(shown.contains("Will fail:"), "{shown}");
    assert!(shown.contains("--repoint-to"), "{shown}");
}

#[test]
fn run_leaves_models_alone() {
    let home = Home::filled();
    let name = model(&home, "ai/qwen/Name.basalt", 100);

    let doc = json(&home.run(&["run", "--json"]), 0);

    assert!(!doc.to_string().contains("ai-models"), "{doc}");
    assert!(name.exists());
}
