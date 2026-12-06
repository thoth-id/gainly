use std::env;
use std::path::PathBuf;

use branding::{ENV_SUPPORT_DIR, SUPPORT_DIR_NAME};
use platform::Directories;

/// `~/Library/{Application Support,Caches,Logs}/<support dir name>`. `ENV_SUPPORT_DIR`
/// replaces the support folder and moves the cache under it (tests, trial runs).
#[derive(Clone, Copy, Debug, Default)]
pub struct MacDirectories;

fn home() -> PathBuf {
    env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from)
}

impl Directories for MacDirectories {
    fn support(&self) -> PathBuf {
        match env::var_os(ENV_SUPPORT_DIR) {
            Some(dir) => PathBuf::from(dir),
            None => home().join("Library/Application Support").join(SUPPORT_DIR_NAME),
        }
    }

    fn cache(&self) -> PathBuf {
        match env::var_os(ENV_SUPPORT_DIR) {
            Some(dir) => PathBuf::from(dir).join("caches"),
            None => home().join("Library/Caches").join(SUPPORT_DIR_NAME),
        }
    }

    fn logs(&self) -> PathBuf {
        home().join("Library/Logs").join(SUPPORT_DIR_NAME)
    }
}
