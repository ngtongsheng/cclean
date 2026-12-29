//! The Store packages of the user. No other file lists or removes them.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::store_apps::StoreApp;
use crate::approve::Place;
use crate::approve::launch::{Ended, run_and_wait, run_script};
use crate::apps::write_down;

const STAND_IN: &str = "stand-ins/store-apps.txt";
/// The Store ids that a test home does not install, one per line.
const REFUSED_STAND_IN: &str = "stand-ins/store-refused.txt";

/// How long to wait for one app to be installed.
const INSTALL_LIMIT: Duration = Duration::from_secs(15 * 60);
const BETWEEN_LOOKS: Duration = Duration::from_secs(5);

/// How long to wait for Windows to remove one app.
const LIMIT: Duration = Duration::from_secs(5 * 60);

const PACKAGE: &str = "CCLEAN_PACKAGE";
const WAIT: &str = "CCLEAN_WAIT";

/// One line for each package. `Main` leaves out frameworks and resources.
const LIST: &str = "$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
try {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    foreach ($package in Appx\\Get-AppxPackage -PackageTypeFilter Main) {
        # Without its own brackets PowerShell takes the commas as more arguments of the call.
        [Console]::Out.WriteLine(('{0}|{1}|{2}' -f $package.PackageFamilyName,
            $package.PackageFullName, ($package.NonRemovable -or $package.IsFramework)))
    }
} catch {
    [Console]::Error.Write($_.Exception.Message)
    exit 1
}";

const REMOVE: &str = "Appx\\Remove-AppxPackage -Package $env:CCLEAN_PACKAGE";

/// Which packages this call works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packages {
    /// A moved state folder.
    None,
    Pc,
    /// Stand-ins in this test home. No PowerShell starts.
    TestHome(PathBuf),
}

/// A package that is installed for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub family: String,
    /// The family with the version and the kind of processor, so an update changes it.
    pub full_name: String,
    /// Windows lets a person remove it.
    pub removable: bool,
}

impl Packages {
    pub fn at(place: &Place) -> Self {
        match place {
            Place::Pc => Self::Pc,
            Place::TestHome(home) => Self::TestHome(home.clone()),
            Place::MovedState => Self::None,
        }
    }

    /// An error is a sentence for a person.
    pub fn list(&self) -> Result<Vec<Package>, String> {
        match self {
            Self::None => {
                Err("with a moved state folder cclean leaves the Store apps alone".to_owned())
            }
            Self::Pc => run_script(LIST, &[]).and_then(|said| listed(&said)),
            Self::TestHome(home) => {
                let text = stand_ins(home)?;
                Ok(text
                    .lines()
                    .filter_map(stand_in)
                    .map(|(it, _)| it)
                    .collect())
            }
        }
    }

    /// Installs `app` from the Store with `winget` and waits until its family is listed. An error is
    /// a sentence of one line for a person.
    pub(crate) fn install(&self, app: &StoreApp, winget: &Path) -> Result<(), String> {
        let Some(id) = app.store_id else {
            return Err("The Store no longer has the app, so it cannot come back.".to_owned());
        };
        let arguments = format!(
            "install --id {id} --source msstore --exact --silent --accept-package-agreements \
             --accept-source-agreements --disable-interactivity"
        );
        let started = Instant::now();
        let mut ended_well = false;
        let why = match self {
            Self::None => return self.list().map(drop),
            Self::Pc => match run_and_wait(winget, &arguments, INSTALL_LIMIT) {
                Ok(Ended::Code(0) | Ended::UnknownCode) => {
                    ended_well = true;
                    "winget ended, but the app is not there.".to_owned()
                }
                Ok(Ended::Code(code)) => format!("winget ended with code {code:#010x}."),
                Ok(Ended::StillRunning) => {
                    "winget still works on it, and cclean stopped waiting after 15 minutes."
                        .to_owned()
                }
                Ok(Ended::Declined) => {
                    "The admin prompt was declined, so nothing was installed.".to_owned()
                }
                Err(why) => why,
            },
            Self::TestHome(home) => match install_stand_in(home, app.family, id, &arguments) {
                Ok(()) => "The app is not there.".to_owned(),
                Err(why) => why,
            },
        };
        loop {
            match self.list() {
                Ok(now) if package_of(app, &now).is_some() => return Ok(()),
                Ok(_) if ended_well && started.elapsed() < INSTALL_LIMIT => sleep(BETWEEN_LOOKS),
                Ok(_) => return Err(in_one_line(&why)),
                Err(err) => {
                    return Err(in_one_line(&format!(
                        "It is unclear whether the app is there: {err}"
                    )));
                }
            }
        }
    }

