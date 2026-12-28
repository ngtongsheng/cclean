use std::fs;
use std::path::{Path, PathBuf};

use cclean::{CategoryClean, CleanReport, ProtectedPaths, Roots, clean};
use tempfile::TempDir;

struct Fixture {
    dir: TempDir,
    roots: Roots,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let local_appdata = dir.path().join("LocalAppData");
        let user_profile = dir.path().join("UserProfile");
        fs::create_dir_all(&local_appdata).unwrap();
        fs::create_dir_all(&user_profile).unwrap();
        Self {
            dir,
            roots: Roots {
                local_appdata,
                user_profile,
            },
        }
    }

    fn write_local(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.roots.local_appdata, relative, bytes)
    }

    fn write_profile(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.roots.user_profile, relative, bytes)
    }

    fn protected(&self) -> ProtectedPaths {
        ProtectedPaths::from_roots(&self.roots, &[])
    }

    fn clean(&self, ids: &[&str], apply: bool) -> CleanReport {
        clean(&self.roots, &self.protected(), ids, apply).unwrap()
    }
}

fn write_file(base: &Path, relative: &str, bytes: usize) -> PathBuf {
    let path = base.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, vec![b'x'; bytes]).unwrap();
    path
}

fn category<'a>(report: &'a CleanReport, id: &str) -> &'a CategoryClean {
    report
        .categories
        .iter()
        .find(|category| category.id == id)
        .unwrap_or_else(|| panic!("missing category {id}"))
}

#[test]
fn dry_run_plans_without_touching_files() {
    let fixture = Fixture::new();
    let temp_file = fixture.write_local("Temp/a.tmp", 100);
    let temp_nested = fixture.write_local("Temp/sub/b.tmp", 50);
    let crash = fixture.write_local("CrashDumps/a.dmp", 200);
    fixture.write_local("npm-cache/n.bin", 400);

    let report = fixture.clean(&["crashdumps", "temp"], false);

    assert!(!report.applied);
    assert_eq!(report.total_bytes, 350);
    assert_eq!(report.freed_bytes, 0);
    assert!(report.failed.is_empty());
    let ids: Vec<&str> = report
        .categories
        .iter()
        .map(|category| category.id)
        .collect();
    assert_eq!(ids, ["temp", "crashdumps"]);

    let temp = category(&report, "temp");
    assert_eq!(temp.title, "Temp files");
    assert_eq!(temp.kind, cclean::Kind::Safe);
    assert_eq!(temp.bytes, 150);
    assert_eq!(temp.freed_bytes, 0);
    assert_eq!(temp.paths, vec![fixture.roots.local_appdata.join("Temp")]);

    assert_eq!(temp_file.metadata().unwrap().len(), 100);
    assert_eq!(temp_nested.metadata().unwrap().len(), 50);
    assert_eq!(crash.metadata().unwrap().len(), 200);

    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["applied"], false);
    assert_eq!(json["total_bytes"], 350);
    assert_eq!(json["freed_bytes"], 0);
    assert_eq!(json["failed"].as_array().unwrap().len(), 0);
    let json_categories = json["categories"].as_array().unwrap();
    assert_eq!(json_categories.len(), 2);
    assert_eq!(json_categories[0]["id"], "temp");
    assert_eq!(json_categories[0]["title"], "Temp files");
    assert_eq!(json_categories[0]["kind"], "safe");
    assert_eq!(json_categories[0]["bytes"], 150);
    assert_eq!(json_categories[0]["freed_bytes"], 0);
    assert_eq!(json_categories[0]["paths"].as_array().unwrap().len(), 1);
}

#[test]
fn apply_temp_deletes_children_and_keeps_skipped_dirs() {
    let fixture = Fixture::new();
    let temp_root = fixture.roots.local_appdata.join("Temp");
    let a = fixture.write_local("Temp/a.tmp", 100);
    let sub = fixture.write_local("Temp/sub/b.tmp", 50);
    let claude_state = fixture.write_local("Temp/claude/state.json", 1000);
    let claude_deep = fixture.write_local("Temp/claude/nested/deep.bin", 500);
    let opencode = fixture.write_local("Temp/opencode/cache.bin", 2000);

    let report = fixture.clean(&["temp"], true);

    assert!(report.applied);
    assert_eq!(report.total_bytes, 150);
    assert_eq!(report.freed_bytes, 150);
    assert_eq!(category(&report, "temp").freed_bytes, 150);
    assert!(report.failed.is_empty());
    assert!(temp_root.is_dir());
    assert!(!a.exists());
    assert!(!sub.exists());
    assert!(!temp_root.join("sub").exists());
    assert!(claude_state.exists());
    assert!(claude_deep.exists());
    assert!(opencode.exists());
}

