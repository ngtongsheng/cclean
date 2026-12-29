use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cclean::{
    AI_MODELS, APPS, Approval, Group, Item, ModelFile, ModelsReport, OLD_INSTALLERS, Target,
    delete_models, find_items, listed_targets, targets,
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
/// names, or that a person picks from the list. `--item` also narrows the old installers.
pub fn items(
    args: &CleanArgs,
    session: &Session,
    made: SystemTime,
    json: bool,
) -> Result<Selection, CliError> {
    let names = &args.targets;
    let mut ids = target_ids(names, targets())?;
    if names.is_empty() {
        ids.retain(|id| *id != AI_MODELS);
    }
    let with_models = ids.contains(&AI_MODELS);
    // Only when it is named: without a name no item that needs a yes is taken.
    let with_installers = !names.is_empty() && ids.contains(&OLD_INSTALLERS);
    if !with_models && !with_installers && !args.item.is_empty() {
        return Err(CliError::Usage(
            "--item goes with the ai-models and old-installers targets".to_owned(),
        ));
    }
    if !with_models && args.repoint_to.is_some() {
        return Err(CliError::Usage(
            "--repoint-to goes with the ai-models target".to_owned(),
        ));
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
    if with_installers && !named.is_empty() {
        items.retain(|item| {
            item.target != OLD_INSTALLERS || named.iter().any(|path| same_file(path, &item.path))
        });
        named.retain(|path| {
            !items
                .iter()
                .any(|item| item.target == OLD_INSTALLERS && same_file(path, &item.path))
        });
        if !with_models && let Some(path) = named.first() {
            return Err(CliError::Usage(format!(
                "{} is not an old installer in Downloads; `cclean check old-installers --paths` \
                 lists them",
                path.display()
            )));
        }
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
    // Refuses paths that are no model file, and a wrong --repoint-to. Nothing is changed.
    let checked = delete_models(
        &report(&found),
        &session.protected,
        &selected,
        args.repoint_to.as_deref(),
        false,
    )
    .map_err(|err| CliError::Usage(err.to_string()))?;
    let chosen = |item: &Item| checked.models.iter().any(|model| model.path == item.path);
    let repoint_to = args.repoint_to.as_deref().and_then(|wanted| {
        let same = |item: &&Item| {
            delete_models(
                &report(std::slice::from_ref(*item)),
                &session.protected,
                &[wanted.to_path_buf()],
                None,
                false,
            )
            .is_ok()
        };
        found.iter().find(same).map(|item| item.path.clone())
    });
    items.extend(found.iter().filter(|item| chosen(item)).cloned());
    Ok(Selection { items, repoint_to })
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

/// The ids of `names`, which have to be cleaning targets among `known`. Without a name all listed
/// ones.
pub fn target_ids(
    names: &[String],
    known: impl Iterator<Item = &'static Target>,
) -> Result<Vec<&'static str>, CliError> {
    if names.is_empty() {
        return Ok(listed_targets()
            .filter(|target| target.group == Group::Clean)
            .map(|target| target.id)
            .collect());
    }
    if names.iter().any(|name| name == APPS) {
        return Err(CliError::Usage(
            "apps are removed by name: `cclean apps` lists them, and `cclean apps remove <app>` \
             removes one"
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
    let closest = listed_targets()
        .filter(|target| target.group == Group::Clean)
        .map(|target| target.id)
        .min_by_key(|id| distance(name, id))
        .map_or_else(String::new, |id| format!("; did you mean \"{id}\"?"));
    CliError::Usage(format!(
        "unknown target \"{name}\"{closest} `cclean list` shows all targets"
    ))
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
