//! Where the app keeps its files on this device.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use directories::ProjectDirs;

static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Keep every file under `root`, for a system without a home folder such as
/// Android, where only the app itself knows its folder. Call it once, before
/// anything else of this library. Returns `false` when a folder was already set.
pub fn use_folder(root: impl Into<PathBuf>) -> bool {
    ROOT.set(root.into()).is_ok()
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Folders {
    pub config: PathBuf,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub logs: PathBuf,
}

impl Folders {
    /// The folders below the one given to [`use_folder`], or else the usual ones
    /// of the system. `None` when the system has no home folder.
    pub fn get() -> Option<Self> {
        let folders = match ROOT.get() {
            Some(root) => Self::under(root),
            None => Self::of_system()?,
        };
        #[cfg(any(test, feature = "test-support"))]
        if ROOT.get().is_none() {
            for dir in [
                &folders.config,
                &folders.cache,
                &folders.data,
                &folders.logs,
            ] {
                crate::test_env::assert_test_storage_path(dir);
            }
        }
        Some(folders)
    }

    fn under(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            cache: root.join("cache"),
            data: root.join("data"),
            logs: root.join("logs"),
        }
    }

    fn of_system() -> Option<Self> {
        // Tests redirect these variables, which only Linux looks at by itself.
        #[cfg(all(
            any(test, feature = "test-support", feature = "headless"),
            not(target_os = "linux")
        ))]
        if let Some(folders) = Self::of_variables() {
            return Some(folders);
        }
        let dirs = ProjectDirs::from("com", "webstriix", "cli-adventure-sheet")?;
        Some(Self {
            config: dirs.config_dir().to_path_buf(),
            cache: dirs.cache_dir().to_path_buf(),
            data: dirs.data_dir().to_path_buf(),
            // Systems without a state folder use the local data folder.
            logs: match dirs.state_dir() {
                Some(state) => state.to_path_buf(),
                None => dirs.data_local_dir().join("logs"),
            },
        })
    }

    #[cfg(all(
        any(test, feature = "test-support", feature = "headless"),
        not(target_os = "linux")
    ))]
    fn of_variables() -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let folder = |name, usual| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|dir| dir.is_absolute())
                .unwrap_or_else(|| home.join(usual))
                .join("cli-adventure-sheet")
        };
        Some(Self {
            config: folder("XDG_CONFIG_HOME", ".config"),
            cache: folder("XDG_CACHE_HOME", ".cache"),
            data: folder("XDG_DATA_HOME", ".local/share"),
            logs: folder("XDG_STATE_HOME", ".local/state"),
        })
    }
}
