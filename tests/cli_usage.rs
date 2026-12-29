//! Calls that are wrong, and the form of their errors.

#[allow(dead_code)]
mod common;

use common::{Home, json};

#[test]
fn removed_commands_and_flags_are_usage_errors() {
    let home = Home::filled();

    for args in [
        &["scan"][..],
        &["models"],
        &["models", "delete"],
        &["clean", "--apply"],
        &["clean", "--yes"],
        &["run", "--yes"],
        &["plan"],
        &["apply"],
    ] {
        let output = home.run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
    assert!(home.local_appdata.join("Temp/a.tmp").exists());
}

#[test]
fn an_unknown_target_names_the_closest_one() {
    let home = Home::filled();

    for args in [
        &["clean", "tmp", "--json"][..],
        &["plan", "clean", "tmp", "--json"],
    ] {
        let doc = json(&home.run(args), 2);
        assert_eq!(doc["error"]["code"], "usage");
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("\"tmp\""), "{message}");
        assert!(message.contains("did you mean \"temp\""), "{message}");
    }
    let output = home.run(&["clean", "torhc"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("\"torch\""));
}

#[test]
fn a_flag_error_with_json_is_one_document() {
    let home = Home::new();

    for args in [
        &["check", "--colour", "--json"][..],
        &["--json", "list", "--colour"],
        &["--json", "--colour"],
        &["history", "--colour", "--json"],
    ] {
        let doc = json(&home.run(args), 2);
        assert_eq!(doc["error"]["code"], "usage", "{args:?}");
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("--colour"), "{message}");
        assert_eq!(doc.as_object().unwrap().len(), 1);
    }
}

#[test]
fn no_command_without_a_terminal_gives_the_help() {
    let home = Home::new();

    let output = home.run(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let help = String::from_utf8_lossy(&output.stderr);
    assert!(help.contains("Usage:"), "{help}");
    assert!(help.contains("Commands:"), "{help}");
}

#[test]
fn json_without_a_command_is_one_usage_document() {
    let doc = json(&Home::new().run(&["--json"]), 2);

    assert_eq!(doc["error"]["code"], "usage");
    assert_eq!(doc.as_object().unwrap().len(), 1);
}
