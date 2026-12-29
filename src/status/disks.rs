//! The physical disks and their health, as the `Storage` module of Windows PowerShell tells them.

use serde::{Deserialize, Serialize};

use crate::approve::launch::run_script;

/// The numbers are read, because the names depend on the type files of PowerShell. One disk per
/// line: `<media type>|<health>|<name>`.
const LIST: &str = "$ErrorActionPreference = 'Stop'
try {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    foreach ($disk in Storage\\Get-PhysicalDisk) {
        $values = $disk.CimInstanceProperties
        [Console]::Out.WriteLine([string]::Join('|', @(
            [int]$values['MediaType'].Value,
            [int]$values['HealthStatus'].Value,
            $disk.FriendlyName)))
    }
} catch {
    [Console]::Error.Write($_.Exception.Message)
    exit 1
}";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Ssd,
    Hdd,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Healthy,
    Warning,
    Unhealthy,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalDisk {
    pub name: String,
    pub kind: Kind,
    pub health: Health,
}

pub(super) fn physical_disks() -> Result<Vec<PhysicalDisk>, String> {
    parse(&run_script(LIST, &[])?)
}

fn parse(said: &str) -> Result<Vec<PhysicalDisk>, String> {
    let disks: Vec<PhysicalDisk> = said
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| parse_line(line).ok_or_else(|| format!("PowerShell said \"{line}\"")))
        .collect::<Result<_, _>>()?;
    // This PC runs from a disk, so an empty list was not read.
    if disks.is_empty() {
        return Err("Windows listed no disk.".to_owned());
    }
    Ok(disks)
}

fn parse_line(line: &str) -> Option<PhysicalDisk> {
    let mut fields = line.trim().splitn(3, '|');
    let kind = match fields.next()?.parse::<u32>().ok()? {
        3 => Kind::Hdd,
        4 => Kind::Ssd,
        _ => Kind::Unknown,
    };
    let health = match fields.next()?.parse::<u32>().ok()? {
        0 => Health::Healthy,
        1 => Health::Warning,
        2 => Health::Unhealthy,
        _ => Health::Unknown,
    };
    Some(PhysicalDisk {
        name: fields.next()?.to_owned(),
        kind,
        health,
    })
}

#[cfg(test)]
mod tests {
    use super::{Health, Kind, parse};

    #[test]
    fn the_numbers_of_windows_become_kind_and_health() {
        let disks = parse("4|0|Fast | one\r\n3|2|Old\r\n0|5|Stick\r\n").unwrap();
        let read: Vec<_> = disks
            .iter()
            .map(|disk| (disk.name.as_str(), disk.kind, disk.health))
            .collect();
        assert_eq!(
            read,
            [
                ("Fast | one", Kind::Ssd, Health::Healthy),
                ("Old", Kind::Hdd, Health::Unhealthy),
                ("Stick", Kind::Unknown, Health::Unknown),
            ]
        );
        assert!(parse("").is_err());
        assert!(parse("SSD|Healthy|x").is_err());
    }
}