#[test]
fn apply_dev_categories_deletes_only_target_and_node_modules() {
    let fixture = Fixture::new();
    let source_a = fixture.write_profile("projects/app/src/main.rs", 33);
    fixture.write_profile("projects/app/Cargo.toml", 0);
    let target_a = fixture.write_profile("projects/app/target/debug/out", 100);
    let modules_a = fixture.write_profile("projects/app/node_modules/pkg/index.js", 200);
    let source_w = fixture.write_profile("worktrees/w/src/lib.rs", 44);
    fixture.write_profile("worktrees/w/x/Cargo.toml", 0);
    let target_w = fixture.write_profile("worktrees/w/x/target/out", 300);
    let modules_w = fixture.write_profile("worktrees/w/node_modules/pkg/a.js", 400);

    let report = fixture.clean(&["node-modules", "cargo-target"], true);

    assert!(report.applied);
    assert_eq!(report.total_bytes, 1000);
    assert_eq!(report.freed_bytes, 1000);
    assert!(report.failed.is_empty());
    let ids: Vec<&str> = report
        .categories
        .iter()
        .map(|category| category.id)
        .collect();
    assert_eq!(ids, ["cargo-target", "node-modules"]);
    assert_eq!(category(&report, "cargo-target").freed_bytes, 400);
    assert_eq!(category(&report, "node-modules").freed_bytes, 600);

    assert!(!target_a.exists());
    assert!(!target_w.exists());
    assert!(!modules_a.exists());
    assert!(!modules_w.exists());
    assert!(
        !fixture
            .roots
            .user_profile
            .join("projects/app/target")
            .exists()
    );
    assert!(
        !fixture
            .roots
            .user_profile
            .join("projects/app/node_modules")
            .exists()
    );
    assert!(source_a.exists());
    assert!(source_w.exists());
}

#[test]
fn protected_paths_cover_profile_dirs_and_system_paths() {
    let fixture = Fixture::new();
    let system = fixture.dir.path().join("Windows");
    let protected = ProtectedPaths::from_roots(&fixture.roots, std::slice::from_ref(&system));

    for name in ["vault", ".ssh", "Pictures", "Documents", "Desktop"] {
        let dir = fixture.roots.user_profile.join(name);
        assert!(protected.protects(&dir), "directory {name}");
        assert!(
            protected.protects(&dir.join("nested/file.txt")),
            "child of {name}"
        );
    }
    assert!(protected.protects(&system));
    assert!(protected.protects(&system.join("System32/driver.sys")));
    assert!(!protected.protects(&fixture.roots.local_appdata.join("Temp/tmp.tmp")));
    assert!(!protected.protects(&fixture.roots.user_profile.join("projects/app")));

    let out_of_vault = fixture
        .roots
        .user_profile
        .join("vault")
        .join("..")
        .join("Temp")
        .join("x.tmp");
    assert!(!protected.protects(&out_of_vault));
    let into_vault = fixture
        .roots
        .user_profile
        .join("Pictures")
        .join("..")
        .join("vault")
        .join("x");
    assert!(protected.protects(&into_vault));

    #[cfg(windows)]
    {
        let upper = PathBuf::from(fixture.roots.user_profile.to_string_lossy().to_uppercase())
            .join("VAULT")
            .join("x");
        assert!(protected.protects(&upper));
    }
}

#[test]
fn from_env_protects_system_locations_when_set() {
    let fixture = Fixture::new();
    let protected = ProtectedPaths::from_env(&fixture.roots);

    assert!(protected.protects(&fixture.roots.user_profile.join("vault")));
    if let Some(system_root) = std::env::var_os("SystemRoot") {
        let root = PathBuf::from(system_root);
        assert!(protected.protects(&root));
        assert!(protected.protects(&root.join("System32")));
    }
    if let Some(system_drive) = std::env::var_os("SystemDrive") {
        let windows_old = format!("{}\\Windows.old", PathBuf::from(system_drive).display());
        assert!(protected.protects(&PathBuf::from(windows_old)));
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        let root = PathBuf::from(program_files);
        assert!(protected.protects(&root.join("some-app")));
    }
    if let Some(program_files_x86) = std::env::var_os("ProgramFiles(x86)") {
        let root = PathBuf::from(program_files_x86);
        assert!(protected.protects(&root.join("some-app")));
    }
}

#[test]
fn apply_refuses_candidates_inside_protected_path() {
    let dir = tempfile::tempdir().unwrap();
    let user_profile = dir.path().join("UserProfile");
    let local_appdata = user_profile.join("vault").join("LocalAppData");
    fs::create_dir_all(&local_appdata).unwrap();
    let roots = Roots {
        local_appdata: local_appdata.clone(),
        user_profile,
    };
    let temp_file = write_file(&local_appdata, "Temp/a.tmp", 100);
    let nested_file = write_file(&local_appdata, "Temp/sub/b.tmp", 50);
    let protected = ProtectedPaths::from_roots(&roots, &[]);

    let report = clean(&roots, &protected, &["temp"], true).unwrap();

    assert!(report.applied);
    assert_eq!(report.total_bytes, 150);
    assert_eq!(report.freed_bytes, 0);
    assert_eq!(category(&report, "temp").freed_bytes, 0);
    assert!(!report.failed.is_empty());
    for failure in &report.failed {
        assert!(
            failure.error.contains("protected"),
            "error for {:?}: {}",
            failure.path,
            failure.error
        );
    }
    assert!(
        report
            .failed
            .iter()
            .any(|failure| failure.path == temp_file)
    );
    assert!(temp_file.exists());
    assert!(nested_file.exists());
}

