//! Work in threads of its own, so that the keys always answer. Each thread may tell how far it is
//! and answers once at its end.

use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use cclean::{Disk, Findings, disk_of};

use crate::cli::session::Session;
use crate::cli::{check, selection};

/// What a thread hands back. `reading` says for which screen it worked.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// The drive of the user profile and its name, or `None` when it cannot be read.
    Drive(Option<(String, Disk)>),
    /// How far a reading is.
    Looking { reading: u64, line: String },
    /// What there is to clean.
    Found { reading: u64, findings: Findings },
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

    fn send(&self, answer: Answer) {
        // Fails only if the app has closed, and then nobody wants the answer.
        let _ = self.0.send(Ok(answer));
    }
}

pub struct Jobs {
    sender: Sender<Result<Answer, Lost>>,
    received: Receiver<Result<Answer, Lost>>,
}

impl Jobs {
    pub fn new() -> Self {
        let (sender, received) = mpsc::channel();
        Self { sender, received }
    }

    pub fn spawn(&self, work: impl FnOnce(&Updates) -> Answer + Send + 'static) {
        let updates = Updates(self.sender.clone());
        let mut reply = Reply(Some(self.sender.clone()));
        thread::spawn(move || reply.send(Ok(work(&updates))));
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

pub fn read_clean(session: &Session, reading: u64, updates: &Updates) -> Answer {
    let findings = check::find(&session.roots, &selection::clean_ids(), |line| {
        updates.send(Answer::Looking {
            reading,
            line: line.to_owned(),
        });
    });
    Answer::Found { reading, findings }
}

#[cfg(test)]
mod tests {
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
    fn a_thread_that_panics_is_reported() {
        let jobs = Jobs::new();
        jobs.spawn(|_| panic!("on purpose"));
        assert_eq!(wait(&jobs), Err(Lost));
    }
}
