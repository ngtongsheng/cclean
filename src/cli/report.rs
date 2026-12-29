//! Text for what was found, plans and runs.

use std::path::Path;

use cclean::{
    AI_MODELS, APPS, Approval, EXPLORE, Effect, FLUSH_DNS, FoundStoreApp, Item, ItemResult,
    LEFTOVERS, LauncherUpdate, Listing, MEMORY, ModelCleanReport, ModelUse, NotPutBack,
    OLD_INSTALLERS, OldValue, Plan, PlannedApp, ProtectedPaths, Run, RunItem, RunState,
    SYSTEM_FILES, Setting, SettingChange, SettingsListing, StartupList, StoreApp, TRIM, Target,
    Topic, is_autostart_entry, is_startup, setting, store_app, targets,
};

use super::answer::WindowWord;
use super::explore;
use super::layout::{self, Block, Row};
use super::memory;
use super::optimise;
use super::output::human_bytes;
use super::startup;
use super::style::Paint;
use super::wrap::{one_line, wrapped};

/// Which rows list what is in them.
#[derive(Debug, Clone, Copy)]
pub struct Show {
    pub paths: bool,
    /// Models, leftovers and old installers are picked by path, so a person has to see them.
    pub picks: bool,
}

/// Each file once: a model inside another folder that is listed too counts with the folder. The
/// memory of a program is no space on a drive.
pub fn counted(items: &[Item]) -> Vec<&Item> {
    let caches = ProtectedPaths::new(
        items
            .iter()
            .filter(|item| matches!(item.target.as_str(), "huggingface" | "torch" | LEFTOVERS))
            .map(|item| item.path.clone())
            .collect(),
    );
    items
        .iter()
        .filter(|item| item.target != MEMORY)
        .filter(|item| item.target != AI_MODELS || !caches.protects(&item.path))
        .collect()
}

/// The blocks of what was found, each with whether its items are free.
pub const BLOCKS: [(&str, bool); 2] = [("Free to clean", true), ("Needs your yes", false)];

/// What was found for one target and takes a row, biggest item first.
pub struct TargetItems<'a> {
    pub target: &'static Target,
    pub items: Vec<&'a Item>,
}

impl TargetItems<'_> {
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|item| item.bytes).sum()
    }
}

/// The rows of one block, biggest first, without what takes no space.
pub fn by_target<'a>(items: impl Iterator<Item = &'a Item> + Clone) -> Vec<TargetItems<'a>> {
    let mut rows: Vec<TargetItems> = targets()
        .filter_map(|target| {
            let mut found: Vec<&Item> = items
                .clone()
                .filter(|item| {
                    item.target == target.id
                        && ![EXPLORE, MEMORY].contains(&target.id)
                        && planned_app(item).is_none()
                        // An empty leftover takes no space, but it can still be picked.
                        && (item.bytes > 0 || item.target == LEFTOVERS)
                })
                .collect();
            found.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
            (!found.is_empty()).then_some(TargetItems {
                target,
                items: found,
            })
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.bytes()));
    rows
}

/// What is free and what needs a yes, biggest first. Empty when nothing takes space.
pub fn items(items: &[Item], show: Show, paint: Paint) -> String {
    // A chosen model is listed even when its cache folder is, because it was picked by path.
    let listed: Vec<&Item> = if show.picks {
        items.iter().collect()
    } else {
        counted(items)
    };
    let total = counted(items);
    let blocks: Vec<Block> = BLOCKS
        .into_iter()
        .filter_map(|(title, free)| {
            let wanted = |item: &&Item| (item.approval == Approval::Free) == free;
            let bytes = total.iter().copied().filter(wanted).map(|i| i.bytes).sum();
            let rows = rows(listed.iter().copied().filter(wanted), show);
            (!rows.is_empty()).then_some(Block { title, bytes, rows })
        })
        .collect();
    layout::blocks(&blocks, paint)
}

