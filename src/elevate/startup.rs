//! The job of `startup-pc`: turns entries of the PC and logon tasks on or off. Which one it is, the
//! copy finds in its own list, so names, paths and keys never come from the plan. The list has the
//! rules of `cclean startup`, so what is a part of Windows cannot be switched.

use super::JobReport;
use crate::history::{ItemResult, Run};
use crate::plan::Plan;
use crate::roots::Roots;
use crate::startup::{StartupEntry, StartupState, check_switchable, entries_of, switch_and_look};
use crate::target::STARTUP_PC;

/// All that the copy takes from the plan about one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wanted {
    digest: String,
    from: StartupState,
    to: StartupState,
}

/// What `plan` wants switched and `run` has a record of. The normal cclean leaves out what is not as
/// planned any more, and the copy sees that only by the missing record.
pub(super) fn wanted(plan: &Plan, run: &Run) -> Vec<Wanted> {
    let items = plan.items.iter().filter(|item| item.target == STARTUP_PC);
    items
        .filter_map(|item| item.startup.as_ref())
        .map(|planned| Wanted {
            digest: planned.digest.clone(),
            from: planned.from,
            to: planned.to,
        })
        .filter(|wanted| {
            run.changed_startup.iter().any(|saved| {
                saved.target == STARTUP_PC
                    && saved.digest == wanted.digest
                    && saved.from == wanted.from
                    && saved.to == wanted.to
            })
        })
        .collect()
}

/// Switches each entry and gives one report for each digest.
pub(super) fn switch_entries(roots: &Roots, all: &[Wanted]) -> Vec<JobReport> {
    let entries = entries_of(roots, true);
    let mut reports: Vec<JobReport> = Vec::new();
    for wanted in all {
        let digest = Some(wanted.digest.clone());
        if reports.iter().any(|report| report.digest == digest) {
            continue;
        }
        let (result, error) = match switch_one(roots, &entries, all, wanted) {
            Ok(()) => (ItemResult::Done, None),
            Err((result, why)) => (result, Some(why)),
        };
        reports.push(JobReport {
            target: STARTUP_PC.to_owned(),
            digest,
            result,
            freed_bytes: 0,
            error,
        });
    }
    reports
}

fn switch_one(
    roots: &Roots,
    entries: &[StartupEntry],
    all: &[Wanted],
    wanted: &Wanted,
) -> Result<(), (ItemResult, String)> {
    let failed = |why: &str| Err((ItemResult::Failed, why.to_owned()));
    if all.iter().filter(|it| it.digest == wanted.digest).count() > 1 {
        return failed("The plan names it twice.");
    }
    if wanted.from == wanted.to {
        return failed("The plan does not say how to switch it.");
    }
    let mut found = entries.iter().filter(|it| it.digest == wanted.digest);
    let entry = match (found.next(), found.next()) {
        (Some(entry), None) => entry,
        (None, _) => return failed("It is gone, it was changed, or it could not be read."),
        (Some(_), Some(_)) => return failed("Two entries fit, so none was switched."),
    };
    check_switchable(entry, wanted.from).map_err(|why| (ItemResult::Skipped, why))?;
    switch_and_look(roots, entry, wanted.to)
        .outcome
        .map_err(|why| (ItemResult::Failed, why))
}
