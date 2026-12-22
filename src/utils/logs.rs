//! Log files, kept in the user's state folder
//! (`~/.local/state/cli-adventure-sheet` on Linux) and never in the folder the
//! app is started from. Logging is best effort: the app works without it.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use directories::ProjectDirs;

/// A log that grows past this size is moved to `<name>.old`.
const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// The log folder. Systems without a state folder use the local data folder.
pub fn log_dir() -> Option<PathBuf> {
    let dirs = ProjectDirs::from("com", "webstriix", "cli-adventure-sheet")?;
    let dir = match dirs.state_dir() {
        Some(state) => state.to_path_buf(),
        None => dirs.data_local_dir().join("logs"),
    };
    #[cfg(test)]
    crate::test_env::assert_test_storage_path(&dir);
    Some(dir)
}

/// Append `text` and a newline to the log file `name`. Errors are ignored.
pub fn append(name: &str, text: &str) {
    if let Some(dir) = log_dir() {
        let _ = append_in(&dir, name, text);
    }
}

fn append_in(dir: &Path, name: &str, text: &str) -> io::Result<()> {
    writeln!(open_in(dir, name)?, "{text}")
}

/// Open the log file `name` for appending, creating it if needed.
pub fn open(name: &str) -> io::Result<fs::File> {
    open_in(&log_dir().ok_or(io::ErrorKind::NotFound)?, name)
}

fn open_in(dir: &Path, name: &str) -> io::Result<fs::File> {
    fs::create_dir_all(dir)?;
    let path = dir.join(name);
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        fs::rename(&path, dir.join(format!("{name}.old")))?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        // Logs hold character data, so only this user can read them.
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("cad_logs_{tag}_{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn append_creates_the_folder_and_keeps_earlier_lines() {
        let dir = temp_dir("append");
        append_in(&dir, "a.log", "one").unwrap();
        append_in(&dir, "a.log", "two").unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.log")).unwrap(), "one\ntwo\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_large_log_is_moved_aside() {
        let dir = temp_dir("rotate");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.log"), vec![b'x'; MAX_LOG_BYTES as usize + 1]).unwrap();
        append_in(&dir, "a.log", "new").unwrap();
        assert_eq!(fs::read_to_string(dir.join("a.log")).unwrap(), "new\n");
        assert!(dir.join("a.log.old").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unusable_folder_is_an_error_and_not_a_panic() {
        let dir = temp_dir("blocked");
        fs::write(&dir, "a file, not a folder").unwrap();
        assert!(append_in(&dir, "a.log", "x").is_err());
        fs::remove_file(dir).unwrap();
    }
}