#[test]
fn unknown_category_id_names_the_id() {
    let fixture = Fixture::new();
    let protected = fixture.protected();

    let error = clean(&fixture.roots, &protected, &["temp", "bogus"], false).unwrap_err();

    assert!(error.to_string().contains("bogus"));
}

#[cfg(windows)]
#[test]
fn apply_overlapping_nested_categories_deletes_once_without_failures() {
    let fixture = Fixture::new();
    fixture.write_profile("projects/a/Cargo.toml", 0);
    let target = fixture.write_profile("projects/a/target/node_modules/pkg/index.js", 300);
    let modules = fixture.write_profile("projects/b/node_modules/target/out.bin", 500);

    let report = fixture.clean(&["cargo-target", "node-modules"], true);

    assert!(report.applied);
    assert_eq!(report.total_bytes, 800);
    assert_eq!(report.freed_bytes, 800);
    assert!(report.failed.is_empty(), "failed: {:?}", report.failed);
    assert_eq!(category(&report, "cargo-target").bytes, 300);
    assert_eq!(category(&report, "cargo-target").freed_bytes, 300);
    assert_eq!(category(&report, "node-modules").bytes, 500);
    assert_eq!(category(&report, "node-modules").freed_bytes, 500);
    assert!(!target.exists());
    assert!(!modules.exists());
    assert!(
        !fixture
            .roots
            .user_profile
            .join("projects/a/target")
            .exists()
    );
    assert!(
        !fixture
            .roots
            .user_profile
            .join("projects/b/node_modules")
            .exists()
    );
}

#[test]
fn apply_temp_rescans_selected_categories_and_keeps_unselected_files() {
    let fixture = Fixture::new();
    let temp = fixture.write_local("Temp/a.tmp", 100);
    let crash = fixture.write_local("CrashDumps/b.dmp", 200);
    fixture.write_profile("projects/app/Cargo.toml", 0);
    let target = fixture.write_profile("projects/app/target/out", 300);

    let report = fixture.clean(&["temp"], true);

    assert!(report.applied);
    let ids: Vec<&str> = report
        .categories
        .iter()
        .map(|category| category.id)
        .collect();
    assert_eq!(ids, ["temp"]);
    assert_eq!(report.total_bytes, 100);
    assert_eq!(report.freed_bytes, 100);
    assert!(report.failed.is_empty());
    assert!(!temp.exists());
    assert!(crash.exists());
    assert!(target.exists());
}

#[cfg(windows)]
fn create_junction(link: &Path, target: &Path) {
    use std::os::windows::process::CommandExt;

    let output = std::process::Command::new("cmd")
        .raw_arg(format!(
            "/C mklink /J \"{}\" \"{}\"",
            link.display(),
            target.display()
        ))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "mklink /J failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(windows)]
#[test]
fn junction_root_is_not_traversed_and_fails() {
    let fixture = Fixture::new();
    let victim = fixture.write_profile("vault/keep.txt", 500);
    let temp_link = fixture.roots.local_appdata.join("Temp");
    create_junction(&temp_link, &fixture.roots.user_profile.join("vault"));

    let report = fixture.clean(&["temp"], true);

    assert!(report.applied);
    assert_eq!(report.total_bytes, 0);
    assert_eq!(report.freed_bytes, 0);
    assert_eq!(category(&report, "temp").freed_bytes, 0);
    assert_eq!(report.failed.len(), 1, "failed: {:?}", report.failed);
    assert_eq!(report.failed[0].path, temp_link);
    assert!(report.failed[0].error.contains("link"));
    assert!(victim.exists());
    assert_eq!(victim.metadata().unwrap().len(), 500);

    fs::remove_dir(&temp_link).unwrap();
}

#[cfg(windows)]
#[test]
fn apply_temp_skips_uppercase_claude_and_opencode_dirs() {
    let fixture = Fixture::new();
    let a = fixture.write_local("Temp/a.tmp", 100);
    let claude = fixture.write_local("Temp/CLAUDE/keep.bin", 1000);
    let opencode = fixture.write_local("Temp/OpenCode/cache.bin", 2000);

    let report = fixture.clean(&["temp"], true);

    assert!(report.applied);
    assert_eq!(report.total_bytes, 100);
    assert_eq!(report.freed_bytes, 100);
    assert!(report.failed.is_empty());
    assert!(!a.exists());
    assert!(claude.exists());
    assert!(opencode.exists());
}

#[cfg(windows)]
#[test]
fn locked_file_fails_and_sibling_is_deleted() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = Fixture::new();
    let locked = fixture.write_local("Temp/locked.bin", 100);
    let sibling = fixture.write_local("Temp/sibling.bin", 40);
    let _handle = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();

    let report = fixture.clean(&["temp"], true);

    assert!(report.applied);
    assert_eq!(report.total_bytes, 140);
    assert_eq!(report.freed_bytes, 40);
    assert_eq!(category(&report, "temp").freed_bytes, 40);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].path, locked);
    assert!(!report.failed[0].error.is_empty());
    assert!(locked.exists());
    assert!(!sibling.exists());
}
