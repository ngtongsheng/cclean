//! What in a status needs attention, the most serious first. No disk and no clock is read here.

use serde::Serialize;

use super::Parts;
use super::disks::{Health, PhysicalDisk};
use crate::disk::Drive;

/// From this much on, cleaning is worth it.
const WORTH_CLEANING: u64 = 1 << 30;
/// More entries than this at startup make signing in slow.
const MANY_STARTUP: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub id: &'static str,
    pub text: String,
    /// The cclean command that helps, when there is one.
    pub command: Option<&'static str>,
}

pub fn findings(parts: &Parts) -> Vec<Finding> {
    let bad: Vec<&PhysicalDisk> = parts
        .disks
        .iter()
        .flatten()
        .filter(|disk| disk.health != Health::Healthy)
        .collect();
    let full: Vec<&Drive> = parts
        .drives
        .iter()
        .flatten()
        .filter(|drive| below_a_tenth(drive.available_bytes, drive.total_bytes))
        .collect();
    let found = [
        bad.first().map(|disk| Finding {
            id: "disk-health",
            text: format!(
                "Disk not healthy: {}{}. Back up your files",
                short(&disk.name),
                and_more(bad.len())
            ),
            command: None,
        }),
        full.first().map(|drive| Finding {
            id: "drive-space",
            text: format!(
                "Under 10 % free on {}{}",
                short(&drive.label()),
                and_more(full.len())
            ),
            command: Some("cclean check"),
        }),
        (parts.restart_pending == Some(true)).then(|| Finding {
            id: "restart-pending",
            text: "Windows waits for a restart".to_owned(),
            command: None,
        }),
        parts
            .memory
            .filter(|memory| below_a_tenth(memory.available_bytes, memory.total_bytes))
            .map(|_| Finding {
                id: "memory",
                text: "Under 10 % of the memory is free".to_owned(),
                command: Some("cclean memory"),
            }),
        parts
            .free_to_clean_bytes
            .filter(|bytes| *bytes >= WORTH_CLEANING)
            .map(|_| Finding {
                id: "free-to-clean",
                text: "1 GB or more is free to clean".to_owned(),
                command: Some("cclean run"),
            }),
        parts
            .startup
            .filter(|startup| startup.on > MANY_STARTUP)
            .map(|startup| Finding {
                id: "startup",
                text: format!("{} programs start at sign-in", startup.on),
                command: Some("cclean startup"),
            }),
    ];
    found.into_iter().flatten().collect()
}

fn below_a_tenth(available: u64, total: u64) -> bool {
    u128::from(available) * 10 < u128::from(total)
}

/// Short enough that a finding stays on one line.
fn short(name: &str) -> String {
    name.chars()
        .filter(|letter| !letter.is_control())
        .take(24)
        .collect()
}

fn and_more(count: usize) -> String {
    match count {
        0 | 1 => String::new(),
        count => format!(" and {} more", count - 1),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::disks::Kind;
    use super::super::{Memory, StartupCount};
    use super::*;

    fn ids(parts: &Parts) -> Vec<&'static str> {
        findings(parts).iter().map(|finding| finding.id).collect()
    }

    fn drive(available_bytes: u64) -> Parts {
        Parts {
            drives: Some(vec![Drive {
                path: PathBuf::from(r"C:\"),
                total_bytes: 1000,
                available_bytes,
            }]),
            ..Parts::default()
        }
    }

    fn disk(health: Health) -> Parts {
        Parts {
            disks: Some(vec![PhysicalDisk {
                name: "NVMe".to_owned(),
                kind: Kind::Ssd,
                health,
            }]),
            ..Parts::default()
        }
    }

    fn memory(available_bytes: u64) -> Parts {
        Parts {
            memory: Some(Memory {
                total_bytes: 1000,
                available_bytes,
            }),
            ..Parts::default()
        }
    }

    fn cleaning(bytes: u64) -> Parts {
        Parts {
            free_to_clean_bytes: Some(bytes),
            ..Parts::default()
        }
    }

    fn startup(on: usize) -> Parts {
        Parts {
            startup: Some(StartupCount { on, off: 50 }),
            ..Parts::default()
        }
    }

    #[test]
    fn each_finding_starts_just_past_its_limit() {
        assert!(ids(&disk(Health::Healthy)).is_empty());
        for health in [Health::Warning, Health::Unhealthy, Health::Unknown] {
            assert_eq!(ids(&disk(health)), ["disk-health"]);
        }
        assert!(ids(&drive(100)).is_empty());
        assert_eq!(ids(&drive(99)), ["drive-space"]);
        let restart = |pending| Parts {
            restart_pending: Some(pending),
            ..Parts::default()
        };
        assert!(ids(&restart(false)).is_empty());
        assert_eq!(ids(&restart(true)), ["restart-pending"]);
        assert!(ids(&memory(100)).is_empty());
        assert_eq!(ids(&memory(99)), ["memory"]);
        assert!(ids(&cleaning(WORTH_CLEANING - 1)).is_empty());
        assert_eq!(ids(&cleaning(WORTH_CLEANING)), ["free-to-clean"]);
        assert!(ids(&startup(10)).is_empty());
        assert_eq!(ids(&startup(11)), ["startup"]);
    }

    #[test]
    fn the_most_serious_is_first_and_unread_parts_say_nothing() {
        assert!(ids(&Parts::default()).is_empty());
        let all = Parts {
            disks: disk(Health::Warning).disks,
            drives: drive(0).drives,
            restart_pending: Some(true),
            memory: memory(0).memory,
            free_to_clean_bytes: Some(WORTH_CLEANING),
            startup: startup(11).startup,
            power_plan: None,
        };
        assert_eq!(
            ids(&all),
            [
                "disk-health",
                "drive-space",
                "restart-pending",
                "memory",
                "free-to-clean",
                "startup"
            ]
        );
    }
}