fn rows<'a>(items: impl Iterator<Item = &'a Item> + Clone, show: Show) -> Vec<Row> {
    by_target(items)
        .into_iter()
        .map(|row| {
            let bytes = row.bytes();
            let TargetItems {
                target,
                items: found,
            } = row;
            let is_files = [AI_MODELS, OLD_INSTALLERS].contains(&target.id);
            let is_picked = is_files || target.id == LEFTOVERS;
            let entries = found.iter().filter(|item| is_entry(item)).count();
            let note = match found.len() {
                1 => String::new(),
                count if is_files => format!("{count} files"),
                count if entries == 0 => format!("{count} folders"),
                count if entries == count => format!("{count} autostart entries"),
                count => format!("{count} folders and autostart entries"),
            };
            let details = if show.paths || (show.picks && is_picked) {
                found.iter().flat_map(|item| details(item)).collect()
            } else {
                Vec::new()
            };
            Row {
                label: target.title.to_owned(),
                bytes,
                note,
                details,
            }
        })
        .collect()
}

pub fn is_entry(item: &Item) -> bool {
    item.target == LEFTOVERS && is_autostart_entry(&item.path)
}

fn details(item: &Item) -> Vec<String> {
    let mut lines = vec![path_line(item.bytes, &item.path)];
    if let Some(model) = &item.model {
        lines.extend(running(model).map(|use_now| format!("  {use_now}")));
        for launcher in &model.launchers {
            lines.push(format!("  used by {}", launcher.display()));
        }
    }
    lines
}

/// `None` when no running program uses the model.
pub fn running(model: &ModelUse) -> Option<&'static str> {
    match model.active {
        Some(true) => Some("in use by a running program"),
        None => Some("unknown whether a running program uses it"),
        Some(false) => None,
    }
}

fn path_line(bytes: u64, path: &Path) -> String {
    format!("{:>9}  {}", human_bytes(bytes), path.display())
}

/// Size and name of each app, and how many were left out without naming them.
pub fn apps(listing: &Listing, paths: bool, paint: Paint) -> String {
    let mut text = String::new();
    if listing.apps.is_empty() {
        text.push_str("No apps to list.\n");
    } else {
        let total = listing.apps.iter().filter_map(|app| app.bytes).sum();
        let heading = format!("Installed apps  {}", human_bytes(total));
        text.push_str(&format!("{}\n", paint.heading(&heading)));
        for app in &listing.apps {
            let size = app.bytes.map_or_else(|| "unknown".to_owned(), human_bytes);
            let name = one_line(app.name.as_deref().unwrap_or_default());
            text.push_str(&format!("  {size:>9}  {name}\n"));
            if paths {
                text.push_str(&format!("             {}\n", one_line(&app.id)));
            }
        }
    }
    text.push_str(&format!("\n{}\n", not_listed_apps(listing)));
    text
}

/// How many apps are not listed, never which.
pub fn not_listed_apps(listing: &Listing) -> String {
    format!(
        "Not listed: {} entertainment, {} system parts and drivers.",
        listing.entertainment, listing.system
    )
}

/// One line for each entry that starts at sign-in, and how many parts of Windows were left out.
pub fn startup(list: &StartupList, paths: bool, paint: Paint) -> String {
    let mut text = String::new();
    if list.entries.is_empty() {
        text.push_str("Nothing to list starts at sign-in.\n");
    } else {
        text.push_str(&format!("{}\n", paint.heading("Starts at sign-in")));
        for entry in &list.entries {
            let state = entry.state.word();
            let policy = if entry.changeable {
                ""
            } else {
                " (set by policy)"
            };
            text.push_str(&format!("  {state:<5}{}{policy}\n", one_line(&entry.name)));
            if paths {
                let program = entry.program.as_ref().map_or_else(
                    || "program unknown".to_owned(),
                    |program| program.display().to_string(),
                );
                let (id, program) = (one_line(&entry.id), one_line(&program));
                text.push_str(&format!("       {id}\n       {program}\n"));
            }
        }
    }
    text.push_str(&format!("\n{}", not_listed_startup(list)));
    text
}

/// How many startup entries are parts of Windows or could not be read.
pub fn not_listed_startup(list: &StartupList) -> String {
    let mut text = format!("Not listed: {} parts of Windows.\n", list.not_listed);
    if list.unreadable > 0 {
        text.push_str(&format!("Could not be read: {}.\n", list.unreadable));
    }
    text
}

