use cclean::{Place, ProtectedPaths, Roots, StateFolder};

use super::CliError;

/// The folders of this PC, as the environment names them.
pub struct Session {
    pub roots: Roots,
    pub protected: ProtectedPaths,
    pub state: StateFolder,
    pub place: Place,
}

impl Session {
    pub fn from_env() -> Result<Self, CliError> {
        let roots = Roots::from_env().map_err(|err| CliError::Failed(err.to_string()))?;
        Ok(Self {
            protected: ProtectedPaths::from_env(&roots),
            state: StateFolder::from_env(&roots),
            place: Place::from_env(&roots),
            roots,
        })
    }
}
