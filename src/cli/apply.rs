use std::time::SystemTime;

use cclean::{
    ApplyError, Consent, ItemResult, ModelCleanReport, Plan, PlanHash, Run, RunState, Workplace,
    apply, check_usable, plan_hash, preview_models, read_plan,
};
use clap::Args;

use super::CliError;
use super::output::{self, human_bytes};
use super::progress::ProgressLine;
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;
use super::{answer, prompt, report};

#[derive(Debug, Args)]
pub struct ApplyArgs {
    /// A plan from cclean plan
    pub plan: String,
}

pub fn run(args: &ApplyArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    if prompt::can_ask(json) {
        return in_terminal(&session, &args.plan, json, paths);
    }
    let plan = read_plan(&session.state, &args.plan)?;
    if !answer::asks(&plan) {
        return execute(&session, &plan.plan, Consent::FreeOnly, json, paths);
    }
    // A used, old or declined plan is refused before any window opens.
    look_at(&session, &plan)?;
    let asked = answer::ask(&session, plan, paths);
    answer::finish(None, asked, json, paths)
}

/// Shows the plan, asks y/N and applies it after a yes.
pub fn in_terminal(session: &Session, plan: &str, json: bool, paths: bool) -> Result<(), CliError> {
    let (text, shown, _) = question(session, plan, paths, Paint::stderr())?;
    if !prompt::confirm(&text)? {
        return output::line("Nothing was changed.");
    }
    execute(session, plan, Consent::Person(shown), json, paths)
}

/// What a person is asked to say yes to, the hash that their yes is for, and the plan as read.
pub fn question(
    session: &Session,
    plan: &str,
    paths: bool,
    paint: Paint,
) -> Result<(String, PlanHash, Plan), CliError> {
    let plan = read_plan(&session.state, plan)?;
    let (shown, preview) = look_at(session, &plan)?;
    let text = report::preview(
        &plan.items,
        plan.undo_of.as_deref(),
        preview.as_ref(),
        paths,
        paint,
    );
    Ok((text, shown, plan))
}

/// What has to be known before a person is asked about a plan: its hash, and what happens to
/// launchers.
pub fn look_at(
    session: &Session,
    plan: &Plan,
) -> Result<(PlanHash, Option<ModelCleanReport>), CliError> {
    let shown = plan_hash(plan)?;
    // A used or old plan is refused before anybody is asked about it.
    check_usable(plan, Consent::Person(shown), SystemTime::now())?;
    // A preview that fails would hide what happens to launchers, so nobody is asked then.
    let preview = preview_models(
        &session.roots,
        &session.protected,
        &plan.items,
        plan.repoint_to.as_deref(),
    )
    .map_err(|err| CliError::Failed(format!("{err}; nothing was changed, make a new plan")))?;
    Ok((shown, preview))
}

/// Applies a saved plan and prints the run. A failed item is exit 1 with the report on stdout.
pub fn execute(
    session: &Session,
    plan: &str,
    consent: Consent,
    json: bool,
    paths: bool,
) -> Result<(), CliError> {
    let run = with_progress(session, plan, consent, json)?;
    if json {
        output::json(&run)?;
    } else {
        output::line(report::run(&run, paths, Paint::stdout()).trim_end())?;
    }
    outcome_with_reason(&run)
}

/// Applies a saved plan and shows how far it is.
pub fn with_progress(
    session: &Session,
    plan: &str,
    consent: Consent,
    json: bool,
) -> Result<Run, ApplyError> {
    let mut line = ProgressLine::new(json);
    in_session(session, plan, consent, |run| {
        line.show(&match run.freed_bytes {
            0 => "Working".to_owned(),
            bytes => format!("Cleaning: {} freed", human_bytes(bytes)),
        });
    })
}

/// Applies a saved plan in the folders of this session. `on_saved` is that of `apply`.
pub fn in_session(
    session: &Session,
    plan: &str,
    consent: Consent,
    on_saved: impl FnMut(&Run),
) -> Result<Run, ApplyError> {
    apply(
        &session.state,
        Workplace {
            roots: &session.roots,
            protected: &session.protected,
            place: &session.place,
            program: &session.program,
        },
        plan,
        consent,
        SystemTime::now(),
        on_saved,
    )
}

/// As `outcome`, for a caller that printed the run on stdout: stderr then ends with why.
pub fn outcome_with_reason(run: &Run) -> Result<(), CliError> {
    outcome(run).map_err(|_| CliError::ReportedFailure(why(run)))
}

/// One line about the first item that failed, whatever is in its name or its reason.
fn why(run: &Run) -> String {
    let mut failed = run.items.iter().filter(|i| i.result == ItemResult::Failed);
    let Some(first) = failed.next() else {
        return String::new();
    };
    one_line(&format!(
        "error: {} of {} failed: {}: {} (for the rest: cclean history {})",
        1 + failed.count(),
        run.items.len(),
        first.path.display(),
        first.error.as_deref().unwrap_or("no reason given"),
        run.run,
    ))
}

/// An error when an item failed. The run was printed already.
pub fn outcome(run: &Run) -> Result<(), CliError> {
    match run.state {
        RunState::Partial | RunState::Failed => Err(CliError::ReportedFailure(String::new())),
        RunState::Running | RunState::Done | RunState::Interrupted => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::SystemTime;

    use cclean::{Place, ProtectedPaths, Roots, StateFolder, find_items, save_plan};

    use super::{CliError, Paint, Session, question, why};

    #[test]
    fn a_name_with_a_line_break_stays_on_one_line() {
        let run = serde_json::from_value(serde_json::json!({
            "run": "r1",
            "plan": "p1",
            "state": "failed",
            "started_at_ms": 0,
            "ended_at_ms": 0,
            "freed_bytes": 0,
            "items": [{
                "target": "temp",
                "path": "a\nb",
                "result": "failed",
                "freed_bytes": 0,
                "error": "no\r\nway"
            }]
        }))
        .unwrap();

        assert_eq!(
            why(&run),
            "error: 1 of 1 failed: a b: no  way (for the rest: cclean history r1)"
        );
    }

    #[test]
    fn a_preview_that_fails_stops_before_the_question() {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots {
            local_appdata: dir.path().join("Local"),
            roaming_appdata: dir.path().join("Roaming"),
            user_profile: dir.path().join("Profile"),
            downloads: dir.path().join("Profile").join("Downloads"),
            recycle_bin: cclean::RecycleBin::None,
            windows: None,
            program_data: None,
            state: None,
            processes: || Ok(Vec::new()),
            apps: cclean::AppRegistry::None,
        };
        let model = roots.user_profile.join("ai").join("Name.gguf");
        let gone = roots.user_profile.join("ai").join("Gone.gguf");
        fs::create_dir_all(model.parent().unwrap()).unwrap();
        fs::write(&model, b"x").unwrap();
        let session = Session {
            protected: ProtectedPaths::from_roots(&roots, &[]),
            state: StateFolder::new(&dir.path().join("cclean")),
            place: Place::MovedState,
            program: PathBuf::new(),
            roots,
        };
        let now = SystemTime::now();
        let items = find_items(&session.roots, &["ai-models"], now, |_| {}).items;
        let plan = save_plan(&session.state, items, Some(gone), now).unwrap();

        match question(&session, &plan.plan, false, Paint::none()) {
            Err(CliError::Failed(message)) => assert!(message.contains("--repoint-to")),
            _ => panic!("the preview error was not shown"),
        }
    }
}