/// The settings that are on, by topic, and the installed Store apps, then the ids of the settings that
/// are off.
pub fn debloat(
    listing: &SettingsListing,
    store_apps: &Result<Vec<FoundStoreApp>, String>,
    paint: Paint,
) -> String {
    let topics = [
        (Topic::AdsAndTips, "Ads and tips"),
        (Topic::Tracking, "Tracking"),
        (Topic::AiAndSearch, "AI and search"),
    ];
    let mut blocks = Vec::new();
    for (topic, heading) in topics {
        let mut block = String::new();
        for found in &listing.items {
            let setting = found.setting;
            if found.off || setting.topic != topic {
                continue;
            }
            let admin = if setting.admin {
                " (needs admin rights)"
            } else {
                ""
            };
            let lines = format!(
                "  {}: {}{admin}\n      {}",
                setting.id, setting.title, setting.why
            );
            block.push_str(&wrapped(&lines));
        }
        if !block.is_empty() {
            blocks.push(format!("{}\n{block}", paint.heading(heading)));
        }
    }
    let installed: String = store_apps
        .iter()
        .flatten()
        .filter(|found| found.installed)
        .map(|found| {
            let app = found.app;
            wrapped(&format!("  {}: {}\n      {}", app.id, app.title, app.why))
        })
        .collect();
    if !installed.is_empty() {
        let heading = paint.heading("Store apps that can be removed");
        blocks.push(format!("{heading}\n{installed}"));
    }
    let mut text = blocks.join("\n");
    let off: Vec<&str> = listing
        .items
        .iter()
        .filter(|found| found.off)
        .map(|found| found.setting.id)
        .collect();
    if !off.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&format!("Off already: {}.\n", off.join(", ")));
    }
    if listing.unreadable > 0 {
        text.push_str(&format!(
            "Settings that could not be read: {}.\n",
            listing.unreadable
        ));
    }
    if let Err(why) = store_apps {
        let why = why.trim_end_matches('.');
        let line = format!("The Store apps could not be read: {why}.");
        text.push_str(&format!("{}\n", one_line(&line)));
    }
    text
}

/// That a plan waits, and who answers it.
pub fn asked(plan: &str, items: &[Item], window: WindowWord) -> String {
    let how = match window {
        WindowWord::Opened => "The owner answers in the window that opened.".to_owned(),
        WindowWord::Busy => format!(
            "Another question is on the screen. After it, `cclean answer {plan}` opens the window \
             in which the owner answers."
        ),
        WindowWord::None => format!(
            "No window opened. `cclean answer {plan}` opens the window in which the owner answers."
        ),
    };
    format!("Plan {plan} waits for a yes: {}. {how}", amount(items))
}

/// How many items and how big, each file once.
pub fn amount(items: &[Item]) -> String {
    let ids = || items.iter().map(|item| item.target.as_str());
    let takes_no_space = |item: &Item| is_extra(&item.target) || is_entry(item);
    if !items.is_empty() && items.iter().all(takes_no_space) {
        let (one, several) = if ids().all(|id| setting(id).is_some()) {
            ("setting", "settings")
        } else if ids().all(|id| store_app(id).is_some()) {
            ("Store app", "Store apps")
        } else if ids().all(is_startup) {
            ("startup entry", "startup entries")
        } else if ids().all(|id| id == MEMORY) {
            ("program", "programs")
        } else {
            ("item", "items")
        };
        return match items.len() {
            1 => format!("1 {one}"),
            count => format!("{count} {several}"),
        };
    }
    let bytes = counted(items).iter().map(|item| item.bytes).sum();
    let count = match items.len() {
        1 => "1 item".to_owned(),
        count => format!("{count} items"),
    };
    if bytes == 0 && items.iter().any(|item| planned_app(item).is_some()) {
        return format!("{count}, size unknown");
    }
    format!("{count}, {}", human_bytes(bytes))
}

/// What an undo leaves as it is, one line each with the reason.
pub fn not_put_back(left: &[NotPutBack]) -> String {
    let line = |left: &NotPutBack| {
        let line = format!("Not put back: {}: {}", title(&left.target), left.why);
        format!("{}\n", one_line(&line))
    };
    left.iter().map(line).collect()
}

