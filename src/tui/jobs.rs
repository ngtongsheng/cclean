//! Work in threads of its own, so that the keys always answer. Each thread may tell how far it is
//! and answers once at its end.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::SystemTime;

use cclean::{
    Disk, Findings, FolderSizes, FoundFiles, Item, Packages, STORE_APPS, SettingsListing, disk_of,
    list_settings, package_of,
};

use super::apps;
use super::debloat::StoreApps;
use super::history;
use super::memory;
use super::optimise;
use super::pick::Select;
use super::review::Chosen;
use super::startup;
use super::status;
use crate::cli::check;
use crate::cli::explore::{self, DeleteArgs, ExploreAction};
use crate::cli::optimise::selection as optimise_selection;
use crate::cli::session::Session;

/// What a thread hands back. `reading` says for which screen it worked.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// The drive of the user profile and its name, or `None` when it cannot be read.
    Drive(Option<(String, Disk)>),
    /// How far a reading is.
    Looking { reading: u64, line: String },
    /// What there is to clean, and the time from before the reading.
    Found {
        reading: u64,
        findings: Findings,
        made: SystemTime,
    },
    /// The sizes of all folders below the one that Explore read.
    Explored { reading: u64, sizes: FolderSizes },
    /// The biggest files below a folder of Explore.
    BigFiles {
        reading: u64,
        folder: PathBuf,
        found: FoundFiles,
    },
    /// Which of the paths that Explore shows cannot go to the Recycle Bin, and why.
    Refused {
        reading: u64,
        reasons: HashMap<PathBuf, String>,
    },
    /// The installed apps, or why they could not be read.
    Apps {
        reading: u64,
        found: Result<apps::Found, String>,
    },
    /// What starts at sign-in.
    Startup { reading: u64, found: startup::Found },
    /// The running programs, or why they could not be read.
    Memory {
        reading: u64,
        found: Result<memory::Found, String>,
    },
    /// How the PC is doing, as text.
    Status { reading: u64, text: String },
    /// The waiting questions and the runs, or why they could not be read.
    History {
        reading: u64,
        found: Result<history::Found, String>,
    },
    /// A waiting plan as it is now, or why nobody can say yes to it.
    Question {
        reading: u64,
        found: Result<history::Question, String>,
    },
    /// What of a run can be put back, or why nothing can.
    Undo {
        reading: u64,
        found: Result<Chosen, String>,
    },
    /// The settings and the installed Store apps.
    Debloat {
        reading: u64,
        settings: SettingsListing,
        apps: StoreApps,
    },
    /// All optimise items, or why there are none.
    Optimise {
        reading: u64,
        items: Result<Vec<Item>, String>,
    },
    /// The items of what was ticked, and the time from before they were made.
    Made {
        reading: u64,
        items: Result<Vec<Item>, String>,
        made: SystemTime,
    },
    /// What a person is asked to say yes to, or why it cannot be done.
    Prepared {
        reading: u64,
        question: Result<String, String>,
    },
    /// How far a change is.
    Changing {
        reading: u64,
        done: usize,
        freed_bytes: u64,
    },
    /// What became of a change.
    Changed {
        reading: u64,
        text: String,
        /// Whether an app is gone, so that there may be leftovers.
        removed_app: bool,
    },
}

/// A thread ended without an answer.
#[derive(Debug, PartialEq, Eq)]
pub struct Lost;

impl fmt::Display for Lost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a background task ended without an answer")
    }
}

pub type Work = Box<dyn FnOnce(&Updates) -> Answer + Send>;

/// Takes what a thread tells before its end.
pub struct Updates(Sender<Result<Answer, Lost>>);

impl Updates {
    #[cfg(test)]
    pub fn channel() -> (Self, Receiver<Result<Answer, Lost>>) {
        let (sender, received) = mpsc::channel();
        (Self(sender), received)
    }

    pub fn send(&self, answer: Answer) {
        // Fails only if the app has closed, and then nobody wants the answer.
        let _ = self.0.send(Ok(answer));
    }
}

pub struct Jobs {
    sender: Sender<Result<Answer, Lost>>,
    received: Receiver<Result<Answer, Lost>>,
    /// The thread that changes something, kept until the next one.
    change: Option<JoinHandle<()>>,
}

impl Jobs {
    pub fn new() -> Self {
        let (sender, received) = mpsc::channel();
        Self {
            sender,
            received,
            change: None,
        }
    }

    pub fn spawn(&self, work: impl FnOnce(&Updates) -> Answer + Send + 'static) {
        self.start(work);
    }

    /// The same for work that must not be cut off when the app ends.
    pub fn spawn_change(&mut self, work: impl FnOnce(&Updates) -> Answer + Send + 'static) {
        self.change = Some(self.start(work));
    }

    /// Waits for a change that is still going on, such as after an error of the terminal.
    pub fn finish_change(&mut self) {
        if let Some(change) = self.change.take() {
            // A panic in it was reported by the panic hook.
            let _ = change.join();
        }
    }

