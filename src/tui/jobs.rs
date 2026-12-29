//! Work in threads of its own, so that the keys always answer. Each thread answers once.

use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use cclean::{Disk, Roots, disk_of};

use crate::cli::check;

/// What a thread hands back.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// The drive of the user profile and its name, or `None` when it cannot be read.
    Drive(Option<(String, Disk)>),
}

/// A thread ended without an answer.
#[derive(Debug, PartialEq, Eq)]
pub struct Lost;

impl fmt::Display for Lost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a background task ended without an answer")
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

    pub fn spawn(&self, work: impl FnOnce() -> Answer + Send + 'static) {
        let mut reply = Reply(Some(self.sender.clone()));
        thread::spawn(move || reply.send(Ok(work())));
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

pub fn read_drive() -> Answer {
    let drive = Roots::from_env().ok().and_then(|roots| {
        let disk = disk_of(&roots.user_profile)?;
        Some((check::drive(&roots.user_profile), disk))
    });
    Answer::Drive(drive)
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
        jobs.spawn(|| Answer::Drive(None));
        assert_eq!(wait(&jobs), Ok(Answer::Drive(None)));
        assert_eq!(jobs.next_answer(), None);
    }

    #[test]
    fn a_thread_that_panics_is_reported() {
        let jobs = Jobs::new();
        jobs.spawn(|| panic!("on purpose"));
        assert_eq!(wait(&jobs), Err(Lost));
    }
}