/// What would be done, and for models what happens to the scripts that name them. `undo_of` is the
/// run whose settings go back.
pub fn preview(
    chosen: &[Item],
    undo_of: Option<&str>,
    models: Option<&ModelCleanReport>,
    paths: bool,
    paint: Paint,
) -> String {
    let show = Show { paths, picks: true };
    // An undo takes no space, so there is nothing to sum up.
    let mut text = match undo_of {
        Some(_) => String::new(),
        None => items(chosen, show, paint),
    };
    for item in chosen {
        if is_startup(&item.target) {
            text.push_str(&startup::block(item, undo_of));
            continue;
        }
        text.push_str(&optimise::block(item));
        text.push_str(&memory::block(item));
        text.push_str(&explore::block(item));
        if let Some(run) = undo_of {
            if let Some(app) = store_app(&item.target) {
                text.push_str(&format!(
                    "Put back: {}\n  {}\n",
                    app.title,
                    one_line(reason(item))
                ));
                continue;
            }
            if is_entry(item) {
                let line = format!("Put back: {} (as before run {run})", item.path.display());
                text.push_str(&format!(
                    "{}\n  {}\n",
                    one_line(&line),
                    one_line(reason(item))
                ));
                continue;
            }
        }
        if let Some(app) = planned_app(item) {
            text.push_str(&app_block(item, app));
        }
        if let Some(setting) = setting(&item.target) {
            let what = match undo_of {
                Some(run) => format!("Put back: {}\n  {}", setting.title, goes_back(run)),
                None => format!("Turn off: {}\n  {}", setting.title, setting.why),
            };
            text.push_str(&format!("{what}\n{}", value_lines(&item.change, paths)));
        }
        if let Some(app) = store_app(&item.target) {
            let package = package_line(item.package.as_deref(), paths);
            text.push_str(&format!(
                "Remove: {}\n  {}\n  {}\n{package}",
                app.title,
                app.why,
                app.asks()
            ));
        }
    }
    let admin = admin_note(chosen);
    if text.is_empty() && admin.is_empty() {
        text.push_str("Nothing that takes space.\n");
    }
    text.push_str(&admin);
    if let Some(models) = models {
        for update in &models.launcher_updates {
            text.push_str(&launcher_line("Repoint", update));
        }
        for failure in &models.failed {
            let line = format!("Will fail: {}: {}", failure.path.display(), failure.error);
            text.push_str(&format!("{}\n", paint.bad(&line)));
        }
    }
    text
}

/// A plan as the yes window shows it: each item with its reason, then what all of it means.
pub fn question(plan: &Plan, models: Option<&ModelCleanReport>, paths: bool) -> String {
    let ids = || plan.items.iter().map(|item| item.target.as_str());
    let what = if plan.undo_of.is_some() {
        "put this back"
    } else if plan.items.iter().any(|item| planned_app(item).is_some()) {
        "remove this"
    } else if all_extras(ids()) {
        if ids().all(|id| setting(id).is_some()) {
            "turn this off"
        } else if ids().all(|id| store_app(id).is_some()) {
            "remove this"
        } else if ids().all(is_startup) {
            startup::asks_to(&plan.items)
        } else if ids().all(|id| id == MEMORY) {
            "close this"
        } else {
            "do this"
        }
    } else if ids().all(|id| id == EXPLORE) {
        "move this to the Recycle Bin"
    } else {
        "delete this"
    };
    let mut text = format!("cclean asks: may it {what}? (plan {})\n\n", plan.plan);
    for item in &plan.items {
        if is_startup(&item.target) {
            let block = startup::block(item, plan.undo_of.as_deref());
            text.push_str(&format!("{block}\n"));
            continue;
        }
        if item.target == MEMORY {
            text.push_str(&format!("{}\n", memory::block(item)));
            continue;
        }
        if item.target == EXPLORE {
            text.push_str(&format!("{}\n", explore::block(item)));
            continue;
        }
        // The words of cclean, whatever the plan file says.
        if let Some(setting) = setting(&item.target) {
            let what = match &plan.undo_of {
                Some(run) => format!(
                    "Put back: {}\n  What changes: {}\n  Why it asks: It changes a setting of Windows.",
                    setting.title,
                    goes_back(run)
                ),
                None => format!(
                    "Turn off: {}\n  What changes: {}\n  Why it asks: {}",
                    setting.title, setting.why, setting.asks
                ),
            };
            text.push_str(&format!("{what}\n{}\n", value_lines(&item.change, paths)));
            continue;
        }
        if plan.undo_of.is_some() {
            // The words of cclean here too.
            if let Some(app) = store_app(&item.target) {
                text.push_str(&format!(
                    "Put back: {}\n  What changes: cclean installs it again from the Store, in its \
                     newest version and without its old data.\n  Why it asks: winget accepts the \
                     agreements of the Store for you.\n\n",
                    app.title
                ));
                continue;
            }
            if is_entry(item) {
                text.push_str(&format!(
                    "Put back: {}\n  What changes: It starts by itself again.\n  Why it asks: The \
                     program that it starts may be gone.\n\n",
                    one_line(&item.path.to_string_lossy())
                ));
                continue;
            }
        }
        if let Some(app) = store_app(&item.target) {
            text.push_str(&format!(
                "Remove: {}\n  What changes: {}\n  Why it asks: {}\n{}\n",
                app.title,
                app.why,
                app.asks(),
                package_line(item.package.as_deref(), paths)
            ));
            continue;
        }
        if let Some(app) = planned_app(item) {
            text.push_str(&format!("{}\n", app_block(item, app)));
            continue;
        }
        text.push_str(&format!(
            "{}\n  Path: {}\n  Size: {}\n  Why it asks: {}\n\n",
            one_line(title(&item.target)),
            one_line(&item.path.to_string_lossy()),
            human_bytes(item.bytes),
            one_line(reason(item))
        ));
    }
    if let Some(models) = models {
        for update in &models.launcher_updates {
            text.push_str(&format!(
                "The launcher {} will use {} instead. Its old text is kept in {}.\n",
                one_line(&update.launcher.to_string_lossy()),
                one_line(&update.to.to_string_lossy()),
                one_line(&update.backup.to_string_lossy())
            ));
        }
        for failure in &models.failed {
            text.push_str(&format!(
                "Will fail: {}: {}\n",
                one_line(&failure.path.to_string_lossy()),
                one_line(&failure.error)
            ));
        }
    }
    let gone = titles(&plan.items, |target| target.effect == Effect::CannotUndo);
    if models.is_some_and(|models| !models.launcher_updates.is_empty() || !models.failed.is_empty())
    {
        text.push('\n');
    }
    if !gone.is_empty() {
        text.push_str(&format!("Cannot be brought back: {gone}.\n"));
    }
    text.push_str(&admin_note(&plan.items));
    text.push_str(&format!("Total: {}.\n", amount(&plan.items)));
    text
}

