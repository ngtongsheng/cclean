//! Items that need admin rights. They run in a copy of cclean that Windows starts after its own
//! prompt and that ends with them. This is the side of the normal cclean; `copy.rs` is the other.

mod copy;
mod jobs;
mod repairs;
mod startup;
mod update_cache;

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::approve::launch::{hide_console, run_with_admin_rights};
use crate::approve::{Place, random_hex};
use crate::history::{ItemResult, RunItem};
use crate::plan::PlanHash;
use crate::target::{Item, STARTUP_PC};

pub use copy::{CopyError, Order, carry_out};
pub(crate) use repairs::waits_for_restart;

/// The hidden command that the copy runs.
const COMMAND: &str = "elevated";
/// Says that the one-time number was right. The copy does nothing before it.
const GO_ON: &[u8] = b"go\n";
const LOOK_AGAIN: Duration = Duration::from_millis(20);
/// For what is still on its way when the copy has ended.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// What the copy says about one target, or about one startup entry, as one line of JSON.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct JobReport {
    target: String,
    /// Which startup entry it is about. Only those have it: a plan can have several of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
    result: ItemResult,
    freed_bytes: u64,
    error: Option<String>,
}

impl JobReport {
    fn is_about(&self, item: &Item) -> bool {
        let startup = item.startup.as_ref().filter(|_| item.target == STARTUP_PC);
        self.target == item.target
            && self.digest.as_deref() == startup.map(|startup| startup.digest.as_str())
    }
}

/// Does the admin items of the plan with this hash in one copy, so that Windows asks once.
/// Returns one entry for each item. `program` is the full path of cclean.
pub(crate) fn run_admin_items(
    place: &Place,
    program: &Path,
    hash: PlanHash,
    items: &[Item],
) -> Vec<RunItem> {
    let mut ids: Vec<&str> = items.iter().map(|item| item.target.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    let (reports, missing) = match call_copy(place, program, hash, &ids) {
        Ok(reports) => (
            reports,
            "The cclean with admin rights ended without saying what became of this.".to_owned(),
        ),
        Err(why) => (Vec::new(), why),
    };
    items
        .iter()
        .map(|item| {
            let report = reports.iter().find(|report| report.is_about(item));
            RunItem {
                target: item.target.clone(),
                path: item.path.clone(),
                result: report.map_or(ItemResult::Failed, |report| report.result),
                freed_bytes: report.map_or(0, |report| report.freed_bytes),
                freed_memory_bytes: None,
                recycled_bytes: None,
                error: report.map_or_else(|| Some(missing.clone()), |report| report.error.clone()),
            }
        })
        .collect()
}

/// What the copy said, once it has ended. An error means that no copy did anything.
fn call_copy(
    place: &Place,
    program: &Path,
    hash: PlanHash,
    ids: &[&str],
) -> Result<Vec<JobReport>, String> {
    if *place == Place::MovedState {
        return Err("CCLEAN_HOME is set, so Windows is not asked for admin rights.".to_owned());
    }
    let cannot_listen = |err| format!("cclean could not listen for its copy: {err}");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(cannot_listen)?;
    listener.set_nonblocking(true).map_err(cannot_listen)?;
    let port = listener.local_addr().map_err(cannot_listen)?.port();
    let number = random_hex().map_err(|err| format!("Windows gave no random number: {err}"))?;

    let (hash, port) = (hash.to_string(), port.to_string());
    let mut arguments = vec![COMMAND, &hash, &port, &number];
    arguments.extend(ids);
    let start = || match place {
        Place::Pc => run_with_admin_rights(program, &arguments),
        Place::TestHome(_) | Place::MovedState => run_as_child(program, &arguments),
    };

    let (said, ended) = thread::scope(|threads| {
        let copy = threads.spawn(start);
        let has_ended = || copy.is_finished();
        let said =
            wait_for_copy(listener, &number, has_ended).map(|copy| read_to_end(copy, has_ended));
        (said, copy.join())
    });
    match (said, ended) {
        (Some(said), _) => Ok(said
            .split(|byte| *byte == b'\n')
            // Half a line is no report.
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect()),
        (None, Ok(Err(why))) => Err(format!(
            "There were no admin rights, so nothing was done: {why}"
        )),
        (None, _) => Err(
            "The cclean with admin rights did not get in touch, so nothing was done. This \
             happens when another account gives its password to Windows."
                .to_owned(),
        ),
    }
}

/// The copy of a test home: the same call, but nothing is elevated.
fn run_as_child(program: &Path, arguments: &[&str]) -> Result<(), String> {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    command
        .status()
        .map(|_| ())
        .map_err(|err| format!("could not start {}: {err}", program.display()))
}

/// Any program on this PC can connect. The copy is the one that sends the number first. `None`
/// when the copy ended and none did.
fn wait_for_copy(
    listener: TcpListener,
    number: &str,
    has_ended: impl Fn() -> bool,
) -> Option<TcpStream> {
    let password = format!("{number}\n").into_bytes();
    let mut callers: Vec<Caller> = Vec::new();
    let mut ended_at = None;
    loop {
        // Before the look, so that what came before the end is still seen.
        let ended = has_ended();
        while let Ok((stream, _)) = listener.accept() {
            if stream.set_nonblocking(true).is_ok() {
                callers.push(Caller {
                    stream,
                    sent: Vec::new(),
                });
            }
        }
        let mut waiting = Vec::new();
        for mut caller in callers {
            match caller.look(&password) {
                Look::IsCopy => {
                    let mut copy = caller.stream;
                    copy.set_nonblocking(false).ok()?;
                    copy.write_all(GO_ON).ok()?;
                    return Some(copy);
                }
                Look::Waits => waiting.push(caller),
                Look::IsStranger => {}
            }
        }
        callers = waiting;
        if ended {
            let ended_at = *ended_at.get_or_insert_with(Instant::now);
            if callers.is_empty() || ended_at.elapsed() > LAST_WORDS {
                return None;
            }
        }
        thread::sleep(LOOK_AGAIN);
    }
}

struct Caller {
    stream: TcpStream,
    sent: Vec<u8>,
}

enum Look {
    IsCopy,
    Waits,
    IsStranger,
}

impl Caller {
    /// Reads never more than the password, so the reports stay in the stream.
    fn look(&mut self, password: &[u8]) -> Look {
        loop {
            let mut next = vec![0; password.len() - self.sent.len()];
            match self.stream.read(&mut next) {
                Ok(0) => return Look::IsStranger,
                Ok(count) => self.sent.extend_from_slice(&next[..count]),
                Err(err) if err.kind() == ErrorKind::WouldBlock => return Look::Waits,
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Look::IsStranger,
            }
            if !password.starts_with(&self.sent) {
                return Look::IsStranger;
            }
            if self.sent.len() == password.len() {
                return Look::IsCopy;
            }
        }
    }
}

/// A job may take long, so only the end of the copy ends the wait.
fn read_to_end(mut copy: TcpStream, has_ended: impl Fn() -> bool) -> Vec<u8> {
    let mut said = Vec::new();
    if copy.set_read_timeout(Some(LAST_WORDS)).is_err() {
        return said;
    }
    let mut next = [0; 4096];
    loop {
        let ended = has_ended();
        match copy.read(&mut next) {
            Ok(0) => return said,
            Ok(count) => said.extend_from_slice(&next[..count]),
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            // Windows and Unix name a timeout differently.
            Err(err)
                if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) && !ended => {}
            Err(_) => return said,
        }
    }
}
