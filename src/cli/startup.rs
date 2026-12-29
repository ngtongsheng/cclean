//! `startup`: what starts at sign-in. It changes nothing.

use cclean::list_startup;

use super::CliError;
use super::session::Session;
use super::style::Paint;
use super::{output, report};

pub fn run(json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let list = list_startup(&session.roots);
    if json {
        return output::json(&list);
    }
    output::line(report::startup(&list, paths, Paint::stdout()).trim_end())
}
