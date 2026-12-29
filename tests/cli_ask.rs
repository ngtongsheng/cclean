//! What runs in the yes window. In a test home the typed input comes from a file or a pipe.

#[allow(dead_code)]
mod common;

use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::SystemTime;

use cclean::{
    ApplyError, Place, QuestionState, Roots, StateFolder, TICKET_VARIABLE, Window, decline,
    hold_window, make_ticket, open_window, question_state, waiting_plans,
};
use common::{Home, expect, json, text};

/// The plan of a test that calls the library with the environment of a test home.
const PLAN_TO_OPEN: &str = "CCLEAN_TEST_PLAN";

fn state(home: &Home) -> StateFolder {
    StateFolder::new(home.dir.path())
}

fn plan_torch(home: &Home) -> String {
    let plan = json(&home.run(&["plan", "clean", "torch", "--json"]), 0);
    plan["plan"].as_str().unwrap().to_owned()
}

fn ask(home: &Home, plan: &str, ticket: &str, typed: &str) -> Output {
    let input = home.dir.path().join("typed.txt");
    fs::write(&input, typed).unwrap();
    home.command(&["ask", plan])
        .env(TICKET_VARIABLE, ticket)
        .stdin(fs::File::open(input).unwrap())
        .output()
        .unwrap()
}

/// Asks with a ticket that fits.
fn answer(home: &Home, plan: &str, typed: &str) -> Output {
    let ticket = make_ticket(&state(home), plan, SystemTime::now()).unwrap();
    ask(home, plan, ticket.plain(), typed)
}

fn question(home: &Home, plan: &str) -> Option<QuestionState> {
    question_state(&state(home), plan, SystemTime::now()).unwrap()
}

fn has_model(home: &Home) -> bool {
    home.user_profile.join(".cache/torch/model.pt").exists()
}

#[test]
fn without_a_fitting_ticket_nothing_is_shown() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    let _ticket = make_ticket(&state(&home), &plan, SystemTime::now()).unwrap();

    let none = home.run_with_input(&["ask", &plan], "yes\n");
    let wrong = ask(&home, &plan, "00112233445566778899aabbccddeeff", "yes\n");

    for output in [none, wrong] {
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(text(&output), "");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(!error.contains("torch"), "{error}");
        assert!(!error.contains("0011"), "{error}");
    }
    assert!(has_model(&home));
    assert_eq!(question(&home, &plan), Some(QuestionState::Waiting));
}

#[test]
fn a_ticket_works_once() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    let ticket = make_ticket(&state(&home), &plan, SystemTime::now()).unwrap();

    expect(&ask(&home, &plan, ticket.plain(), ""), 0);
    let again = ask(&home, &plan, ticket.plain(), "yes\n");

    assert_eq!(again.status.code(), Some(2));
    assert!(has_model(&home));
}

#[test]
fn yes_shows_the_plan_and_cleans_it() {
    let home = Home::filled();
    let plan = plan_torch(&home);

    let output = answer(&home, &plan, "yes\n");

    expect(&output, 0);
    let window = text(&output);
    for wanted in [
        "Torch cache\n",
        "  Size: 600 B\n",
        "  Why it asks: A program may still use these files",
        "Cannot be brought back: Torch cache.\n",
        "Total: 1 item, 600 B.\n",
        "Run r1: done.",
    ] {
        assert!(window.contains(wanted), "missing {wanted:?} in:\n{window}");
    }
    assert!(window.lines().all(|line| line.len() <= 78), "{window}");
    assert!(!has_model(&home));
    let run = "r1".to_owned();
    assert_eq!(question(&home, &plan), Some(QuestionState::Yes { run }));
}

#[test]
fn no_changes_nothing_and_declines_the_plan() {
    let home = Home::filled();
    let plan = plan_torch(&home);

    let output = answer(&home, &plan, "no\nyes\n");

    expect(&output, 0);
    assert!(text(&output).contains("Nothing was changed."));
    assert!(has_model(&home));
    assert_eq!(question(&home, &plan), Some(QuestionState::No));
}

#[test]
fn half_a_word_or_no_word_leaves_the_question_open() {
    let home = Home::filled();
    let plan = plan_torch(&home);

    for typed in ["y\nyess\n\n", ""] {
        let output = answer(&home, &plan, typed);

        expect(&output, 0);
        let window = text(&output);
        assert!(window.contains("The question stays open."), "{window}");
        assert!(has_model(&home));
        assert_eq!(question(&home, &plan), Some(QuestionState::Waiting));
    }
}

#[test]
fn during_another_run_it_asks_again() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    let lock = fs::File::create(home.state().join("change.lock")).unwrap();
    lock.lock().unwrap();

    let output = answer(&home, &plan, "yes\nno\n");

    expect(&output, 0);
    let window = text(&output);
    assert_eq!(window.matches("Not now: ").count(), 2, "{window}");
    assert!(window.contains("The question stays open."), "{window}");
    assert!(has_model(&home));
    assert_eq!(question(&home, &plan), Some(QuestionState::Waiting));
}

