//! Hermetic test environment.
//!
//! Without this, `cargo test` writes into the developer's real
//! `~/.cache/cli-adventure-sheet`, `~/.config/cli-adventure-sheet` and
//! `~/.local/share/cli-adventure-sheet`: the unit tests build a real `Core`
//! (`Core::new`), and `Core::new` restores a saved session
//! (`check_saved_session`), which fetches the compendium and the character
//! list and caches them on disk. Drafts are written by `save_draft`.
//!
//! Two pieces live here:
//!
//! * [`ENV_LOCK`] — the single process-wide lock for every test or driver
//!   that mutates the environment (`set_var` is process-global). Everything
//!   that redirects `HOME`/`XDG_*` takes this lock, and nothing else does.
//! * [`ensure`] (`test-support` only) — points `HOME` and the four XDG
//!   variables at a temporary root, unconditionally, and
//!   [`assert_test_storage_path`] — a guard that panics when a storage path
//!   would resolve outside that root, so a future leak fails loudly instead
//!   of writing into the user's real directories.
//!
//! The module is compiled for tests, here and in the apps that use this library
//! (feature `test-support`), and for the `headless` feature (whose `TempEnv`
//! needs the same lock at runtime).

use std::sync::Mutex;

/// The one lock serializing every mutation of the process environment.
pub static ENV_LOCK: Mutex<()> = Mutex::new(());

#[cfg(any(test, feature = "test-support"))]
use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "test-support"))]
use std::sync::OnceLock;

/// The temporary root shared by the whole test process.
#[cfg(any(test, feature = "test-support"))]
fn root() -> &'static PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("cad_testenv_{}", std::process::id()));
        for sub in ["cache", "config", "data", "state", "home"] {
            let _ = std::fs::create_dir_all(dir.join(sub));
        }
        dir
    })
}

/// Point `HOME` and the XDG storage variables into the temporary root, once
/// per process. Unlike the original version this does NOT skip variables that
/// are already set: a real shell always has `HOME`, and an inherited
/// `XDG_DATA_HOME` must not let a test reach the user's data directory.
#[cfg(any(test, feature = "test-support"))]
pub fn ensure() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let root = root();
        let vars: [(&str, PathBuf); 5] = [
            ("XDG_CACHE_HOME", root.join("cache")),
            ("XDG_CONFIG_HOME", root.join("config")),
            ("XDG_DATA_HOME", root.join("data")),
            ("XDG_STATE_HOME", root.join("state")),
            ("HOME", root.join("home")),
        ];
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for (key, value) in vars {
            // SAFETY: the env lock is held, so no other test or driver
            // reads or writes the environment concurrently.
            unsafe { std::env::set_var(key, &value) };
        }
    });
}

/// Guard for every path helper that writes user data. Panics unless `path`
/// lies under the test root or under `std::env::temp_dir()`.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn assert_test_storage_path(path: &Path) {
    let tmp = std::env::temp_dir();
    if !(path.starts_with(root()) || path.starts_with(&tmp)) {
        panic!(
            "test attempted to resolve user storage outside the test environment: {} \
             (expected under {} or {}). Call crate::test_env::ensure() first, and never \
             remove or point XDG_*/HOME outside the temp root.",
            path.display(),
            root().display(),
            tmp.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_points_home_and_xdg_at_the_temp_root() {
        ensure();
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for key in [
            "HOME",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
        ] {
            let value = std::env::var_os(key).expect("variable set by ensure");
            assert!(
                Path::new(&value).starts_with(root()),
                "{key} must be under the test root, got {value:?}"
            );
        }
    }

    #[test]
    fn draft_path_resolves_under_the_test_root() {
        ensure();
        // Read under the lock: headless drivers redirect XDG_DATA_HOME while holding it.
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = crate::builder::draft::draft_path();
        assert!(
            path.starts_with(root()),
            "draft path must be under the test root, got {}",
            path.display()
        );
    }

    #[test]
    #[should_panic(expected = "outside the test environment")]
    fn guard_rejects_paths_outside_the_test_root() {
        assert_test_storage_path(Path::new("/definitely/not/a/temp/dir/x.json"));
    }
}