/// What an undo does to a setting.
fn goes_back(run: &str) -> String {
    let run = one_line(run);
    format!("It is again as it was before run {run} turned it off.")
}

pub fn reason(item: &Item) -> &str {
    match &item.approval {
        Approval::Free => "This is safe to clean.",
        Approval::Ask { reason } => reason,
    }
}

/// The app that this item removes. A plan file can be edited, so an app in another target does not
/// count: it would hide the path that is deleted.
fn planned_app(item: &Item) -> Option<&PlannedApp> {
    item.app.as_ref().filter(|_| item.target == APPS)
}

/// An app that would be removed and the program that does it. All of it is text of the app.
fn app_block(item: &Item, app: &PlannedApp) -> String {
    let known = |text: &Option<String>| one_line(text.as_deref().unwrap_or("unknown"));
    let size = match item.bytes {
        0 => "unknown".to_owned(),
        bytes => human_bytes(bytes),
    };
    format!(
        "{}\n  Publisher: {}\n  Version: {}\n  Size: {size}\n  Runs: {}\n  Why it asks: {}\n",
        one_line(&item.path.to_string_lossy()),
        known(&app.publisher),
        known(&app.version),
        one_line(&app.program),
        one_line(reason(item))
    )
}

/// Whether this is changed and takes no space.
fn is_extra(id: &str) -> bool {
    setting(id).is_some()
        || store_app(id).is_some()
        || is_startup(id)
        || [FLUSH_DNS, MEMORY, SYSTEM_FILES, TRIM].contains(&id)
}

/// Whether these targets are such extras and nothing else, so that no space gets free.
fn all_extras<'a>(targets: impl Iterator<Item = &'a str>) -> bool {
    let mut targets = targets.peekable();
    targets.peek().is_some() && targets.all(is_extra)
}

/// Whether `run` was about more than such extras and moves to the Recycle Bin, which free nothing
/// yet. One that was cut off has no item yet.
pub fn is_about_space(run: &Run) -> bool {
    if run.undo_of.is_some() {
        return false;
    }
    let items = run.items.iter().map(|item| &item.target);
    let changed = run.changed_settings.iter().map(|changed| &changed.target);
    let removed = run.removed_store_apps.iter().map(|removed| &removed.target);
    let switched = run.changed_startup.iter().map(|changed| &changed.target);
    let mut all = items
        .chain(changed)
        .chain(removed)
        .chain(switched)
        .peekable();
    all.peek().is_none() || !all.all(|id| id == EXPLORE || is_extra(id))
}

