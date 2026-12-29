use std::env;
use std::path::PathBuf;

use cclean::{Place, ProtectedPaths, Roots, StateFolder};

use super::CliError;

/// The folders of this PC, as the environment names them.
pub struct Session {
    pub roots: Roots,
    pub protected: ProtectedPaths,
    pub state: StateFolder,
    pub place: Place,
    /// The full path of cclean itself.
    pub program: PathBuf,
}

impl Session {
    pub fn from_env() -> Result<Self, CliError> {
        let mut roots = Roots::from_env().map_err(|err| CliError::Failed(err.to_string()))?;
        let program = env::current_exe()
            .map_err(|err| CliError::Failed(format!("could not find cclean itself: {err}")))?;
        let place = Place::from_env(&roots);
        roots.locate_folders(&place);
        Ok(Self {
            program,
            protected: ProtectedPaths::from_env(&roots),
            state: StateFolder::from_env(&roots),
            place,
            roots,
        })
    }
}
