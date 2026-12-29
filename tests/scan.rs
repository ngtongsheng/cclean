use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use cclean::{Approval, Findings, Item, Roots, find_items, listed_targets};
use shared_roots::roots;
use tempfile::TempDir;

#[path = "common/git.rs"]
mod git;
#[path = "common/roots.rs"]
mod shared_roots;

/// The findings of all targets, summed per target.
struct Report {
    total_bytes: u64,
    skipped_dirs: u64,
    categories: Vec<Category>,
}

struct Category {
    id: &'static str,
    bytes: u64,
    paths: Vec<PathBuf>,
}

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
            roots: roots(local_appdata, user_profile),
        }
    }

    fn write_local(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.roots.local_appdata, relative, bytes)
    }

    fn write_roaming(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.roots.roaming_appdata, relative, bytes)
    }

    fn write_profile(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.roots.user_profile, relative, bytes)
    }

    fn scan(&self) -> Report {
        let ids: Vec<&str> = listed_targets().map(|target| target.id).collect();
        let findings = find_items(&self.roots, &ids, SystemTime::now(), |_| {});
        let categories: Vec<Category> = listed_targets()
            .map(|target| {
                let found = items(&findings, target.id);
                Category {
                    id: target.id,
                    bytes: found.iter().map(|item| item.bytes).sum(),
                    paths: found.iter().map(|item| item.path.clone()).collect(),
                }
            })
            .collect();
        Report {
            total_bytes: findings.items.iter().map(|item| item.bytes).sum(),
            skipped_dirs: findings.skipped_dirs,
            categories,
        }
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

fn category<'a>(report: &'a Report, id: &str) -> &'a Category {
    report
        .categories
        .iter()
        .find(|category| category.id == id)
        .unwrap_or_else(|| panic!("missing category {id}"))
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + DAY * 20_000
}

fn set_age(path: &Path, age: Duration) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(now() - age).unwrap();
}

fn items<'a>(findings: &'a Findings, target: &str) -> Vec<&'a Item> {
    findings
        .items
        .iter()
        .filter(|item| item.target == target)
        .collect()
}

#[test]
fn newest_file_decides_whether_build_output_is_free() {
    let fixture = Fixture::new();
    for (project, newest_age) in [("old", DAY * 8), ("young", DAY * 2)] {
        fixture.write_profile(&format!("projects/{project}/Cargo.toml"), 0);
        let first = fixture.write_profile(&format!("projects/{project}/target/a"), 10);
        let deep = fixture.write_profile(&format!("projects/{project}/target/x/y/b"), 20);
        let last = fixture.write_profile(&format!("projects/{project}/target/z/c"), 30);
        set_age(&first, DAY * 30);
        set_age(&deep, newest_age);
        set_age(&last, DAY * 20);
    }
    fs::create_dir_all(
        fixture
            .roots
            .user_profile
            .join("projects/empty/node_modules"),
    )
    .unwrap();

    let ids = ["cargo-target", "node-modules"];
    let findings = find_items(&fixture.roots, &ids, now(), |_| {});

    let cargo = items(&findings, "cargo-target");
    assert_eq!(cargo.len(), 2);
    assert_eq!((cargo[0].bytes, cargo[1].bytes), (60, 60));
    assert_eq!(cargo[0].newest, Some(now() - DAY * 8));
    assert_eq!(cargo[0].approval, Approval::Free);
    assert_eq!(cargo[1].newest, Some(now() - DAY * 2));
    assert!(matches!(cargo[1].approval, Approval::Ask { .. }));

    let node = items(&findings, "node-modules");
    assert_eq!(node[0].newest, None);
    assert!(matches!(node[0].approval, Approval::Ask { .. }));
}

const BUILD_SCRIPT: &str = r#"{"scripts":{"build":"vite build"}}"#;

impl Fixture {
    fn write_text(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.write_profile(relative, 0);
        fs::write(&path, text).unwrap();
        path
    }

    /// A git repository with a build script that ignores `dist` and `build`.
    fn web_project(&self, name: &str) -> PathBuf {
        self.write_text(&format!("projects/{name}/package.json"), BUILD_SCRIPT);
        self.write_text(&format!("projects/{name}/.gitignore"), "dist/\nbuild/\n");
        let project = self.roots.user_profile.join("projects").join(name);
        git::git(&project, &["init", "-q"]);
        project
    }

