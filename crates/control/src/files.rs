
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Deletes one file. One that is already gone is fine. `what` names the kind of file in the log.
pub fn remove_file(path: &Path, what: &str) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(path = %path.display(), %error, "cannot remove {what} file"),
    }
}

/// Deletes every file in `dir` that `listed` does not accept. Returns how many it removed.
pub fn remove_unreferenced(dir: &Path, what: &str, listed: impl Fn(&Path) -> bool) -> usize {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if listed(&path) || !path.is_file() {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => removed += 1,
            Err(error) => tracing::warn!(path = %path.display(), %error, "cannot remove unreferenced {what} file"),
        }
    }
    removed
}
