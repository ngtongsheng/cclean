use cclean::{Target, listed_targets};
use serde::Serialize;

use super::CliError;
use super::output;

#[derive(Serialize)]
struct List {
    targets: Vec<&'static Target>,
}

pub fn run(json: bool) -> Result<(), CliError> {
    let list = List {
        targets: listed_targets().collect(),
    };
    if json {
        return output::json(&list);
    }
    let longest = list.targets.iter().map(|target| target.id.len()).max();
    let width = longest.unwrap_or_default() + 2;
    for target in list.targets {
        output::line(&format!("{:<width$}{}", target.id, target.title))?;
    }
    Ok(())
}
