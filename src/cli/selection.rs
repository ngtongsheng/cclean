use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cclean::{
    AI_MODELS, APPS, Approval, EXPLORE, Group, Item, LEFTOVERS, MEMORY, ModelCleanReport,
    ModelError, ModelFile, ModelsReport, OLD_INSTALLERS, ProtectedPaths, Target, delete_models,
    find_items, is_autostart_entry, is_optimise, is_startup, listed_targets, setting, store_app,
    targets,
};

use super::CliError;
use super::action::CleanArgs;
use super::output::human_bytes;
use super::progress::ProgressLine;
use super::session::Session;
use super::{choose, prompt};

/// What an action is about.
pub struct Selection {
    pub items: Vec<Item>,
    /// The model to point launchers at, spelled as it was found.
    pub repoint_to: Option<PathBuf>,
}

/// The items of `args`. Without a name these are the free items of the clean group; a named
/// target brings all its items, those that need a yes too. Models are only those that `--item`
/// names, or that a person picks from the list. Leftovers are only those that `--item` names, and
/// it narrows the old installers.
pub fn items(
    args: &CleanArgs,
    session: &Session,
    made: SystemTime,
    json: bool,
) -> Result<Selection, CliError> {
    let names = &args.targets;
    let mut ids = target_ids(names, targets())?;
    if names.is_empty() {
        ids.retain(|id| ![AI_MODELS, LEFTOVERS].contains(id));
    }
    let with_models = ids.contains(&AI_MODELS);
    // Only when it is named: without a name no item that needs a yes is taken.
    let with_installers = !names.is_empty() && ids.contains(&OLD_INSTALLERS);
    let with_leftovers = ids.contains(&LEFTOVERS);
    if !with_models && !with_installers && !with_leftovers && !args.item.is_empty() {
        return Err(CliError::Usage(
            "--item goes with the ai-models, leftovers and old-installers targets".to_owned(),
        ));
    }
    if !with_models && args.repoint_to.is_some() {
        return Err(CliError::Usage(
            "--repoint-to goes with the ai-models target".to_owned(),
        ));
    }
    if with_leftovers && args.item.is_empty() {
        return Err(leftovers_need_items());
    }
    let picks = args.item.is_empty() && with_models;
    if picks && !prompt::can_ask(json) {
        return Err(CliError::Usage(
            "ai-models needs --item <path> for each model; `cclean check ai-models` lists them"
                .to_owned(),
        ));
    }

    let mut items = {
        let mut line = ProgressLine::new(json);
        find_items(&session.roots, &ids, made, |progress| {
            line.show(&format!(
                "Looking: {} done, {} found",
                progress.finished.title,
                human_bytes(progress.bytes)
            ));
        })
        .items
    };
    if names.is_empty() {
        items.retain(|item| item.approval == Approval::Free);
    }
    let mut named = args.item.clone();
    if !named.is_empty() {
        let is_narrowed = |item: &Item| [OLD_INSTALLERS, LEFTOVERS].contains(&item.target.as_str());
        items.retain(|item| {
            !is_narrowed(item) || named.iter().any(|path| names_item(path, &item.path))
        });
        named.retain(|path| {
            !items
                .iter()
                .any(|item| is_narrowed(item) && names_item(path, &item.path))
        });
        if !with_models && let Some(path) = named.first() {
            return Err(not_listed(path, with_installers, with_leftovers));
        }
    }
    if with_leftovers && !items.iter().any(|item| item.target == LEFTOVERS) {
        return Err(leftovers_need_items());
    }
    if !with_models {
        return Ok(Selection {
            items,
            repoint_to: None,
        });
    }

    let (found, mut items): (Vec<Item>, Vec<Item>) =
        items.into_iter().partition(|item| item.target == AI_MODELS);
    let selected: Vec<PathBuf> = if picks {
        choose::models(&found)?
            .into_iter()
            .map(|item| item.path)
            .collect()
    } else {
        named
    };
    let wanted = args.repoint_to.as_deref();
    let (checked, repoint_to) = check_models(&found, &session.protected, &selected, wanted)
        .map_err(|err| CliError::Usage(err.to_string()))?;
    let chosen = |item: &Item| checked.models.iter().any(|model| model.path == item.path);
    items.extend(found.iter().filter(|item| chosen(item)).cloned());
    Ok(Selection { items, repoint_to })
}

/// Refuses paths of `selected` that are no model file among `found`, and a `wanted` model that
/// launchers cannot get. Returns what deleting would do, and `wanted` spelled as it was found.
/// Nothing is changed.
pub fn check_models(
    found: &[Item],
    protected: &ProtectedPaths,
    selected: &[PathBuf],
    wanted: Option<&Path>,
) -> Result<(ModelCleanReport, Option<PathBuf>), ModelError> {
    let checked = delete_models(&report(found), protected, selected, wanted, false)?;
    let spelled = wanted.and_then(|wanted| {
        let same = |item: &&Item| {
            delete_models(
                &report(std::slice::from_ref(*item)),
                protected,
                &[wanted.to_path_buf()],
                None,
                false,
            )
            .is_ok()
        };
        found.iter().find(same).map(|item| item.path.clone())
    });
    Ok((checked, spelled))
}

fn leftovers_need_items() -> CliError {
    CliError::Usage(
        "leftovers needs --item <path> for each folder or autostart entry; `cclean check \
         leftovers` lists them"
            .to_owned(),
    )
}

