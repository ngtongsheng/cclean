//! Installed apps of a test home, in its own registry key.

use std::fs;

use cclean::test_key;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::common::Home;

/// Removes the key when it is dropped, also after a failed test.
pub struct TestApps {
    key: String,
}

impl TestApps {
    pub fn new(home: &Home) -> Self {
        let real = fs::canonicalize(home.dir.path()).unwrap();
        Self {
            key: test_key(&real),
        }
    }

    /// `id` as cclean names it: `user/`, `pc/` or `pc32/` and the key. The caller adds numbers
    /// to the key that comes back.
    pub fn add(&self, id: &str, texts: &[(&str, &str)]) -> RegKey {
        let (place, name) = id.split_once('/').unwrap();
        let path = format!(r"{}\{place}\{name}", self.key);
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(path)
            .unwrap();
        for (value, text) in texts {
            key.set_value(value, text).unwrap();
        }
        key
    }

    /// An entry that is offered.
    pub fn app(&self, id: &str, name: &str) -> RegKey {
        self.add(
            id,
            &[
                ("DisplayName", name),
                ("UninstallString", r"C:\Apps\uninstall.exe"),
            ],
        )
    }
}

impl Drop for TestApps {
    fn drop(&mut self) {
        // No panic here: a second one would end the test run.
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.key);
    }
}