/// Empty without `--paths`.
fn package_line(package: Option<&str>, paths: bool) -> String {
    match package {
        Some(package) if paths => format!("      {}\n", one_line(package)),
        _ => String::new(),
    }
}

/// Empty without `--paths`.
fn value_lines(values: &[SettingChange], paths: bool) -> String {
    let shown = |value: &OldValue| match value {
        OldValue::Missing => "not set".to_owned(),
        OldValue::Number(number) => number.to_string(),
        OldValue::Other { .. } => "not a number".to_owned(),
    };
    let line = |change: &SettingChange| {
        let place = one_line(&format!(r"{}\{}", change.key, change.name));
        format!(
            "      {place}: {} -> {}\n",
            shown(&change.from),
            shown(&change.to)
        )
    };
    values.iter().filter(|_| paths).map(line).collect()
}

/// The titles of the targets of `items` that fit, each once.
fn titles(items: &[Item], fits: fn(&Target) -> bool) -> String {
    let titles: Vec<&str> = targets()
        .filter(|target| fits(target) && items.iter().any(|item| item.target == target.id))
        .map(|target| target.title)
        .collect();
    titles.join(", ")
}

/// Empty when nothing needs admin rights.
fn admin_note(items: &[Item]) -> String {
    match titles(items, |target| target.admin).as_str() {
        "" => String::new(),
        admin => format!("After your yes Windows asks for admin rights: {admin}.\n"),
    }
}

fn launcher_line(word: &str, update: &LauncherUpdate) -> String {
    format!(
        "{word}: {} -> {} (backup {})\n",
        update.launcher.display(),
        update.to.display(),
        update.backup.display()
    )
}

/// Freed space by target when there was any to free, one line for files in use, each setting that
/// is off or back now, each Store app that is gone, each startup entry, and each failure with its reason.
pub fn run(run: &Run, paths: bool, paint: Paint) -> String {
    let mut rows: Vec<Row> = targets()
        .filter_map(|target| {
            let freed: Vec<&RunItem> = run
                .items
                .iter()
                .filter(|item| item.target == target.id && item.freed_bytes > 0)
                .collect();
            let details = if paths {
                freed
                    .iter()
                    .map(|item| path_line(item.freed_bytes, &item.path))
                    .collect()
            } else {
                Vec::new()
            };
            (!freed.is_empty()).then(|| Row {
                label: target.title.to_owned(),
                bytes: freed.iter().map(|item| item.freed_bytes).sum(),
                note: optimise::freed_note(target.id).to_owned(),
                details,
            })
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.bytes));
    let block = Block {
        title: "Freed",
        bytes: run.freed_bytes,
        rows,
    };
    let mut text = if is_about_space(run) {
        layout::blocks(&[block], paint)
    } else {
        String::new()
    };
    text.push_str(&left(run));
    for item in &run.items {
        if item.target == APPS && item.result == ItemResult::Done {
            let restart = item.error.as_deref().unwrap_or_default();
            let line = format!("Removed: {}. {restart}", item.path.display());
            text.push_str(&format!("{}\n", one_line(line.trim_end())));
        }
        if item.target == LEFTOVERS
            && item.result == ItemResult::Done
            && is_autostart_entry(&item.path)
        {
            let word = match run.undo_of {
                Some(_) => "Put back",
                None => "Removed",
            };
            let line = format!("{word}: {}", item.path.display());
            text.push_str(&format!("{}\n", one_line(&line)));
        }
        if is_startup(&item.target) {
            text.push_str(&startup::result(run, item, paint));
            continue;
        }
        if item.target == MEMORY {
            text.push_str(&memory::result(item, paint));
            continue;
        }
        if item.target == EXPLORE {
            text.push_str(&explore::result(item, paint));
            continue;
        }
        if let Some(setting) = setting(&item.target) {
            text.push_str(&setting_result(run, item, setting, paths, paint));
            continue;
        }
        if let Some(app) = store_app(&item.target) {
            text.push_str(&store_app_result(run, item, app, paths, paint));
            continue;
        }
        text.push_str(&optimise::result(item));
        if item.result == ItemResult::Failed {
            let line = format!(
                "Failed: {}: {}: {}",
                title(&item.target),
                item.path.display(),
                item.error.as_deref().unwrap_or("no reason given")
            );
            text.push_str(&format!("{}\n", paint.bad(&one_line(&line))));
        }
    }
    for update in &run.launcher_updates {
        text.push_str(&launcher_line("Repointed", update));
    }
    text.push_str(&format!("Run {}: {}.\n", run.run, state(run.state)));
    text
}