    /// Removes `package` for this user and looks whether its family is gone. An error is a
    /// sentence of one line for a person.
    pub(crate) fn remove(&self, package: &Package) -> Result<(), String> {
        let name = &package.full_name;
        if !is_package_name(name) {
            return Err(format!("\"{name}\" is no name of a package."));
        }
        let why = match self {
            Self::None => return self.list().map(drop),
            Self::Pc => match wait_for(REMOVE, name, LIMIT) {
                Ok(true) => "Windows gave no error, but the app is still there.".to_owned(),
                Ok(false) => {
                    "Windows still works on it, and cclean stopped waiting after 5 minutes."
                        .to_owned()
                }
                Err(why) => why,
            },
            Self::TestHome(home) => match remove_stand_in(home, name) {
                Ok(()) => "The app is still there.".to_owned(),
                Err(why) => why,
            },
        };
        match self.list() {
            Ok(now) if !now.iter().any(|it| is_family(&it.family, &package.family)) => Ok(()),
            Ok(_) => Err(in_one_line(&why)),
            Err(err) => Err(in_one_line(&format!(
                "It is unclear whether the app is gone: {err}"
            ))),
        }
    }
}

/// The package of `app` among `packages`.
pub fn package_of<'a>(app: &StoreApp, packages: &'a [Package]) -> Option<&'a Package> {
    packages
        .iter()
        .find(|package| is_family(&package.family, app.family))
}

fn is_family(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

/// Reads what `LIST` wrote. A line that is not as expected makes the whole list unusable: a missing
/// app would look removed.
fn listed(said: &str) -> Result<Vec<Package>, String> {
    said.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let parts: Vec<&str> = line.split('|').collect();
            match parts[..] {
                [family, full_name, kept @ ("True" | "False")] => Ok(Package {
                    family: family.to_owned(),
                    full_name: full_name.to_owned(),
                    removable: kept == "False",
                }),
                _ => Err(format!("Windows gave an unknown answer: {line}")),
            }
        })
        .collect()
}

/// Does `work` with `package` in the environment, and says whether it came to its end in time.
/// After that the PowerShell that waited ends. Windows removes a package in a service of its own,
/// which nothing here stops.
fn wait_for(work: &str, package: &str, limit: Duration) -> Result<bool, String> {
    let script = format!(
        "$ErrorActionPreference = 'Stop'
try {{
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    $shell = [PowerShell]::Create().AddScript({{
        $ErrorActionPreference = 'Stop'
        $ProgressPreference = 'SilentlyContinue'
        {work}
    }})
    $going = $shell.BeginInvoke()
    if ($going.AsyncWaitHandle.WaitOne([int]$env:CCLEAN_WAIT)) {{
        [void]$shell.EndInvoke($going)
        [Console]::Out.Write('ended')
    }} else {{
        [Console]::Out.Write('running')
        [Environment]::Exit(0)
    }}
}} catch {{
    [Console]::Error.Write($_.Exception.GetBaseException().Message)
    exit 1
}}"
    );
    let limit = limit.as_millis().min(i32::MAX.unsigned_abs().into());
    let said = run_script(
        &script,
        &[
            (PACKAGE, package.as_ref()),
            (WAIT, limit.to_string().as_ref()),
        ],
    )?;
    Ok(said.trim() == "ended")
}

/// The letters that a full name can have, so that it is never a pattern or more than one name.
fn is_package_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '-' | '_' | '~'))
}

fn in_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn stand_ins(home: &Path) -> Result<String, String> {
    let path = home.join(STAND_IN);
    match fs::read_to_string(&path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(String::new()),
        read => read.map_err(|err| format!("{}: {err}", path.display())),
    }
}

/// The package of a line, and whether it stays when it is removed.
fn stand_in(line: &str) -> Option<(Package, bool)> {
    let line = line.trim();
    let (full_name, stays) = match line.strip_suffix("=stays") {
        Some(full_name) => (full_name, true),
        None => (line, false),
    };
    // Name, version, processor, resource, publisher.
    let (name, _) = full_name.split_once('_')?;
    let (_, publisher) = full_name.rsplit_once('_')?;
    let package = Package {
        family: format!("{name}_{publisher}"),
        full_name: full_name.to_owned(),
        removable: true,
    };
    Some((package, stays))
}

