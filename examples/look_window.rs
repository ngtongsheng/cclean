//! Opens a real yes window for a made-up plan and prints what became of it. `look-window.ps1`
//! starts it with a temporary home around it. Its argument is the full path of cclean.

use std::error::Error;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cclean::{Place, Roots, StateFolder, Window, find_items, open_window, save_plan};

const MEGABYTE: u64 = 1024 * 1024;

fn main() -> Result<(), Box<dyn Error>> {
    let program = std::env::args_os().nth(1).map(PathBuf::from);
    let program = program.ok_or("the path of cclean is missing")?;
    let roots = Roots::from_env()?;
    // Made-up files must never land in a real profile.
    if !matches!(Place::from_env(&roots), Place::TestHome(_)) {
        return Err("this is no test home; run examples/look-window.ps1".into());
    }

    let ai = roots.user_profile.join("ai");
    let old = ai
        .join("a folder with a long name, so the path needs two rows")
        .join("Old-27B.gguf");
    make_file(&old, 30 * MEGABYTE)?;
    make_file(&ai.join("New-35B.gguf"), MEGABYTE)?;
    fs::write(
        ai.join("start.bat"),
        "llama-server.exe --model Old-27B.gguf\r\n",
    )?;
    make_file(
        &roots.user_profile.join(".cache/torch/voice.pt"),
        12 * MEGABYTE,
    )?;

    let made = SystemTime::now();
    let mut items = find_items(&roots, &["torch", "ai-models"], made, |_| {}).items;
    items.retain(|item| item.target == "torch" || item.path.ends_with("Old-27B.gguf"));
    let state = StateFolder::from_env(&roots);
    let plan = save_plan(&state, items, None, made)?;

    // As on the PC of the owner, or no window would open.
    match open_window(&state, &Place::Pc, &program, &plan.plan, false, made)? {
        Window::Opened => println!("opened"),
        other => return Err(format!("{other:?}").into()),
    }
    Ok(())
}

fn make_file(path: &Path, bytes: u64) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(path.parent().ok_or("no folder")?)?;
    Ok(File::create(path)?.set_len(bytes)?)
}
