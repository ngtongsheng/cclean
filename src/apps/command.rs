//! Turns the uninstall text of an app into one program with arguments. Starts nothing.
//!
//! The text is free text from the registry, so what is not clearly one program is refused.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use super::registry::AppEntry;
use crate::roots::Roots;

/// One program and its arguments, exactly as the program gets them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallCommand {
    pub program: PathBuf,
    pub arguments: String,
}

impl fmt::Display for UninstallCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\"", self.program.display())?;
        if !self.arguments.is_empty() {
            write!(f, " {}", self.arguments)?;
        }
        Ok(())
    }
}

/// These run what their arguments say, so their path tells nothing about what would happen.
pub(super) const RUNS_OTHER_THINGS: &[&str] = &[
    "bash.exe",
    "cmd.exe",
    "conhost.exe",
    "cscript.exe",
    "explorer.exe",
    "forfiles.exe",
    "mshta.exe",
    "powershell.exe",
    "pwsh.exe",
    "regsvr32.exe",
    "rundll32.exe",
    "wscript.exe",
    "wsl.exe",
];

/// The quiet text of `app` when it can be used, else the normal one. An error is a sentence for
/// a person.
pub fn uninstall_command(app: &AppEntry, roots: &Roots) -> Result<UninstallCommand, String> {
    let mut refused = "it has no uninstall command".to_owned();
    for text in [&app.quiet_uninstall, &app.uninstall].into_iter().flatten() {
        match read(text, app.key(), roots) {
            Ok(command) => return Ok(command),
            Err(why) => refused = why,
        }
    }
    Err(format!(
        "cclean cannot start this uninstaller: {refused}. Remove the app in Windows Settings, \
         Apps, Installed apps."
    ))
}

fn read(text: &str, key: &str, roots: &Roots) -> Result<UninstallCommand, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("its uninstall command is empty".to_owned());
    }
    if let Some((name, arguments)) = known_by_name(text) {
        return match name {
            Known::Msiexec => msiexec(arguments, roots),
            Known::Winget => winget(arguments, key, roots),
        };
    }
    let (program, arguments) = split(text)?;
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    if RUNS_OTHER_THINGS.contains(&name.to_lowercase().as_str()) {
        return Err(format!("{name} runs other programs or scripts"));
    }
    Ok(UninstallCommand {
        program,
        arguments: arguments.to_owned(),
    })
}

enum Known {
    Msiexec,
    Winget,
}

/// The two programs that need no full path. With one, only the name counts: which file runs is
/// never taken from the text.
fn known_by_name(text: &str) -> Option<(Known, &str)> {
    let (program, arguments) = match text.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?,
        None => {
            let lower = text.to_ascii_lowercase();
            let end = exe_ends(&lower).next();
            let end = end.or_else(|| text.find(char::is_whitespace));
            text.split_at(end.unwrap_or(text.len()))
        }
    };
    let name = if is_full_path(program) {
        program.rsplit(['\\', '/']).next()?
    } else {
        program
    };
    let known = match name.to_ascii_lowercase().as_str() {
        "msiexec" | "msiexec.exe" => Known::Msiexec,
        "winget" | "winget.exe" => Known::Winget,
        _ => return None,
    };
    Some((known, arguments.trim()))
}

/// The program is the quoted first part, or else the shortest start that is an `.exe` file.
fn split(text: &str) -> Result<(PathBuf, &str), String> {
    if let Some(rest) = text.strip_prefix('"') {
        let (program, arguments) = rest
            .split_once('"')
            .ok_or("its uninstall command has a quote that does not end")?;
        check_form(program)?;
        if !program.to_ascii_lowercase().ends_with(".exe") {
            return Err(format!("{program} is not an .exe file"));
        }
        let path = PathBuf::from(program);
        if !is_file(&path) {
            return Err(format!("{program} is not there"));
        }
        return Ok((path, arguments.trim()));
    }
    check_form(text)?;
    let lower = text.to_ascii_lowercase();
    exe_ends(&lower)
        .map(|end| text.split_at(end))
        .find(|(program, _)| is_file(Path::new(program)))
        .map(|(program, arguments)| (PathBuf::from(program), arguments.trim()))
        .ok_or_else(|| format!("no .exe file is there for {text}"))
}