/// Adds the line of the app, unless the test home refuses its Store id.
fn install_stand_in(home: &Path, family: &str, id: &str, arguments: &str) -> Result<(), String> {
    write_down(&format!("winget {arguments}"), home)
        .map_err(|err| format!("The command could not be written down: {err}"))?;
    let refused = fs::read_to_string(home.join(REFUSED_STAND_IN)).unwrap_or_default();
    if refused.lines().any(|line| line.trim() == id) {
        return Err("winget could not install the app.".to_owned());
    }
    let (name, publisher) = family
        .split_once('_')
        .ok_or("The family has no publisher.")?;
    let mut lines: Vec<String> = stand_ins(home)?.lines().map(str::to_owned).collect();
    lines.push(format!("{name}_1.0.0.0_neutral__{publisher}"));
    let path = home.join(STAND_IN);
    fs::write(&path, lines.join("\n")).map_err(|err| format!("{}: {err}", path.display()))
}

fn remove_stand_in(home: &Path, full_name: &str) -> Result<(), String> {
    write_down(&format!("Remove-AppxPackage -Package {full_name}"), home)
        .map_err(|err| format!("The command could not be written down: {err}"))?;
    let mut left = String::new();
    for line in stand_ins(home)?.lines() {
        match stand_in(line) {
            Some((package, stays)) if package.full_name == full_name => {
                if stays {
                    return Err("Windows cannot remove the app.".to_owned());
                }
            }
            _ => {
                left.push_str(line);
                left.push('\n');
            }
        }
    }
    let path = home.join(STAND_IN);
    fs::write(&path, left).map_err(|err| format!("{}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{Package, in_one_line, is_package_name, listed, package_of};
    use crate::debloat::store_app;

    const PHONE: &str = "Microsoft.YourPhone_1.2.3.0_x64__8wekyb3d8bbwe";

    #[test]
    fn a_package_that_windows_keeps_is_not_removable() {
        let said = format!(
            "microsoft.yourphone_8WEKYB3D8BBWE|{PHONE}|False\r\n\
             Microsoft.GetHelp_8wekyb3d8bbwe|Microsoft.GetHelp_1_x64__8wekyb3d8bbwe|True\r\n"
        );
        let packages = listed(&said).unwrap();

        let phone = package_of(store_app("phone-link").unwrap(), &packages).unwrap();
        assert_eq!(phone.full_name, PHONE);
        assert!(phone.removable);
        let help = package_of(store_app("get-help").unwrap(), &packages).unwrap();
        assert!(!help.removable);
        assert_eq!(package_of(store_app("teams").unwrap(), &packages), None);
    }

    #[test]
    fn an_answer_that_is_not_understood_is_no_list() {
        for said in ["Microsoft.GetHelp", "a|b", "a|b|maybe", "a|b|True|c"] {
            assert!(listed(said).is_err(), "{said}");
        }
        assert_eq!(listed("\r\n"), Ok(Vec::<Package>::new()));
    }

    #[test]
    fn only_the_letters_of_a_package_name_are_taken() {
        assert!(is_package_name(PHONE));
        assert!(is_package_name("A.B-c_1.0_neutral_~_8wekyb3d8bbwe"));
        for name in ["", "*", "a b", "a;b", "$a", "a'b", "a,b", "a?", "\u{e4}"] {
            assert!(!is_package_name(name), "{name:?}");
        }
    }

    #[test]
    fn an_error_of_windows_becomes_one_line() {
        assert_eq!(in_one_line(" a\r\n\r\n  b\tc\n"), "a b c");
    }

    /// The wait around the removal, with harmless work in its place.
    #[cfg(windows)]
    #[test]
    fn work_is_waited_for_and_left_alone_when_the_time_is_over() {
        use std::time::{Duration, Instant};

        use super::wait_for;

        let long = Duration::from_secs(60);
        let named = format!("if ($env:CCLEAN_PACKAGE -ne '{PHONE}') {{ throw 'other name' }}");
        assert_eq!(wait_for(&named, PHONE, long), Ok(true));
        let failed = "Microsoft.PowerShell.Management\\Get-Item -LiteralPath 'Env:no such'";
        let error = wait_for(failed, PHONE, long).unwrap_err();
        assert!(error.contains("no such"), "{error}");

        let started = Instant::now();
        let sleep = "[Threading.Thread]::Sleep(50000)";
        assert_eq!(
            wait_for(sleep, PHONE, Duration::from_millis(100)),
            Ok(false)
        );
        assert!(started.elapsed() < Duration::from_secs(40));
    }
}
