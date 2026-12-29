//! What the copy of cclean with admin rights runs. It has no window; it answers the cclean that
//! started it, and its exit code is for tests.

use cclean::{CopyError, Order, Place, Roots, StateFolder, carry_out};
use clap::Args;

use super::CliError;

/// All text, so that `Order` checks everything in one place.
#[derive(Debug, Args)]
pub struct ElevatedArgs {
    pub plan_hash: String,
    pub port: String,
    pub number: String,
    #[arg(required = true)]
    pub ids: Vec<String>,
}

pub fn run(args: &ElevatedArgs) -> Result<(), CliError> {
    let order = Order::new(&args.plan_hash, &args.port, &args.number, &args.ids)?;
    let mut roots = Roots::from_env().map_err(|err| CliError::Failed(err.to_string()))?;
    let place = Place::from_env(&roots);
    roots.locate_folders(&place);
    carry_out(&order, &roots, &place, &StateFolder::from_env(&roots))?;
    Ok(())
}

impl From<CopyError> for CliError {
    fn from(err: CopyError) -> Self {
        match err {
            CopyError::Arguments(_) => Self::Usage(err.to_string()),
            CopyError::Refused(_) | CopyError::State(_) => Self::Failed(err.to_string()),
        }
    }
}