#[test]
fn a_second_window_keeps_its_ticket() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    let ticket = make_ticket(&state(&home), &plan, SystemTime::now()).unwrap();
    let first = hold_window(&state(&home)).unwrap().unwrap();

    let second = ask(&home, &plan, ticket.plain(), "yes\n");
    assert_eq!(second.status.code(), Some(1));
    assert_eq!(text(&second), "");
    assert!(has_model(&home));

    drop(first);
    expect(&ask(&home, &plan, ticket.plain(), "yes\n"), 0);
    assert!(!has_model(&home));
}

/// Outside a test home a pipe is no person, also with a ticket.
#[test]
fn input_that_is_no_window_answers_only_in_a_test_home() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    let ticket = make_ticket(&state(&home), &plan, SystemTime::now()).unwrap();
    let elsewhere = tempfile::tempdir().unwrap();

    let output = home
        .command(&["ask", &plan])
        .env(TICKET_VARIABLE, ticket.plain())
        .env("APPDATA", elsewhere.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output), "");
    assert!(has_model(&home));
}

/// As when a window was too late and its ticket no longer fits.
#[test]
fn a_window_that_cannot_ask_names_answer() {
    let home = Home::filled();
    let plan = plan_torch(&home);

    let output = ask(&home, &plan, "00112233445566778899aabbccddeeff", "yes\n");

    assert_eq!(output.status.code(), Some(2));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains(&format!("`cclean answer {plan}`")),
        "{error}"
    );
}

/// Asks while another question is being opened or is on the screen. Nothing is started.
fn open_while_busy(home: &Home, plan: &str) -> Result<Window, ApplyError> {
    let program = Path::new(env!("CARGO_BIN_EXE_cclean"));
    let now = SystemTime::now();
    open_window(&state(home), &Place::MovedState, program, plan, false, now)
}

#[test]
fn a_busy_answer_keeps_the_ticket_of_the_window_that_is_starting() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    let ticket = make_ticket(&state(&home), &plan, SystemTime::now()).unwrap();
    let opening = fs::File::create(home.state().join("opening.lock")).unwrap();
    opening.lock().unwrap();

    assert_eq!(open_while_busy(&home, &plan).unwrap(), Window::Busy);

    expect(&ask(&home, &plan, ticket.plain(), "yes\n"), 0);
    assert!(!has_model(&home));
}

#[test]
fn a_busy_answer_refuses_a_declined_plan() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    decline(&state(&home), &plan).unwrap();
    let _window = hold_window(&state(&home)).unwrap().unwrap();

    let refused = open_while_busy(&home, &plan);

    assert!(matches!(refused, Err(ApplyError::Declined { .. })));
}

#[test]
fn it_is_not_in_the_help() {
    let help = text(&Home::new().run(&["--help"]));
    assert!(!help.contains("ask"), "{help}");
}

/// Runs `opens_for_the_home_in_the_environment` in a process with the environment of this home.
fn open(home: &Home, plan: &str) -> String {
    let given = home.command(&[]);
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", "opens_for_the_home_in_the_environment"])
        .args(["--ignored", "--nocapture"])
        .env(PLAN_TO_OPEN, plan);
    for (name, value) in given.get_envs() {
        command.env(name, value.unwrap());
    }
    let output = command.output().unwrap();
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    said
}

#[test]
#[ignore = "started by the tests that open a window"]
fn opens_for_the_home_in_the_environment() {
    let plan = env::var(PLAN_TO_OPEN).unwrap();
    let roots = Roots::from_env().unwrap();
    let place = Place::from_env(&roots);
    // On the PC of the owner this would open a real window.
    assert_ne!(place, Place::Pc);
    let state = StateFolder::from_env(&roots);
    let program = Path::new(env!("CARGO_BIN_EXE_cclean"));
    let window = open_window(&state, &place, program, &plan, false, SystemTime::now()).unwrap();
    println!("{window:?}");
    assert_ne!(window, Window::Opened);
}

#[test]
fn a_test_home_answers_from_its_file() {
    let home = Home::filled();
    let waits = plan_torch(&home);

    assert!(open(&home, &waits).contains("this is a test home"));
    assert_eq!(question(&home, &waits), Some(QuestionState::Waiting));
    assert!(has_model(&home));

    let stand_ins = home.dir.path().join("stand-ins");
    fs::create_dir(&stand_ins).unwrap();
    fs::write(stand_ins.join("answer.txt"), "yes\n").unwrap();
    assert!(open(&home, &waits).contains("this is a test home"));
    assert!(!has_model(&home));
    let run = "r1".to_owned();
    assert_eq!(question(&home, &waits), Some(QuestionState::Yes { run }));
}

#[test]
fn while_a_window_is_open_the_next_question_waits() {
    let home = Home::filled();
    let plan = plan_torch(&home);
    let _window = hold_window(&state(&home)).unwrap().unwrap();

    assert!(open(&home, &plan).contains("Busy"));

    let waiting = waiting_plans(&state(&home), SystemTime::now()).unwrap();
    assert_eq!(waiting.len(), 1);
}