    /// Paths of what is found for `target`, relative to the projects folder.
    fn found(&self, target: &str) -> Vec<String> {
        let projects = self.roots.user_profile.join("projects");
        find_items(&self.roots, &[target], now(), |_| {})
            .items
            .iter()
            .map(|item| item.path.strip_prefix(&projects).unwrap())
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .collect()
    }
}

#[test]
fn ignored_build_output_is_found_and_asks_at_any_age() {
    let fixture = Fixture::new();
    fixture.web_project("web");
    set_age(
        &fixture.write_profile("projects/web/dist/a.js", 10),
        DAY * 90,
    );
    fixture.write_profile("projects/web/build/b.js", 20);
    let python = fixture.web_project("python");
    fs::remove_file(python.join("package.json")).unwrap();
    fixture.write_profile("projects/python/pyproject.toml", 0);
    fixture.write_profile("projects/python/dist/p.whl", 30);

    let findings = find_items(&fixture.roots, &["build-output"], now(), |_| {});
    let sizes: Vec<u64> = findings.items.iter().map(|item| item.bytes).collect();
    assert_eq!(sizes, [30, 20, 10]);
    for item in &findings.items {
        assert!(matches!(item.approval, Approval::Ask { .. }), "{item:?}");
    }
}

#[test]
fn a_dist_or_build_folder_without_every_proof_is_no_item() {
    let fixture = Fixture::new();

    let tracked = fixture.web_project("tracked");
    fixture.write_profile("projects/tracked/dist/a.js", 1);
    fixture.write_profile("projects/tracked/dist/deep/mine.js", 1);
    git::git(&tracked, &["add", "-f", "dist/deep/mine.js"]);

    fixture.web_project("not-ignored");
    fixture.write_text("projects/not-ignored/.gitignore", "other/\n");
    fixture.write_profile("projects/not-ignored/dist/a.js", 1);

    fixture.write_text("projects/no-repo/package.json", BUILD_SCRIPT);
    fixture.write_text("projects/no-repo/.gitignore", "dist/\n");
    fixture.write_profile("projects/no-repo/dist/a.js", 1);

    fixture.web_project("no-script");
    fixture.write_text("projects/no-script/package.json", r#"{"scripts":{}}"#);
    fixture.write_profile("projects/no-script/build/a.js", 1);

    fixture.web_project("own-repo");
    fixture.write_profile("projects/own-repo/dist/a.js", 1);
    git::git(
        &fixture.roots.user_profile.join("projects/own-repo/dist"),
        &["init", "-q"],
    );

    fixture.web_project("repo-inside");
    fixture.write_profile("projects/repo-inside/build/vendor/mine/a.c", 1);
    git::git(
        &fixture
            .roots
            .user_profile
            .join("projects/repo-inside/build/vendor/mine"),
        &["init", "-q"],
    );

    assert_eq!(fixture.found("build-output"), Vec::<String>::new());
}

/// Windows does not tell `Dist` from `dist`, but the index of git does.
#[cfg(windows)]
#[test]
fn a_file_tracked_in_another_spelling_of_the_folder_counts() {
    let fixture = Fixture::new();
    let project = fixture.web_project("web");
    fixture.write_profile("projects/web/Dist/mine.js", 1);
    git::git(&project, &["add", "-f", "Dist/mine.js"]);
    fs::rename(project.join("Dist"), project.join("moved")).unwrap();
    fs::rename(project.join("moved"), project.join("dist")).unwrap();

    assert_eq!(fixture.found("build-output"), Vec::<String>::new());
}

#[test]
fn a_real_build_folder_inside_an_unproven_one_is_found() {
    let fixture = Fixture::new();
    fixture.write_profile("projects/app/build/tool/.next/a.js", 1);
    fixture.write_profile("projects/app/build/tool/package.json", 1);

    assert_eq!(fixture.found("next-build"), ["app/build/tool/.next"]);
}

#[test]
fn a_python_environment_needs_its_mark_and_a_dependency_file() {
    let fixture = Fixture::new();
    for file in ["pyproject.toml", "requirements.txt", "setup.py", "Pipfile"] {
        fixture.write_profile(&format!("projects/{file}-app/{file}"), 0);
        fixture.write_profile(&format!("projects/{file}-app/.venv/pyvenv.cfg"), 1);
    }
    fixture.write_profile("projects/no-mark/pyproject.toml", 0);
    fixture.write_profile("projects/no-mark/.venv/a.py", 1);
    fixture.write_profile("projects/no-file/.venv/pyvenv.cfg", 1);

    assert_eq!(
        fixture.found("python-venv"),
        [
            "Pipfile-app/.venv",
            "pyproject.toml-app/.venv",
            "requirements.txt-app/.venv",
            "setup.py-app/.venv"
        ]
    );
}

#[test]
fn a_next_build_is_free_when_old_and_needs_a_package_file() {
    let fixture = Fixture::new();
    for (project, age) in [("old", DAY * 8), ("today", Duration::ZERO)] {
        fixture.write_profile(&format!("projects/{project}/package.json"), 0);
        set_age(
            &fixture.write_profile(&format!("projects/{project}/.next/a.js"), 1),
            age,
        );
    }
    fixture.write_profile("projects/plain/.next/a.js", 1);

    let findings = find_items(&fixture.roots, &["next-build"], now(), |_| {});
    assert_eq!(findings.items.len(), 2);
    assert_eq!(findings.items[0].approval, Approval::Free);
    assert!(matches!(findings.items[1].approval, Approval::Ask { .. }));
}

#[test]
fn files_left_out_of_temp_do_not_set_its_newest_time() {
    let fixture = Fixture::new();
    set_age(&fixture.write_local("Temp/a.tmp", 10), DAY * 5);
    set_age(&fixture.write_local("Temp/claude/b.tmp", 10), DAY);

    let findings = find_items(&fixture.roots, &["temp"], now(), |_| {});
    assert_eq!(findings.items.len(), 1);
    assert_eq!(findings.items[0].newest, Some(now() - DAY * 5));
}

#[test]
fn one_scan_finds_both_kinds_of_nested_folders_and_reports_progress() {
    let fixture = Fixture::new();
    fixture.write_local("Temp/a.tmp", 5);
    fixture.write_profile("projects/app/Cargo.toml", 0);
    fixture.write_profile("projects/app/target/node_modules/inner.js", 100);
    fixture.write_profile("projects/app/web/node_modules/target/CACHEDIR.TAG", 20);
    fixture.write_profile("worktrees/w/node_modules/b.js", 3);

    let mut progress = Vec::new();
    let ids = ["temp", "cargo-target", "node-modules"];
    let findings = find_items(&fixture.roots, &ids, now(), |step| {
        progress.push((step.finished.id, step.bytes));
    });

    let profile = &fixture.roots.user_profile;
    let found: Vec<(&str, PathBuf, u64)> = findings
        .items
        .iter()
        .map(|item| (item.target.as_str(), item.path.clone(), item.bytes))
        .collect();
    assert_eq!(
        found,
        vec![
            ("temp", fixture.roots.local_appdata.join("Temp"), 5),
            ("cargo-target", profile.join("projects/app/target"), 100),
            (
                "node-modules",
                profile.join("projects/app/web/node_modules"),
                20
            ),
            ("node-modules", profile.join("worktrees/w/node_modules"), 3),
        ]
    );
    assert_eq!(findings.skipped_dirs, 0);

    assert_eq!(progress.len(), 3);
    assert!(progress.is_sorted_by_key(|(_, bytes)| *bytes));
    assert_eq!(progress.last().unwrap().1, 128);
    let mut finished: Vec<&str> = progress.iter().map(|(id, _)| *id).collect();
    finished.sort_unstable();
    assert_eq!(finished, ["cargo-target", "node-modules", "temp"]);
}

#[test]
fn folders_of_a_target_that_was_not_chosen_are_passed_over() {
    let fixture = Fixture::new();
    fixture.write_profile("projects/app/Cargo.toml", 0);
    fixture.write_profile("projects/app/target/node_modules/inner.js", 100);
    fixture.write_profile("projects/app/node_modules/a.js", 7);

    let findings = find_items(&fixture.roots, &["node-modules"], now(), |_| {});
    assert_eq!(findings.items.len(), 1);
    assert_eq!(findings.items[0].bytes, 7);
}

#[test]
fn sizes_per_category() {
    let fixture = Fixture::new();
    fixture.write_local("Temp/a.tmp", 100);
    fixture.write_local("Temp/sub/b.tmp", 50);
    fixture.write_local("CrashDumps/a.dmp", 200);
    fixture.write_local("NVIDIA/DXCache/x.bin", 300);
    fixture.write_local("npm-cache/n.bin", 400);
    fixture.write_local("Google/Chrome/User Data/Default/Cache/c", 41);
    fixture.write_roaming("Code/CachedData/e", 42);
    fixture.write_local("pip/cache/w.whl", 43);
    fixture.write_profile(".agent-browser/bin/browser.exe", 500);
    fixture.write_profile(".cache/huggingface/h.bin", 600);
    fixture.write_profile(".cache/torch/t.bin", 700);
    fixture.write_local("pnpm/store/p.bin", 800);
    fixture.write_profile("projects/app/Cargo.toml", 0);
    fixture.write_profile("projects/app/target/debug/out", 900);
    fixture.write_profile("projects/app/node_modules/pkg/index.js", 1000);

    let report = fixture.scan();
    let expected = [
        ("temp", 150),
        ("crashdumps", 200),
        ("dxcache", 300),
        ("npm-cache", 400),
        ("browser-cache", 41),
        ("editor-cache", 42),
        ("pip-cache", 43),
        ("agent-browser", 500),
        ("huggingface", 600),
        ("torch", 700),
        ("cargo-target", 900),
        ("node-modules", 1000),
        ("pnpm-store", 800),
    ];

    for (id, bytes) in expected {
        assert_eq!(category(&report, id).bytes, bytes, "bytes for {id}");
    }
    assert_eq!(report.skipped_dirs, 0);
}

#[test]
fn temp_skips_claude_and_opencode_dirs() {
    let fixture = Fixture::new();
    fixture.write_local("Temp/keep.bin", 10);
    fixture.write_local("Temp/other/keep2.bin", 30);
    fixture.write_local("Temp/claude/state.json", 1000);
    fixture.write_local("Temp/claude/nested/deep.bin", 500);
    fixture.write_local("Temp/opencode/cache.bin", 2000);

    let report = fixture.scan();
    let temp = category(&report, "temp");
    assert_eq!(temp.bytes, 40);
    assert_eq!(temp.paths, vec![fixture.roots.local_appdata.join("Temp")]);
}

#[test]
fn missing_roots_count_zero_with_empty_paths() {
    let fixture = Fixture::new();
    let report = fixture.scan();

    for category in &report.categories {
        assert_eq!(category.bytes, 0, "bytes for {}", category.id);
        assert!(category.paths.is_empty(), "paths for {}", category.id);
    }
    assert_eq!(report.total_bytes, 0);
    assert_eq!(report.skipped_dirs, 0);
}

#[test]
fn nested_dev_dirs_found_at_depth_two() {
    let fixture = Fixture::new();
    fixture.write_profile("projects/a/b/Cargo.toml", 0);
    fixture.write_profile("projects/a/b/target/out", 111);
    fixture.write_profile("worktrees/w/x/Cargo.toml", 0);
    fixture.write_profile("worktrees/w/x/target/out", 222);
    fixture.write_profile("projects/a/Cargo.toml", 0);
    fixture.write_profile("projects/a/target/out", 10);
    fixture.write_profile("projects/a/Cargo.toml", 0);
    fixture.write_profile("projects/a/target/inner/target/nested", 50);
    fixture.write_profile("projects/app/node_modules/pkg/index.js", 333);
    fixture.write_profile("worktrees/w/node_modules/pkg/index.js", 444);

    let report = fixture.scan();
    let cargo_target = category(&report, "cargo-target");
    assert_eq!(cargo_target.bytes, 393);
    assert_eq!(
        cargo_target.paths,
        vec![
            fixture.roots.user_profile.join("projects/a/b/target"),
            fixture.roots.user_profile.join("projects/a/target"),
            fixture.roots.user_profile.join("worktrees/w/x/target"),
        ]
    );

    let node_modules = category(&report, "node-modules");
    assert_eq!(node_modules.bytes, 777);
    assert_eq!(
        node_modules.paths,
        vec![
            fixture.roots.user_profile.join("projects/app/node_modules"),
            fixture.roots.user_profile.join("worktrees/w/node_modules"),
        ]
    );
}

#[test]
fn overlapping_nested_categories_counted_once_outermost_owns_subtree() {
    let fixture = Fixture::new();
    fixture.write_profile("projects/app/Cargo.toml", 0);
    fixture.write_profile("projects/app/target/node_modules/pkg/index.js", 300);
    fixture.write_profile("projects/app/node_modules/target/out.bin", 500);
    fixture.write_profile("projects/plain/Cargo.toml", 0);
    fixture.write_profile("projects/plain/target/out", 70);
    fixture.write_profile("projects/plain/node_modules/pkg/a.js", 90);

    let report = fixture.scan();
    let cargo_target = category(&report, "cargo-target");
    assert_eq!(cargo_target.bytes, 370);
    assert_eq!(
        cargo_target.paths,
        vec![
            fixture.roots.user_profile.join("projects/app/target"),
            fixture.roots.user_profile.join("projects/plain/target"),
        ]
    );

    let node_modules = category(&report, "node-modules");
    assert_eq!(node_modules.bytes, 590);
    assert_eq!(
        node_modules.paths,
        vec![
            fixture.roots.user_profile.join("projects/app/node_modules"),
            fixture
                .roots
                .user_profile
                .join("projects/plain/node_modules"),
        ]
    );
    assert_eq!(report.total_bytes, 960);
}

#[test]
fn only_the_chosen_targets_are_measured() {
    let fixture = Fixture::new();
    fixture.write_local("Temp/a.tmp", 100);
    fixture.write_local("CrashDumps/b.dmp", 200);
    fixture.write_profile("projects/app/Cargo.toml", 0);
    fixture.write_profile("projects/app/target/out", 300);

    let findings = find_items(&fixture.roots, &["temp"], SystemTime::now(), |_| {});
    assert_eq!(findings.items.len(), 1);
    assert_eq!(findings.items[0].target, "temp");
    assert_eq!(findings.items[0].bytes, 100);
}

#[cfg(windows)]
#[test]
fn temp_skips_uppercase_claude_and_opencode_dirs() {
    let fixture = Fixture::new();
    fixture.write_local("Temp/keep.bin", 10);
    fixture.write_local("Temp/CLAUDE/state.json", 1000);
    fixture.write_local("Temp/OpenCode/cache.bin", 2000);

    let report = fixture.scan();
    assert_eq!(category(&report, "temp").bytes, 10);
}

#[test]
fn node_modules_inside_node_modules_counted_once() {
    let fixture = Fixture::new();
    fixture.write_profile("projects/app/node_modules/foo.js", 10);
    fixture.write_profile("projects/app/node_modules/pkg/node_modules/bar.js", 20);
    fixture.write_profile("projects/other/node_modules/a.js", 5);

    let report = fixture.scan();
    let node_modules = category(&report, "node-modules");
    assert_eq!(node_modules.bytes, 35);
    assert_eq!(
        node_modules.paths,
        vec![
            fixture.roots.user_profile.join("projects/app/node_modules"),
            fixture
                .roots
                .user_profile
                .join("projects/other/node_modules"),
        ]
    );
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
fn junction_counts_zero_and_not_followed() {
    let fixture = Fixture::new();
    fixture.write_local("Temp/real.bin", 10);

    let outside_target = fixture.dir.path().join("outside/target_dir");
    write_file(&outside_target, "big.bin", 5000);
    let temp_link = fixture.roots.local_appdata.join("Temp/linked");
    create_junction(&temp_link, &outside_target);

    let projects = fixture.roots.user_profile.join("projects");
    fs::create_dir_all(&projects).unwrap();
    let outside_projects = fixture.dir.path().join("outside/projects_target");
    write_file(&outside_projects, "target/inside.bin", 4000);
    let projects_link = projects.join("linked_projects");
    create_junction(&projects_link, &outside_projects);

    let report = fixture.scan();
    let temp = category(&report, "temp");
    assert_eq!(temp.bytes, 10);
    assert_eq!(temp.paths, vec![fixture.roots.local_appdata.join("Temp")]);

    let cargo_target = category(&report, "cargo-target");
    assert_eq!(cargo_target.bytes, 0);
    assert!(cargo_target.paths.is_empty());
    assert_eq!(report.skipped_dirs, 0);

    fs::remove_dir(&temp_link).unwrap();
    fs::remove_dir(&projects_link).unwrap();
}

#[test]
fn total_bytes_is_sum_of_categories() {
    let fixture = Fixture::new();
    fixture.write_local("Temp/a", 11);
    fixture.write_local("CrashDumps/b", 22);
    fixture.write_profile("projects/p/Cargo.toml", 0);
    fixture.write_profile("projects/p/target/c", 33);
    fixture.write_profile("worktrees/w/node_modules/d", 44);

    let report = fixture.scan();
    let sum: u64 = report
        .categories
        .iter()
        .map(|category| category.bytes)
        .sum();
    assert_eq!(sum, 110);
    assert_eq!(report.total_bytes, sum);
}

/// The items of `target` as paths below `base`, with their sizes.
fn found_below(findings: &Findings, target: &str, base: &Path) -> Vec<(PathBuf, u64)> {
    items(findings, target)
        .iter()
        .map(|item| {
            let path = item.path.strip_prefix(base).unwrap().to_path_buf();
            (path, item.bytes)
        })
        .collect()
}

#[test]
fn each_browser_cache_folder_is_one_item() {
    let fixture = Fixture::new();
    let chrome = "Google/Chrome/User Data";
    let zen = "zen/Profiles/2kv77bfj.Default (release)";
    let caches = [
        format!("{chrome}/Default/Cache"),
        format!("{chrome}/Default/Code Cache"),
        format!("{chrome}/Profile 1/Cache"),
        format!("{chrome}/ShaderCache"),
        "Microsoft/Edge/User Data/Guest Profile/GPUCache".to_owned(),
        "Mozilla/Firefox/Profiles/abc.default/startupCache".to_owned(),
        format!("{zen}/cache2"),
    ];
    for (bytes, folder) in (1..).zip(&caches) {
        fixture.write_local(&format!("{folder}/sub/file"), bytes);
    }
    for kept in [
        format!("{chrome}/Default/Network/Cookies"),
        format!("{chrome}/Default/AutofillAiModelCache/a"),
        format!("{chrome}/Snapshots/Default/Cache/a"),
        format!("{zen}/storage/a"),
    ] {
        fixture.write_local(&kept, 100);
    }

    let findings = find_items(&fixture.roots, &["browser-cache"], now(), |_| {});

    let mut expected: Vec<(PathBuf, u64)> = caches.iter().map(PathBuf::from).zip(1..).collect();
    expected.sort();
    let found = found_below(&findings, "browser-cache", &fixture.roots.local_appdata);
    assert_eq!(found, expected);
    assert!(
        items(&findings, "browser-cache")
            .iter()
            .all(|item| item.approval == Approval::Free)
    );
}

#[test]
fn each_editor_cache_folder_is_one_item() {
    let fixture = Fixture::new();
    fixture.write_roaming("Code - Insiders/CachedExtensionVSIXs/a.vsix", 5);
    fixture.write_roaming("Cursor/Code Cache/js/a", 7);
    fixture.write_roaming("Cursor/User/settings.json", 100);
    fixture.write_roaming("Zed/Cache/a", 100);

    let findings = find_items(&fixture.roots, &["editor-cache"], now(), |_| {});

    assert_eq!(
        found_below(&findings, "editor-cache", &fixture.roots.roaming_appdata),
        [
            (PathBuf::from("Code - Insiders/CachedExtensionVSIXs"), 5),
            (PathBuf::from("Cursor/Code Cache"), 7),
        ]
    );
}

#[cfg(windows)]
#[test]
fn a_junction_on_the_way_to_a_cache_is_passed_over() {
    let fixture = Fixture::new();
    let outside = fixture.dir.path().join("outside");
    write_file(&outside, "Cache/a", 10);
    write_file(&outside, "Default/Cache/a", 10);
    let local = &fixture.roots.local_appdata;
    let chrome = local.join("Google/Chrome/User Data");
    fs::create_dir_all(chrome.join("Default")).unwrap();
    fs::create_dir_all(local.join("Vivaldi")).unwrap();
    // A profile folder, a cache folder and the folder of all profiles.
    let links = [
        chrome.join("Profile 1"),
        chrome.join("Default").join("Cache"),
        local.join("Vivaldi").join("User Data"),
    ];
    create_junction(&links[0], &outside);
    create_junction(&links[1], &outside.join("Cache"));
    create_junction(&links[2], &outside);

    let findings = find_items(&fixture.roots, &["browser-cache"], now(), |_| {});

    assert_eq!(findings.items, []);
    assert_eq!(findings.skipped_dirs, 0);
    for link in links {
        fs::remove_dir(link).unwrap();
    }
}
