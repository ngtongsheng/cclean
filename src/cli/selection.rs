use std::time::SystemTime;

use cclean::{Approval, Group, Item, Roots, Target, find_items, targets};

use super::CliError;

/// The items an action is about. Without a name these are the free items of the clean group;
/// a named target brings all its items, those that need a yes too.
pub fn items(names: &[String], roots: &Roots, made: SystemTime) -> Result<Vec<Item>, CliError> {
    let ids = target_ids(names)?;
    let mut items = find_items(roots, &ids, made, |_| {}).items;
    if names.is_empty() {
        items.retain(|item| item.approval == Approval::Free);
    }
    Ok(items)
}

fn target_ids(names: &[String]) -> Result<Vec<&'static str>, CliError> {
    if names.is_empty() {
        return Ok(targets()
            .filter(|target| target.group == Group::Clean)
            .map(|target| target.id)
            .collect());
    }
    names
        .iter()
        .map(|name| {
            targets()
                .find(|target| target.id == name)
                .map(|target: &Target| target.id)
                .ok_or_else(|| unknown(name))
        })
        .collect()
}

fn unknown(name: &str) -> CliError {
    let closest = targets()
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