/// The error for a path of `--item` that is no item of the named targets.
fn not_listed(path: &Path, with_installers: bool, with_leftovers: bool) -> CliError {
    let known = [
        (
            with_installers,
            "not an old installer in Downloads; `cclean check old-installers --paths` lists them",
        ),
        (
            with_leftovers,
            "not a folder or autostart entry that a removed app left behind; `cclean check \
             leftovers` lists them",
        ),
    ];
    let why: Vec<&str> = known
        .into_iter()
        .filter_map(|(named, why)| named.then_some(why))
        .collect();
    CliError::Usage(format!("{} is {}", path.display(), why.join(", and ")))
}

/// An autostart entry is taken by its name as it is shown, a file by any of its spellings.
fn names_item(named: &Path, found: &Path) -> bool {
    if is_autostart_entry(found) {
        named.as_os_str() == found.as_os_str()
    } else {
        same_file(named, found)
    }
}

/// Whether both name the same file that is there, however they are spelled.
fn same_file(named: &Path, found: &Path) -> bool {
    matches!(
        (fs::canonicalize(named), fs::canonicalize(found)),
        (Ok(named), Ok(found)) if named == found
    )
}

fn report(found: &[Item]) -> ModelsReport {
    let models: Vec<ModelFile> = found
        .iter()
        .filter_map(|item| {
            let model = item.model.as_ref()?;
            Some(ModelFile {
                path: item.path.clone(),
                bytes: item.bytes,
                active: model.active,
                launchers: model.launchers.clone(),
            })
        })
        .collect();
    ModelsReport {
        total_bytes: models.iter().map(|model| model.bytes).sum(),
        skipped_dirs: 0,
        models,
    }
}

/// The ids of all listed cleaning targets.
pub fn clean_ids() -> Vec<&'static str> {
    listed_targets()
        .filter(|target| target.group == Group::Clean)
        .map(|target| target.id)
        .collect()
}

/// The ids of `names`, which have to be cleaning targets among `known`. Without a name all listed
/// ones.
pub fn target_ids(
    names: &[String],
    known: impl Iterator<Item = &'static Target>,
) -> Result<Vec<&'static str>, CliError> {
    if names.is_empty() {
        return Ok(clean_ids());
    }
    if names.iter().any(|name| name == APPS) {
        return Err(CliError::Usage(
            "apps are removed by name: `cclean apps` lists them, and `cclean apps remove <app>` \
             removes one"
                .to_owned(),
        ));
    }
    if let Some(name) = names.iter().find(|name| setting(name).is_some()) {
        return Err(CliError::Usage(format!(
            "\"{name}\" is a Windows setting, not something to check or clean: `cclean debloat` \
             lists it"
        )));
    }
    if let Some(name) = names.iter().find(|name| store_app(name).is_some()) {
        return Err(CliError::Usage(format!(
            "\"{name}\" is a Store app, not something to check or clean: `cclean debloat` lists it"
        )));
    }
    if let Some(name) = names.iter().find(|name| is_startup(name)) {
        return Err(CliError::Usage(format!(
            "\"{name}\" is what starts at sign-in, not something to check or clean: `cclean startup` \
             lists it, and `cclean startup off <name>` turns an entry off"
        )));
    }
    if let Some(name) = names.iter().find(|name| is_optimise(name)) {
        return Err(CliError::Usage(format!(
            "\"{name}\" is not something to check or clean: `cclean optimise {name}` does it"
        )));
    }
    if names.iter().any(|name| name == MEMORY) {
        return Err(CliError::Usage(
            "\"memory\" is not something to check or clean: `cclean memory` lists the programs, and \
             `cclean memory close <app>` closes one"
                .to_owned(),
        ));
    }
    if names.iter().any(|name| name == EXPLORE) {
        return Err(CliError::Usage(
            "\"explore\" is not something to check or clean: `cclean explore` shows what is in a \
             folder, and `cclean explore delete <path>` moves something to the Recycle Bin"
                .to_owned(),
        ));
    }
    let known: Vec<&str> = known.map(|target| target.id).collect();
    names
        .iter()
        .map(|name| {
            known
                .iter()
                .copied()
                .find(|id| id == name)
                .ok_or_else(|| unknown(name))
        })
        .collect()
}

fn unknown(name: &str) -> CliError {
    let known = listed_targets()
        .filter(|target| target.group == Group::Clean)
        .map(|target| target.id);
    CliError::Usage(format!(
        "unknown target \"{name}\"{} `cclean list` shows all targets",
        closest(name, known)
    ))
}

/// The end of the sentence about an unknown `name`: the one of `known` that looks most like it.
pub fn closest(name: &str, known: impl Iterator<Item = &'static str>) -> String {
    known
        .min_by_key(|id| distance(name, id))
        .map_or_else(String::new, |id| format!("; did you mean \"{id}\"?"))
}

/// The number of letters to add, drop or change to get from `a` to `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, from) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, to) in b.iter().enumerate() {
            let changed = diagonal + usize::from(!from.eq_ignore_ascii_case(to));
            diagonal = row[j + 1];
            row[j + 1] = changed.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::distance;

    #[test]
    fn counts_the_changes_between_two_words() {
        assert_eq!(distance("temp", "temp"), 0);
        assert_eq!(distance("tmp", "temp"), 1);
        assert_eq!(distance("Torhc", "torch"), 2);
        assert_eq!(distance("", "temp"), 4);
    }
}
