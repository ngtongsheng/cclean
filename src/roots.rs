use std::env;
use std::fmt;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub local_appdata: PathBuf,
    pub user_profile: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingEnvVar {
    pub name: &'static str,
}

impl fmt::Display for MissingEnvVar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "environment variable {} is not set", self.name)
    }
}

impl std::error::Error for MissingEnvVar {}

impl Roots {
    pub fn from_env() -> Result<Self, MissingEnvVar> {
        let local_appdata = env::var_os("LOCALAPPDATA").ok_or(MissingEnvVar {
            name: "LOCALAPPDATA",
        })?;
        let user_profile = env::var_os("USERPROFILE").ok_or(MissingEnvVar {
            name: "USERPROFILE",
        })?;
        Ok(Self {
            local_appdata: PathBuf::from(local_appdata),
            user_profile: PathBuf::from(user_profile),
        })
    }
}