    fn start(&self, work: impl FnOnce(&Updates) -> Answer + Send + 'static) -> JoinHandle<()> {
        let updates = Updates(self.sender.clone());
        let mut reply = Reply(Some(self.sender.clone()));
        thread::spawn(move || reply.send(Ok(work(&updates))))
    }

    /// An answer that has arrived, without waiting for one.
    pub fn next_answer(&self) -> Option<Result<Answer, Lost>> {
        self.received.try_recv().ok()
    }
}

/// Says `Lost` when it is dropped unused, which is what a panic in the work does.
struct Reply(Option<Sender<Result<Answer, Lost>>>);

impl Reply {
    fn send(&mut self, answer: Result<Answer, Lost>) {
        if let Some(sender) = self.0.take() {
            // Fails only if the app has closed, and then nobody wants the answer.
            let _ = sender.send(answer);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.send(Err(Lost));
    }
}

pub fn read_drive(session: &Session) -> Answer {
    let profile = &session.roots.user_profile;
    Answer::Drive(disk_of(profile).map(|disk| (check::drive(profile), disk)))
}

pub fn read_clean(session: &Session, reading: u64, ids: &[&str], updates: &Updates) -> Answer {
    let made = SystemTime::now();
    let findings = check::find(&session.roots, ids, |line| {
        updates.send(Answer::Looking {
            reading,
            line: line.to_owned(),
        });
    });
    Answer::Found {
        reading,
        findings,
        made,
    }
}

pub fn read_apps(session: &Session, reading: u64) -> Answer {
    let found = apps::find(session);
    Answer::Apps { reading, found }
}

pub fn read_startup(session: &Session, reading: u64) -> Answer {
    let found = startup::find(session);
    Answer::Startup { reading, found }
}

pub fn read_memory(session: &Session, reading: u64) -> Answer {
    let found = memory::find(session);
    Answer::Memory { reading, found }
}

pub fn read_status(session: &Session, reading: u64) -> Answer {
    let text = status::find(session);
    Answer::Status { reading, text }
}

pub fn read_history(session: &Session, reading: u64) -> Answer {
    let found = history::find(session);
    Answer::History { reading, found }
}

pub fn read_question(session: &Session, reading: u64, plan: &str) -> Answer {
    let found = history::question(session, plan);
    Answer::Question { reading, found }
}

pub fn read_undo(session: &Session, reading: u64, run: &str) -> Answer {
    let found = history::undo(session, run);
    Answer::Undo { reading, found }
}

pub fn read_debloat(session: &Session, reading: u64) -> Answer {
    Answer::Debloat {
        reading,
        settings: list_settings(&session.roots.settings()),
        apps: store_apps(&Packages::at(&session.place)),
    }
}

/// Also those that Windows keeps, which `cclean debloat` leaves out of its list.
fn store_apps(packages: &Packages) -> StoreApps {
    // With a moved state folder there are none.
    if *packages == Packages::None {
        return Ok(Vec::new());
    }
    let installed = packages.list()?;
    Ok(STORE_APPS
        .iter()
        .filter_map(|app| package_of(app, &installed).map(|package| (app, package.removable)))
        .collect())
}

pub fn read_optimise(session: &Session, reading: u64) -> Answer {
    let items = items(session, optimise_selection, &optimise::all_ids());
    Answer::Optimise { reading, items }
}

pub fn make(session: &Session, reading: u64, select: Select, ids: &[String]) -> Answer {
    let made = SystemTime::now();
    let items = items(session, select, ids);
    Answer::Made {
        reading,
        items,
        made,
    }
}

/// The same for the files and folders that are ticked in Explore, as `explore delete` makes them.
pub fn make_deletes(session: &Session, reading: u64, paths: Vec<PathBuf>) -> Answer {
    let made = SystemTime::now();
    let action = ExploreAction::Delete(DeleteArgs { paths });
    let items = explore::selection(&action, session)
        .map(|selection| selection.items)
        .map_err(|err| err.message().to_owned());
    Answer::Made {
        reading,
        items,
        made,
    }
}

fn items(session: &Session, select: Select, ids: &[String]) -> Result<Vec<Item>, String> {
    select(ids, session)
        .map(|selection| selection.items)
        .map_err(|err| err.message().to_owned())
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::{Answer, Jobs, Lost};

    fn wait(jobs: &Jobs) -> Result<Answer, Lost> {
        jobs.received.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    #[test]
    fn a_thread_answers_once() {
        let jobs = Jobs::new();
        jobs.spawn(|_| Answer::Drive(None));
        assert_eq!(wait(&jobs), Ok(Answer::Drive(None)));
        assert_eq!(jobs.next_answer(), None);
    }

    #[test]
    fn a_change_is_waited_for() {
        let mut jobs = Jobs::new();
        jobs.spawn_change(|_| {
            thread::sleep(Duration::from_millis(50));
            Answer::Drive(None)
        });
        jobs.finish_change();
        assert_eq!(jobs.next_answer(), Some(Ok(Answer::Drive(None))));
    }

    #[test]
    fn a_thread_that_panics_is_reported() {
        let jobs = Jobs::new();
        jobs.spawn(|_| panic!("on purpose"));
        assert_eq!(wait(&jobs), Err(Lost));
    }
}