/// Where a word that ends in `.exe` ends. ASCII lower case keeps the positions of the text.
fn exe_ends(lower: &str) -> impl Iterator<Item = usize> {
    lower
        .match_indices(".exe")
        .map(|(start, found)| start + found.len())
        .filter(|end| lower[*end..].chars().next().is_none_or(char::is_whitespace))
}

fn check_form(program: &str) -> Result<(), String> {
    if program.starts_with(r"\\") || program.starts_with("//") {
        return Err(format!("{program} is on the network"));
    }
    if !is_full_path(program) {
        return Err(format!(
            "{program} does not start with the full path of a program"
        ));
    }
    Ok(())
}

/// A drive and a folder, as in `C:\\x`.
pub(super) fn is_full_path(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

/// An app alias is a link that only Windows itself can follow, so there the link counts.
fn is_file(path: &Path) -> bool {
    fs::metadata(path)
        .or_else(|_| fs::symlink_metadata(path))
        .is_ok_and(|found| found.is_file())
}

/// Always removes, also when the text says `/I`, which would open the repair.
fn msiexec(arguments: &str, roots: &Roots) -> Result<UninstallCommand, String> {
    let windows = roots
        .windows
        .as_ref()
        .ok_or("the Windows folder is unknown")?;
    let code = msi_code(arguments).ok_or("its msiexec command names no single product code")?;
    Ok(UninstallCommand {
        program: windows.join(r"System32\msiexec.exe"),
        arguments: format!("/X{code} /passive /norestart"),
    })
}

/// The code after `/I` or `/X`, joined to it or as the next word. `None` also for two codes.
fn msi_code(arguments: &str) -> Option<String> {
    let mut words = arguments.split_whitespace().peekable();
    let mut code: Option<String> = None;
    while let Some(word) = words.next() {
        let Some(switch) = word.strip_prefix(['/', '-']) else {
            continue;
        };
        let lower = switch.to_ascii_lowercase();
        let Some(name) = ["uninstall", "package", "x", "i"]
            .into_iter()
            .find(|name| lower.starts_with(name))
        else {
            continue;
        };
        let joined = &switch[name.len()..];
        let value = if joined.is_empty() {
            words.peek().copied().unwrap_or_default()
        } else {
            joined
        };
        let value = value.trim_matches('"');
        if !is_guid(value) {
            continue;
        }
        let value = value.to_ascii_uppercase();
        if code.as_ref().is_some_and(|code| *code != value) {
            return None;
        }
        code = Some(value);
    }
    code
}

/// `{8-4-4-4-12}` hexadecimal digits.
pub(super) fn is_guid(text: &str) -> bool {
    text.len() == 38
        && text.char_indices().all(|(at, letter)| match at {
            0 => letter == '{',
            37 => letter == '}',
            9 | 14 | 19 | 24 => letter == '-',
            _ => letter.is_ascii_hexdigit(),
        })
}

fn winget(arguments: &str, key: &str, roots: &Roots) -> Result<UninstallCommand, String> {
    let words: Vec<&str> = arguments
        .split_whitespace()
        .map(|word| word.trim_matches('"'))
        .collect();
    let code = words
        .iter()
        .position(|word| word.eq_ignore_ascii_case("--product-code"))
        .and_then(|at| words.get(at + 1))
        .filter(|_| words[0].eq_ignore_ascii_case("uninstall"))
        .ok_or("its winget command names no product code")?;
    if *code != key {
        return Err(format!("its winget command is for {code}, not for {key}"));
    }
    // It becomes an argument without quotes, and must not read as an option.
    let is_plain = !code.starts_with('-')
        && code
            .chars()
            .all(|letter| letter.is_alphanumeric() || "-_.+{}".contains(letter));
    if !is_plain {
        return Err(format!("the product code {code} is not a plain word"));
    }
    Ok(UninstallCommand {
        program: roots
            .local_appdata
            .join(r"Microsoft\WindowsApps\winget.exe"),
        arguments: format!(
            "uninstall --product-code {code} --exact --silent --disable-interactivity \
             --accept-source-agreements"
        ),
    })
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use tempfile::TempDir;

    use super::{AppEntry, UninstallCommand, uninstall_command};
    use crate::apps::AppRegistry;
    use crate::recycle_bin::RecycleBin;
    use crate::roots::Roots;

    const CODE: &str = "{ECB4BDD1-984C-9F25-299C-A9EF75C14197}";
    const GITLEAKS: &str = "Gitleaks.Gitleaks_Microsoft.Winget.Source_8wekyb3d8bbwe";

    struct Pc {
        dir: TempDir,
    }

    impl Pc {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
            }
        }

        /// The full path of a new file.
        fn file(&self, path: &str) -> String {
            let path = self.dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "").unwrap();
            path.to_str().unwrap().to_owned()
        }

        fn roots(&self) -> Roots {
            let at = |name: &str| self.dir.path().join(name);
            Roots {
                local_appdata: at("Local"),
                roaming_appdata: at("Roaming"),
                user_profile: at("Profile"),
                downloads: at("Downloads"),
                recycle_bin: RecycleBin::None,
                windows: Some(at("Windows")),
                program_data: None,
                state: None,
                processes: crate::models::running_model_paths,
                apps: AppRegistry::None,
            }
        }

        fn read_both(
            &self,
            quiet: Option<&str>,
            normal: Option<&str>,
        ) -> Result<UninstallCommand, String> {
            let app = AppEntry {
                id: format!("user/{GITLEAKS}"),
                uninstall: normal.map(str::to_owned),
                quiet_uninstall: quiet.map(str::to_owned),
                ..AppEntry::default()
            };
            uninstall_command(&app, &self.roots())
        }

        fn read(&self, text: &str) -> Result<UninstallCommand, String> {
            self.read_both(None, Some(text))
        }

        fn refused(&self, text: &str) -> String {
            let error = self.read(text).expect_err(text);
            assert!(error.contains("Windows Settings"), "{error}");
            error
        }
    }

    fn command(program: impl AsRef<Path>, arguments: &str) -> UninstallCommand {
        UninstallCommand {
            program: PathBuf::from(program.as_ref()),
            arguments: arguments.to_owned(),
        }
    }

    #[test]
    fn a_quoted_program_keeps_its_arguments() {
        let pc = Pc::new();
        let git = pc.file(r"Program Files\Git\unins001.exe");
        assert_eq!(
            pc.read(&format!(r#""{git}" /SILENT"#)),
            Ok(command(&git, "/SILENT"))
        );
        assert_eq!(pc.read(&format!(r#""{git}""#)), Ok(command(&git, "")));

        let hotkey = pc.file(r"AutoHotkey\UX\AutoHotkeyUX.exe");
        let rest = r#""C:\x y\install.ahk" /uninstall /silent"#;
        assert_eq!(
            pc.read(&format!(r#""{hotkey}" {rest}"#)),
            Ok(command(&hotkey, rest))
        );

        let python = pc.file(r"WindowsApps\Python_1\pymanager.exe");
        let rest = r#"uninstall --yes --by-id "pythoncore-3.14-64""#;
        assert_eq!(
            pc.read(&format!(r#""{python}" {rest}"#)),
            Ok(command(&python, rest))
        );
    }

    #[test]
    fn blanks_without_quotes_belong_to_the_path() {
        let pc = Pc::new();
        for path in [
            r"Program Files\GIGABYTE\Control Center\uninst.exe",
            r"Program Files (x86)\Steam\uninstall.EXE",
            r"Müller\a.exe b\uninst.exe",
        ] {
            let program = pc.file(path);
            assert_eq!(pc.read(&program), Ok(command(&program, "")));
            assert_eq!(
                pc.read(&format!("{program}  /S x.exe")),
                Ok(command(&program, "/S x.exe"))
            );
        }
    }

    #[test]
    fn script_signs_stay_as_they_are() {
        let pc = Pc::new();
        let program = pc.file("un.exe");
        let rest = r#"/D="a b" $(calc); 'x' | & %TEMP%"#;
        assert_eq!(
            pc.read(&format!(r#""{program}" {rest}"#)),
            Ok(command(&program, rest))
        );
    }

    #[test]
    fn an_msi_app_is_removed_whatever_the_text_says() {
        let pc = Pc::new();
        let wanted = command(
            pc.dir.path().join(r"Windows\System32\msiexec.exe"),
            &format!("/X{CODE} /passive /norestart"),
        );
        for text in [
            format!("MsiExec.exe /I{CODE}"),
            format!("MsiExec.exe /X{CODE}"),
            format!("msiexec /qb /x {}", CODE.to_lowercase()),
            format!(r#""C:\Windows\System32\msiexec.exe" /uninstall "{CODE}" /qn"#),
        ] {
            assert_eq!(pc.read(&text), Ok(wanted.clone()), "{text}");
        }
    }

    #[test]
    fn an_msi_text_without_one_code_is_refused() {
        let pc = Pc::new();
        let other = CODE.replace('E', "F");
        for text in [
            "MsiExec.exe".to_owned(),
            "MsiExec.exe /X".to_owned(),
            r"MsiExec.exe /X C:\x.msi".to_owned(),
            "MsiExec.exe /X{ECB4BDD1}".to_owned(),
            format!("MsiExec.exe {CODE}"),
            format!("MsiExec.exe /X{CODE} /X{other}"),
        ] {
            assert!(pc.refused(&text).contains("product code"), "{text}");
        }
    }

    #[test]
    fn winget_removes_only_the_app_of_the_entry() {
        let pc = Pc::new();
        assert_eq!(
            pc.read(&format!("winget uninstall --product-code {GITLEAKS}")),
            Ok(command(
                pc.dir
                    .path()
                    .join(r"Local\Microsoft\WindowsApps\winget.exe"),
                &format!(
                    "uninstall --product-code {GITLEAKS} --exact --silent \
                     --disable-interactivity --accept-source-agreements"
                ),
            ))
        );
        let other = pc.refused("winget uninstall --product-code Other.App");
        assert!(other.contains("Other.App"), "{other}");
        for text in [
            "winget".to_owned(),
            "winget uninstall --id Other.App".to_owned(),
            format!("winget install --product-code {GITLEAKS}"),
        ] {
            assert!(pc.refused(&text).contains("no product code"), "{text}");
        }
    }

    #[test]
    fn what_is_no_program_on_this_pc_is_refused() {
        let pc = Pc::new();
        let script = pc.file("un.cmd");
        let glued = format!("{}/S", pc.file("glued.exe"));
        for text in [
            "",
            "  ",
            "\"",
            r#""C:\not ended.exe"#,
            r"C:\not\there\uninstall.exe /S",
            r#""C:\not\there\uninstall.exe" /S"#,
            "uninstall.exe /S",
            r"..\uninstall.exe",
            r"C:uninstall.exe",
            r"\uninstall.exe",
            r"\\server\share\uninstall.exe",
            r#""\\?\C:\x\uninstall.exe""#,
            r"%ProgramFiles%\x\uninstall.exe",
            "cmd /c del x",
            "cmd.exe /c msiexec.exe /x",
            r"rundll32.exe C:\x.dll,Uninstall",
            "powershell -Command x",
            "steam://uninstall/1",
            script.as_str(),
            glued.as_str(),
        ] {
            pc.refused(text);
        }
        let folder = pc.dir.path().join("folder.exe");
        fs::create_dir(&folder).unwrap();
        pc.refused(folder.to_str().unwrap());
    }

    #[test]
    fn a_program_that_runs_other_things_is_refused_with_its_full_path_too() {
        let pc = Pc::new();
        for name in ["cmd.exe", "RunDll32.exe", "powershell.exe"] {
            let program = pc.file(&format!(r"System32\{name}"));
            assert!(pc.refused(&format!("{program} /x")).contains(name));
            assert!(pc.refused(&format!(r#""{program}" /x"#)).contains(name));
        }
    }

    #[test]
    fn the_quiet_text_goes_first_and_falls_back() {
        let pc = Pc::new();
        let program = pc.file("un.exe");
        let quiet = format!("{program} /S");
        assert_eq!(
            pc.read_both(Some(&quiet), Some(&program)),
            Ok(command(&program, "/S"))
        );
        assert_eq!(
            pc.read_both(Some("cmd /c x"), Some(&program)),
            Ok(command(&program, ""))
        );
        assert_eq!(
            pc.read_both(Some(&quiet), None),
            Ok(command(&program, "/S"))
        );
        assert!(pc.read_both(None, None).is_err());
    }

    /// Only looks at the link; winget does not run.
    #[test]
    fn an_app_alias_counts_as_a_file() {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let alias = PathBuf::from(local).join(r"Microsoft\WindowsApps\winget.exe");
        if fs::symlink_metadata(&alias).is_ok() {
            assert!(super::is_file(&alias));
        }
    }
}
