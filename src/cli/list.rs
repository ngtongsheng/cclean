use cclean::{Target, targets};
use serde::Serialize;

use super::CliError;
use super::{output, report};

#[derive(Serialize)]
struct List {
    targets: Vec<&'static Target>,
}

pub fn run(json: bool) -> Result<(), CliError> {
    let list = List {
        targets: targets().collect(),
    };
    if json {
        return output::json(&list);
    }
    let mut table = report::table(&["Target", "Title", "What it is"]);
    for target in list.targets {
        table.add_row(vec![target.id, target.title, target.why]);
    }
    output::line(&table.to_string())
}
