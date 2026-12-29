//! The side with admin rights. A user, and so any program of theirs, chooses its arguments and can
//! write the files it reads. So both only pick from what is compiled into cclean, and it writes
//! nothing to a folder of the user.

use std::collections::BTreeSet;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

use super::jobs::Agreed;
use super::{GO_ON, jobs, startup};
use crate::approve::Place;
use crate::history::{Run, RunState, read_run};
use crate::plan::{Plan, plan_hash, read_plan};
use crate::roots::Roots;
use crate::state::{PLANS, StateError, StateFolder};
use crate::target::needs_admin;

/// The normal cclean runs on the same PC and already listens.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum CopyError {
    /// The arguments are not the ones that cclean gives.
    Arguments(&'static str),
    /// Nothing was done.
    Refused(String),
    State(StateError),
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Arguments(what) => f.write_str(what),
            Self::Refused(why) => f.write_str(why),
            Self::State(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for CopyError {}

impl From<StateError> for CopyError {
    fn from(err: StateError) -> Self {
        Self::State(err)
    }
}

/// Arguments of the right form. That says nothing about the plan.
#[derive(Debug)]
pub struct Order {
    plan_hash: String,
    port: u16,
    number: String,
    ids: Vec<String>,
}

impl Order {
    pub fn new(
        plan_hash: &str,
        port: &str,
        number: &str,
        ids: &[String],
    ) -> Result<Self, CopyError> {
        if !is_hex(plan_hash, 64) {
            return Err(CopyError::Arguments("this is not the hash of a plan"));
        }
        let port = match port.parse() {
            Ok(port) if port > 0 => port,
            _ => return Err(CopyError::Arguments("this is not a port")),
        };
        if !is_hex(number, 32) {
            return Err(CopyError::Arguments("this is not a one-time number"));
        }
        if ids.is_empty() || !ids.iter().all(|id| needs_admin(id)) {
            return Err(CopyError::Arguments(
                "only targets that need admin rights run here",
            ));
        }
        if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            return Err(CopyError::Arguments("a target is named twice"));
        }
        Ok(Self {
            plan_hash: plan_hash.to_owned(),
            port,
            number: number.to_owned(),
            ids: ids.to_vec(),
        })
    }
}

fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Does the jobs of `order` and reports each to the normal cclean, which has to listen. An error
/// before the first job means that nothing was done.
pub fn carry_out(
    order: &Order,
    roots: &Roots,
    place: &Place,
    state: &StateFolder,
) -> Result<(), CopyError> {
    if *place == Place::MovedState {
        return Err(CopyError::Refused(
            "CCLEAN_HOME is set, so nothing runs with admin rights".to_owned(),
        ));
    }
    let (plan, run) = check_agreed(order, state)?;
    let startup = startup::wanted(&plan, &run);
    let mut normal = connect(order).map_err(|err| {
        CopyError::Refused(format!("the cclean that asked for this is gone: {err}"))
    })?;
    for id in &order.ids {
        // Of a setting only an undo needs more from the plan than its time: the old values.
        let undo = plan.undo_of.as_ref().map(|_| {
            let item = plan.items.iter().find(|item| item.target == *id);
            item.map_or(&[][..], |item| &item.change)
        });
        let agreed = Agreed {
            made: plan.made_at(),
            undo,
            startup: &startup,
        };
        for report in jobs::run(id, roots, place, &agreed) {
            let mut line =
                serde_json::to_vec(&report).map_err(|err| CopyError::Refused(err.to_string()))?;
            line.push(b'\n');
            // Nobody would hear of the next job.
            normal.write_all(&line).map_err(|err| {
                CopyError::Refused(format!("the cclean that asked for this is gone: {err}"))
            })?;
        }
    }
    Ok(())
}

/// A person said yes to a plan with all these targets, and the run after that yes goes on now. Returns
/// their plan, the one that has the given hash, and the run.
fn check_agreed(order: &Order, state: &StateFolder) -> Result<(Plan, Run), CopyError> {
    let refused = |why: &str| Err(CopyError::Refused(why.to_owned()));
    let Some(plan) = find_plan(state, &order.plan_hash)? else {
        return refused("this account has no such plan");
    };
    let run = match &plan.used_by {
        Some(run) => Some(read_run(state, run)?),
        None => None,
    };
    let Some(run) = run.filter(|run| run.state == RunState::Running && run.plan == plan.plan)
    else {
        return refused("no run of this plan goes on now");
    };
    let planned: BTreeSet<&str> = plan
        .items
        .iter()
        .map(|item| item.target.as_str())
        .filter(|id| needs_admin(id))
        .collect();
    // It can be fewer than planned: the normal cclean leaves out what changed since the plan.
    if !order.ids.iter().all(|id| planned.contains(id.as_str())) {
        return refused("the plan has other targets that need admin rights");
    }
    Ok((plan, run))
}

fn find_plan(state: &StateFolder, hash: &str) -> Result<Option<Plan>, StateError> {
    for id in state.newest_first(&PLANS)? {
        let plan = match read_plan(state, &id) {
            Ok(plan) => plan,
            // Not the one that is in use.
            Err(
                StateError::NotFound { .. }
                | StateError::Broken { .. }
                | StateError::UnknownVersion { .. },
            ) => continue,
            Err(err @ StateError::Io { .. }) => return Err(err),
        };
        if plan_hash(&plan)?.to_string() == hash {
            return Ok(Some(plan));
        }
    }
    Ok(None)
}

/// Another program may have the port by now, so the other side has to say that the number is its
/// own.
fn connect(order: &Order) -> io::Result<TcpStream> {
    let address = (Ipv4Addr::LOCALHOST, order.port).into();
    let mut normal = TcpStream::connect_timeout(&address, ANSWERS_WITHIN)?;
    normal.set_read_timeout(Some(ANSWERS_WITHIN))?;
    normal.write_all(format!("{}\n", order.number).as_bytes())?;
    let mut answer = [0; GO_ON.len()];
    normal.read_exact(&mut answer)?;
    if answer != GO_ON {
        return Err(io::Error::other("another program answered"));
    }
    Ok(normal)
}