/// What became of a setting, with the values that are saved in the run.
fn setting_result(
    run: &Run,
    item: &RunItem,
    setting: &Setting,
    paths: bool,
    paint: Paint,
) -> String {
    let title = setting.title;
    let error = one_line(item.error.as_deref().unwrap_or("no reason given"));
    let first = match item.result {
        ItemResult::Skipped => format!("Left: {title}: {error}"),
        ItemResult::Done if run.undo_of.is_some() => format!("Put back: {title}"),
        ItemResult::Done => format!("Turned off: {title}"),
        ItemResult::Failed => paint.bad(&format!("Failed: {title}: {error}")),
    };
    let values = run
        .changed_settings
        .iter()
        .filter(|changed| changed.target == setting.id)
        .map(|changed| value_lines(&changed.values, paths))
        .collect::<String>();
    // The words are about turning it off.
    let why = match run.undo_of {
        Some(_) => String::new(),
        None => format!("  {}\n", setting.why),
    };
    format!("{first}\n{why}{values}")
}

/// What became of a Store app, with the package that is saved in the run.
fn store_app_result(
    run: &Run,
    item: &RunItem,
    app: &StoreApp,
    paths: bool,
    paint: Paint,
) -> String {
    let error = one_line(item.error.as_deref().unwrap_or("no reason given"));
    let first = match item.result {
        ItemResult::Skipped => format!("Left: {}: {error}", app.title),
        ItemResult::Done if run.undo_of.is_some() => format!("Installed again: {}", app.title),
        ItemResult::Done => format!("Removed: {}", app.title),
        ItemResult::Failed => paint.bad(&format!("Failed: {}: {error}", app.title)),
    };
    // The words are about removing it.
    if run.undo_of.is_some() {
        return format!("{first}\n");
    }
    let package = run
        .removed_store_apps
        .iter()
        .find(|removed| removed.target == app.id)
        .map(|removed| removed.package.as_str());
    format!("{first}\n  {}\n{}", app.why, package_line(package, paths))
}

/// What was skipped, without what has a line of its own: files in use in one line, other reasons once
/// for each target.
fn left(run: &Run) -> String {
    let mut in_use = 0;
    let mut others: Vec<(String, usize)> = Vec::new();
    for item in &run.items {
        let has_own_line = item.target == EXPLORE || is_extra(&item.target);
        if item.result != ItemResult::Skipped || has_own_line {
            continue;
        }
        let error = item.error.as_deref().unwrap_or_default();
        // Windows error 5 (access denied) and 32 (used by another process).
        if error.ends_with("(os error 5)") || error.ends_with("(os error 32)") {
            in_use += 1;
            continue;
        }
        // An undo only skips what has a name of its own.
        let reason = if item.target == APPS || run.undo_of.is_some() {
            one_line(&format!("{}: {error}", item.path.display()))
        } else {
            format!("{}: {error}", title(&item.target))
        };
        match others.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, count)) => *count += 1,
            None => others.push((reason, 1)),
        }
    }
    let mut text = match in_use {
        0 => String::new(),
        1 => "1 file in use was left\n".to_owned(),
        count => format!("{count} files in use were left\n"),
    };
    for (reason, count) in others {
        let times = if count > 1 {
            format!(" ({count})")
        } else {
            String::new()
        };
        text.push_str(&format!("Left: {reason}{times}\n"));
    }
    text
}

fn title(id: &str) -> &str {
    targets()
        .find(|target| target.id == id)
        .map_or(id, |target| target.title)
}

pub fn state(state: RunState) -> &'static str {
    match state {
        RunState::Running => "running",
        RunState::Done => "done",
        RunState::Partial => "partial",
        RunState::Failed => "failed",
        RunState::Interrupted => "interrupted",
    }
}
