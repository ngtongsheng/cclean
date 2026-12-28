use std::fs;
use std::path::Path;

use cclean::{ProtectedPaths, Roots, clean};

fn write_file(base: &Path, relative: &str, bytes: usize) {
    let path = base.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
}

#[test]
fn only_cargo_output_counts_as_a_target_dir() {
    let dir = tempfile::tempdir().unwrap();
    let roots = Roots {
        local_appdata: dir.path().join("LocalAppData"),
        user_profile: dir.path().join("UserProfile"),
    };
    let projects = roots.user_profile.join("projects");
    write_file(&projects, "crate/Cargo.toml", 0);
    write_file(&projects, "crate/target/out", 10);
    write_file(&projects, "tagged/target/CACHEDIR.TAG", 20);
    write_file(&projects, "rustc/target/.rustc_info.json", 30);
    write_file(&projects, "py/cdp/target/commands.py", 40);
    write_file(&projects, "py/cdp/target/node_modules/m.js", 50);

    let protected = ProtectedPaths::from_roots(&roots, &[]);
    let report = clean(&roots, &protected, &["cargo-target", "node-modules"], true).unwrap();

    assert!(report.failed.is_empty(), "failed: {:?}", report.failed);
    assert_eq!(report.freed_bytes, 110);
    assert!(projects.join("py/cdp/target/commands.py").exists());
    assert!(!projects.join("py/cdp/target/node_modules").exists());
    assert!(!projects.join("crate/target").exists());
    assert!(!projects.join("tagged/target").exists());
    assert!(!projects.join("rustc/target").exists());
}
