//! Hermetic test environment.
//!
//! Without this, `cargo test` writes into the developer's real
//! `~/.cache/cli-adventure-sheet` and `~/.local/share/cli-adventure-sheet`:
//! the unit tests build a real `App` (`App::new`), and `App::new` restores a
//! saved session (`check_saved_session`), which fetches the compendium and
//! the character list and caches them on disk.
//!
//! `ensure()` redirects `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`
//! and `HOME` into a temporary directory — but only for variables that are
//! not set yet, so a driver that already redirected them (see
//! `src/headless/mod.rs`) keeps its own values.

use std::path::PathBuf;
use std::sync::OnceLock;

/// The temporary root shared by the whole test process.
fn root() -> &'static PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("cad_testenv_{}", std::process::id()));
        for sub in ["cache", "config", "data", "home"] {
            let _ = std::fs::create_dir_all(dir.join(sub));
        }
        dir
    })
}

/// Redirect the storage directories into a temporary directory, once per
/// process. Variables that are already set are left alone.
pub fn ensure() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let root = root();
        let vars: [(&str, PathBuf); 4] = [
            ("XDG_CACHE_HOME", root.join("cache")),
            ("XDG_CONFIG_HOME", root.join("config")),
            ("XDG_DATA_HOME", root.join("data")),
            ("HOME", root.join("home")),
        ];
        for (key, value) in vars {
            if std::env::var_os(key).is_none() {
                // SAFETY: called once per process, before the tests that
                // read the environment; the tests of this crate run in
                // threads of one process, and no other thread mutates the
                // environment concurrently (the headless driver takes its own
                // process-wide lock for that).
                unsafe { std::env::set_var(key, &value) };
            }
        }
    });
}
