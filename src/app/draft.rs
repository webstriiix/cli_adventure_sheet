//! Local builder-draft persistence.
//!
//! The builder NEVER creates server-side drafts any more. Every choice made in
//! the wizard is written to a versioned JSON file in the user's data
//! directory (`<data dir>/cli_adventure_sheet/builder_draft.json`) so the
//! wizard can be resumed offline and after a restart.
//!
//! - Writes are atomic: serialize → write a unique `<name>.<pid>.<n>.tmp` in
//!   the same directory → rename over the target. Unique temp names keep
//!   concurrent writers from clobbering each other's temp file.
//! - The file is versioned (`version: 1`); an unknown version or corrupt JSON
//!   is reported to the caller, never panics.
//! - The file is deleted after a successful final save or an explicit
//!   discard.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Per-process counter so every save gets its own temp file name.
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Current on-disk draft format version.
pub const DRAFT_VERSION: u32 = 1;

/// Everything the builder needs to restore a half-finished character.
///
/// `version` is first so a corrupt/old file is rejected early. Every field
/// here mirrors a `BuilderState` choice.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BuilderDraft {
    /// On-disk format version — must equal [`DRAFT_VERSION`].
    pub version: u32,
    /// Index of the wizard step, following the `CharacterCreationStep` order.
    pub step_index: usize,
    pub class_id: Option<i32>,
    pub level: i32,
    pub subclass_id: Option<i32>,
    pub name: String,
    pub personality: String,
    // ── Details (`step_details`) ──
    pub age: String,
    pub height: String,
    pub weight: String,
    pub appearance: String,
    pub alignment: String,
    pub ideal: String,
    pub bond: String,
    pub flaw: String,
    // ── Background ──
    pub background_id: Option<i32>,
    #[serde(default)]
    pub bg_ability_bonuses: [i32; 6],
    #[serde(default)]
    pub background_feat_id: Option<i32>,
    #[serde(default)]
    pub background_skill_replacements: Vec<String>,
    #[serde(default)]
    pub grant_choices: std::collections::BTreeMap<String, Vec<String>>,
    // ── Species / lineage ──
    pub species_id: Option<i32>,
    pub lineage_id: Option<i32>,
    pub race_lineage_id: Option<i32>,
    pub lineage_spellcasting_ability: Option<String>,
    pub lineage_chosen_cantrip: Option<String>,
    pub keen_senses_choice: Option<String>,
    pub race_skill_choice: Option<String>,
    // ── Skill choices ──
    pub skill_choices: Vec<String>,
    pub feat_skill_choices: Vec<String>,
    pub weapon_mastery_choices: Vec<String>,
    // ── Spells & languages ──
    pub known_spells: Vec<i32>,
    pub chosen_languages: Vec<String>,
    // ── Abilities & equipment ──
    pub abilities: [i32; 6],
    pub bg_ability_bonuses_applied: [i32; 6],
    #[serde(default)]
    pub equipment_picks: std::collections::BTreeMap<String, usize>,
    #[serde(default)]
    pub equipment_skipped: bool,
    #[serde(default)]
    pub spell_picks: Vec<crate::models::app_state::BuilderSpellPick>,
    /// HP method for level-ups: "average" (default) or "auto".
    /// `#[serde(default)]` keeps old draft files (no field) valid.
    #[serde(default)]
    pub hp_method: String,
    /// Expertise picked from a class feature (e.g. Wizard Scholar).
    #[serde(default)]
    pub expertise_choice: Option<String>,
    /// Structured ASI / feat choices keyed by (class_id, level).
    #[serde(default)]
    pub structured_asi_choices: Vec<crate::models::app_state::BuilderAsiChoice>,
    /// Multiclass entries (index 0 is the primary class). Empty for single-class drafts.
    #[serde(default)]
    pub multiclass_entries: Vec<crate::models::app_state::BuilderClassEntry>,
}

impl BuilderDraft {
    /// An empty draft at the first step, so callers always have a value.
    #[allow(dead_code)] // handy constructor for tests / future callers
    pub fn empty() -> Self {
        Self {
            version: DRAFT_VERSION,
            step_index: 0,
            class_id: None,
            level: 1,
            subclass_id: None,
            name: String::new(),
            personality: String::new(),
            age: String::new(),
            height: String::new(),
            weight: String::new(),
            appearance: String::new(),
            alignment: String::new(),
            ideal: String::new(),
            bond: String::new(),
            flaw: String::new(),
            background_id: None,
            bg_ability_bonuses: [0; 6],
            background_feat_id: None,
            background_skill_replacements: Vec::new(),
            grant_choices: std::collections::BTreeMap::new(),
            species_id: None,
            lineage_id: None,
            race_lineage_id: None,
            lineage_spellcasting_ability: None,
            lineage_chosen_cantrip: None,
            keen_senses_choice: None,
            race_skill_choice: None,
            skill_choices: Vec::new(),
            feat_skill_choices: Vec::new(),
            weapon_mastery_choices: Vec::new(),
            known_spells: Vec::new(),
            chosen_languages: Vec::new(),
            abilities: [10; 6],
            bg_ability_bonuses_applied: [0; 6],
            equipment_picks: std::collections::BTreeMap::new(),
            equipment_skipped: false,
            spell_picks: Vec::new(),
            hp_method: "average".to_string(),
            expertise_choice: None,
            structured_asi_choices: Vec::new(),
            multiclass_entries: Vec::new(),
        }
    }
}

/// Why loading a draft failed (so the caller can offer Discard).
#[derive(Debug)]
pub enum DraftLoadError {
    /// No draft file exists.
    NotFound,
    /// File existed but could not be read.
    Io(io::Error),
    /// File contained invalid JSON or a wrong shape.
    Corrupt(String),
    /// `version` was not `DRAFT_VERSION`.
    UnknownVersion(u64),
}

impl std::fmt::Display for DraftLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DraftLoadError::NotFound => write!(f, "no draft file"),
            DraftLoadError::Io(e) => write!(f, "cannot read draft: {e}"),
            DraftLoadError::Corrupt(msg) => write!(f, "draft is corrupted: {msg}"),
            DraftLoadError::UnknownVersion(v) => {
                write!(f, "draft version {v} is not supported")
            }
        }
    }
}

/// Resolve the draft file path: `<project data dir>/builder_draft.json`.
///
/// The project data dir comes from `directories::ProjectDirs`, exactly like
/// [`crate::utils::storage::StorageManager`] derives its config and cache
/// dirs. That means `$XDG_DATA_HOME` is honoured on Linux (an absolute value
/// only, per the XDG spec) and `~/.local/share` is the fallback, so the draft
/// always lands next to the rest of the app's state instead of in the user's
/// real home when a caller redirects XDG. Falls back to a temp dir when no
/// home directory is resolvable, so the builder keeps working.
pub fn draft_path() -> PathBuf {
    project_data_dir()
        .map(|d| d.join("builder_draft.json"))
        .unwrap_or_else(|| std::env::temp_dir().join("cli_adventure_sheet/builder_draft.json"))
}

/// Pre-fix layout: the old code appended `cli_adventure_sheet` to the
/// project data dir a second time, so drafts written before the fix live in
/// `<data dir>/cli_adventure_sheet/builder_draft.json`. Read-only fallback:
/// never written to, only consulted when [`draft_path`] has no file.
fn legacy_draft_path() -> Option<PathBuf> {
    project_data_dir().map(|d| d.join("cli_adventure_sheet").join("builder_draft.json"))
}

/// The data directory shared with the rest of the app's local state.
fn project_data_dir() -> Option<PathBuf> {
    let dir = directories::ProjectDirs::from("com", "webstriix", "cli-adventure-sheet")
        .map(|d| d.data_dir().to_path_buf());
    #[cfg(test)]
    if let Some(d) = &dir {
        crate::test_env::assert_test_storage_path(d);
    }
    dir
}

/// Resolve the draft file to READ: the current path when it exists,
/// otherwise the pre-fix legacy path when that exists (so a draft written
/// before the path fix is still resumable). Writing always uses
/// [`draft_path`]; the legacy file is never modified or deleted.
pub fn draft_read_path() -> PathBuf {
    let current = draft_path();
    if current.exists() {
        return current;
    }
    match legacy_draft_path() {
        Some(legacy) if legacy.exists() && legacy != current => legacy,
        _ => current,
    }
}

/// Load the draft from `path`, or report why it could not be loaded.
pub fn load_from(path: &Path) -> Result<BuilderDraft, DraftLoadError> {
    if !path.exists() {
        return Err(DraftLoadError::NotFound);
    }
    let text = fs::read_to_string(path).map_err(DraftLoadError::Io)?;

    // Parse into a loose Value first so we can validate `version` separately
    // from the full struct (a new field in a future version must not look
    // "corrupt").
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| DraftLoadError::Corrupt(e.to_string()))?;
    let version = value
        .get("version")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| DraftLoadError::Corrupt("missing `version`".to_string()))?;
    if version != u64::from(DRAFT_VERSION) {
        return Err(DraftLoadError::UnknownVersion(version));
    }
    serde_json::from_value::<BuilderDraft>(value)
        .map_err(|e| DraftLoadError::Corrupt(e.to_string()))
}

/// Atomically write `draft` to `path` (temp file + rename).
///
/// Creates parent directories as needed. On any error the temp file is
/// removed so no partial write is left behind.
pub fn save_to(path: &Path, draft: &BuilderDraft) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(draft)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    // Temp file in the same directory (rename across filesystems is not atomic).
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "builder_draft.json".to_string());
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{}.{}.{}.tmp", file_name, std::process::id(), n));
    fs::write(&tmp, json).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Delete the draft file if present. Missing file is not an error.
pub fn delete_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Convenience: does a draft exist at the default location?
#[allow(dead_code)] // used by tests / future callers
pub fn draft_exists() -> bool {
    draft_path().exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> BuilderDraft {
        BuilderDraft {
            version: DRAFT_VERSION,
            step_index: 3,
            class_id: Some(27),
            level: 5,
            subclass_id: Some(132),
            name: "Legolas".into(),
            personality: "Always polite.".into(),
            age: "120".into(),
            height: "5'10\"".into(),
            weight: "130".into(),
            appearance: "Blond".into(),
            alignment: "Chaotic Good".into(),
            ideal: "Freedom".into(),
            bond: "My bow".into(),
            flaw: "Reckless".into(),
            background_id: Some(4),
            bg_ability_bonuses: [0, 2, 1, 0, 0, 0],
            background_feat_id: Some(9),
            background_skill_replacements: vec!["Stealth".into()],
            grant_choices: std::collections::BTreeMap::new(),
            species_id: Some(1),
            lineage_id: Some(3),
            race_lineage_id: Some(3),
            lineage_spellcasting_ability: Some("wis".into()),
            lineage_chosen_cantrip: Some("Minor Illusion".into()),
            keen_senses_choice: Some("insight".into()),
            race_skill_choice: Some("Perception".into()),
            skill_choices: vec!["Arcana".into(), "History".into()],
            feat_skill_choices: vec!["Insight".into()],
            weapon_mastery_choices: vec!["Longsword".into()],
            known_spells: vec![11, 42],
            chosen_languages: vec!["Elvish".into(), "Draconic".into()],
            abilities: [10, 14, 12, 10, 10, 10],
            bg_ability_bonuses_applied: [0, 2, 0, 0, 1, 0],
            equipment_picks: [("class:0".to_string(), 1)].into(),
            equipment_skipped: false,
            spell_picks: vec![crate::models::app_state::BuilderSpellPick {
                source: "class:27".into(),
                spell_id: 11,
                prepared: true,
                in_spellbook: true,
            }],
            hp_method: "average".to_string(),
            expertise_choice: Some("Arcana".into()),
            structured_asi_choices: vec![crate::models::app_state::BuilderAsiChoice {
                class_id: 27,
                level: 4,
                bumps: [0, 0, 0, 2, 0, 0],
                feat_id: None,
                label: "+2 Intelligence".into(),
            }],
            multiclass_entries: vec![crate::models::app_state::BuilderClassEntry {
                class_id: 27,
                class_name: "Wizard".into(),
                source_slug: "XPHB".into(),
                level: 5,
                subclass_id: Some(132),
                subclass_short_name: Some("Abjuration".into()),
                subclass_unlock_level: 3,
            }],
        }
    }

    /// A draft file inside its OWN directory, so the `*.tmp` sweeps in
    /// `remove_tmp_siblings` never touch another test's in-flight temp files
    /// (all tests would otherwise share `std::env::temp_dir()`).
    struct TempFile(PathBuf);
    impl TempFile {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "cadraft_test_{}_{}_{}",
                name,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&dir).expect("create test dir");
            TempFile(dir.join("builder_draft.json"))
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
            remove_tmp_siblings(&self.0);
            if let Some(dir) = self.0.parent() {
                let _ = fs::remove_dir(dir);
            }
        }
    }

    #[test]
    fn draft_roundtrip_keeps_structured_asi_choices() {
        let d = sample();
        let json = serde_json::to_string(&d).expect("serialize");
        let back: BuilderDraft = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.structured_asi_choices, d.structured_asi_choices);
        assert_eq!(back.structured_asi_choices.len(), 1);
        assert_eq!(back.structured_asi_choices[0].bumps[3], 2);
    }

    #[test]
    fn draft_roundtrip_keeps_multiclass_entries() {
        let d = sample();
        let json = serde_json::to_string(&d).expect("serialize");
        let back: BuilderDraft = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.multiclass_entries, d.multiclass_entries);
        assert_eq!(back.multiclass_entries[0].subclass_unlock_level, 3);
        let mut v: serde_json::Value = serde_json::to_value(sample()).expect("to value");
        v.as_object_mut().unwrap().remove("multiclass_entries");
        let legacy: BuilderDraft = serde_json::from_value(v).expect("legacy draft loads");
        assert!(legacy.multiclass_entries.is_empty());
    }

    #[test]
    fn draft_without_structured_asi_field_loads_empty() {
        let mut v: serde_json::Value = serde_json::to_value(sample()).expect("to value");
        v.as_object_mut().unwrap().remove("structured_asi_choices");
        let back: BuilderDraft = serde_json::from_value(v).expect("legacy draft loads");
        assert!(back.structured_asi_choices.is_empty());
    }

    #[test]
    fn serde_roundtrip_full_draft() {
        let d = sample();
        let json = serde_json::to_string(&d).expect("serialize");
        let back: BuilderDraft = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(d, back, "full draft must round-trip losslessly");
    }

    /// True when no `*.tmp` file is left next to `path`.
    fn no_tmp_files_in_dir(path: &Path) -> bool {
        let dir = path.parent().expect("parent dir");
        fs::read_dir(dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .all(|e| e.path().extension().and_then(|x| x.to_str()) != Some("tmp"))
    }

    /// Remove any `*.tmp` siblings created by a test's draft file.
    fn remove_tmp_siblings(path: &Path) {
        let Some(dir) = path.parent() else { return };
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("tmp") {
                let _ = fs::remove_file(p);
            }
        }
    }

    #[test]
    fn concurrent_save_to_same_path_never_fails() {
        let tf = TempFile::new("concurrent");
        let d = sample();
        let path = tf.path().to_path_buf();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                let d = d.clone();
                std::thread::spawn(move || {
                    (0..20)
                        .map(|_| save_to(&path, &d).is_ok())
                        .collect::<Vec<bool>>()
                })
            })
            .collect();
        for h in handles {
            let results = h.join().expect("thread");
            assert!(results.iter().all(|ok| *ok), "every save must succeed");
        }
        assert!(no_tmp_files_in_dir(&path), "no temp files may remain");
        assert_eq!(load_from(&path).expect("load"), d);
    }

    #[test]
    fn atomic_write_then_load_roundtrip() {
        let tf = TempFile::new("roundtrip");
        let d = sample();
        save_to(tf.path(), &d).expect("save");
        assert!(tf.path().exists());
        assert!(
            no_tmp_files_in_dir(tf.path()),
            "temp file must be renamed away"
        );
        let back = load_from(tf.path()).expect("load");
        assert_eq!(d, back);
    }

    /// Old drafts predate `expertise_choice`; they must still load.
    #[test]
    fn draft_without_expertise_field_loads_as_none() {
        let mut v = serde_json::to_value(sample()).expect("value");
        v.as_object_mut().unwrap().remove("expertise_choice");
        let back: BuilderDraft = serde_json::from_value(v).expect("old draft loads");
        assert_eq!(back.expertise_choice, None);
    }

    #[test]
    fn corrupted_json_is_reported_not_panicking() {
        let tf = TempFile::new("corrupt");
        fs::write(tf.path(), "{ this is not json ").unwrap();
        match load_from(tf.path()) {
            Err(DraftLoadError::Corrupt(_)) => {}
            other => panic!("expected Corrupt, got {other:?}"),
        }
    }

    #[test]
    fn unknown_version_is_reported() {
        let tf = TempFile::new("version");
        fs::write(tf.path(), r#"{"version": 99, "step_index": 0}"#).unwrap();
        match load_from(tf.path()) {
            Err(DraftLoadError::UnknownVersion(99)) => {}
            other => panic!("expected UnknownVersion(99), got {other:?}"),
        }
    }

    #[test]
    fn missing_version_is_corrupt() {
        let tf = TempFile::new("noversion");
        fs::write(tf.path(), r#"{"step_index": 0}"#).unwrap();
        match load_from(tf.path()) {
            Err(DraftLoadError::Corrupt(_)) => {}
            other => panic!("expected Corrupt, got {other:?}"),
        }
    }

    #[test]
    fn not_found_when_absent() {
        let tf = TempFile::new("absent");
        match load_from(tf.path()) {
            Err(DraftLoadError::NotFound) => {}
            other => panic!("expected NotFound, got {other:?}"),
        }
    }

    #[test]
    fn delete_is_idempotent() {
        let tf = TempFile::new("delete");
        save_to(tf.path(), &sample()).unwrap();
        delete_file(tf.path()).unwrap();
        assert!(!tf.path().exists());
        // Second delete: no error.
        delete_file(tf.path()).unwrap();
    }

    #[test]
    fn save_creates_parent_dirs() {
        let mut base = std::env::temp_dir();
        base.push(format!("cadraft_dir_{}", std::process::id()));
        let nested = base.join("sub").join("builder_draft.json");
        save_to(&nested, &sample()).expect("save into nested dir");
        assert!(nested.exists());
        let _ = fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod xdg_tests {
    use super::*;

    /// Run `f` with `XDG_DATA_HOME` set to `value`, under the crate-wide env
    /// lock. The previous value is restored (never removed) afterwards.
    fn with_xdg_data_home<T>(value: &str, f: impl FnOnce() -> T) -> T {
        crate::test_env::ensure();
        let _guard = crate::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let saved = std::env::var_os("XDG_DATA_HOME");
        unsafe {
            std::env::set_var("XDG_DATA_HOME", value);
        }
        let out = f();
        if let Some(saved) = saved {
            unsafe {
                std::env::set_var("XDG_DATA_HOME", saved);
            }
        }
        out
    }

    #[test]
    fn draft_path_honors_xdg_data_home() {
        let tmp = std::env::temp_dir().join(format!("cad_xdg_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let tmp_str = tmp.to_string_lossy().to_string();
        let p = with_xdg_data_home(&tmp_str, draft_path);
        assert!(
            p.starts_with(&tmp),
            "expected under XDG_DATA_HOME, got {}",
            p.display()
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// The draft must sit directly in the project data dir (same layout as the
    /// app's config/cache dirs), not in a second, duplicated subdirectory.
    #[test]
    fn draft_path_has_no_duplicate_project_dir() {
        let tmp = std::env::temp_dir().join(format!("cad_xdg2_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let tmp_str = tmp.to_string_lossy().to_string();
        let p = with_xdg_data_home(&tmp_str, draft_path);
        assert_eq!(
            p.parent().and_then(|d| d.file_name()),
            Some(std::ffi::OsStr::new("cli-adventure-sheet")),
            "draft should live in <data>/cli-adventure-sheet, got {}",
            p.display()
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// A relative XDG_DATA_HOME is invalid per the XDG spec and must be
    /// ignored (the `directories` crate does the same), never used verbatim.
    #[test]
    fn relative_xdg_data_home_is_ignored() {
        let p = with_xdg_data_home("relative-data-dir", draft_path);
        assert!(
            !p.to_string_lossy().contains("relative-data-dir"),
            "relative XDG_DATA_HOME must be ignored, got {}",
            p.display()
        );
    }

    /// Writing through the resolved path really creates the file in a
    /// redirected XDG root (not in the user's home).
    #[test]
    fn draft_save_writes_into_redirected_xdg_root() {
        let tmp = std::env::temp_dir().join(format!("cad_xdg3_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let tmp_str = tmp.to_string_lossy().to_string();
        let path = with_xdg_data_home(&tmp_str, draft_path);
        let mut draft = BuilderDraft::empty();
        draft.name = "Redirected".to_string();
        save_to(&path, &draft).expect("save into redirected XDG root");
        assert!(path.exists(), "draft must exist at {}", path.display());
        let back = load_from(&path).expect("load back");
        assert_eq!(back.name, "Redirected");
        assert!(
            path.starts_with(&tmp),
            "draft written outside XDG root: {}",
            path.display()
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// A draft written by the pre-fix code (double `cli_adventure_sheet`
    /// segment) must still be found for reading when the new path is empty.
    #[test]
    fn legacy_draft_is_read_when_new_path_absent() {
        let tmp = std::env::temp_dir().join(format!("cad_xdg4_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let tmp_str = tmp.to_string_lossy().to_string();
        let legacy = with_xdg_data_home(&tmp_str, || {
            legacy_draft_path().expect("legacy path resolvable")
        });
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        let mut draft = BuilderDraft::empty();
        draft.name = "Old layout".to_string();
        save_to(&legacy, &draft).expect("write legacy draft");

        let read = with_xdg_data_home(&tmp_str, draft_read_path);
        assert_eq!(read, legacy, "must fall back to the legacy path");
        let back = load_from(&read).expect("legacy draft loads");
        assert_eq!(back.name, "Old layout");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// The new path wins whenever it exists, even if a legacy file also does.
    #[test]
    fn new_path_wins_over_legacy() {
        let tmp = std::env::temp_dir().join(format!("cad_xdg5_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let tmp_str = tmp.to_string_lossy().to_string();
        let (current, legacy) = with_xdg_data_home(&tmp_str, || {
            (draft_path(), legacy_draft_path().expect("legacy path"))
        });
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        save_to(&legacy, &BuilderDraft::empty()).expect("legacy");
        let mut fresh = BuilderDraft::empty();
        fresh.name = "New layout".to_string();
        save_to(&current, &fresh).expect("current");

        let read = with_xdg_data_home(&tmp_str, draft_read_path);
        assert_eq!(read, current, "current path must win");
        assert_eq!(load_from(&read).unwrap().name, "New layout");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Reading through the fallback must never create or modify the legacy
    /// file (it is read-only compatibility, not a second write target).
    #[test]
    fn legacy_fallback_never_writes_legacy_file() {
        let tmp = std::env::temp_dir().join(format!("cad_xdg6_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let tmp_str = tmp.to_string_lossy().to_string();
        let legacy = with_xdg_data_home(&tmp_str, || legacy_draft_path().expect("legacy path"));
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        save_to(&legacy, &BuilderDraft::empty()).expect("legacy");
        let before = std::fs::metadata(&legacy).unwrap().modified().unwrap();

        let _ = with_xdg_data_home(&tmp_str, draft_read_path);
        // Saving must go to the new path only.
        let mut draft = BuilderDraft::empty();
        draft.name = "Resumed".to_string();
        let target = with_xdg_data_home(&tmp_str, draft_path);
        save_to(&target, &draft).expect("save");
        assert!(target.exists());
        let after = std::fs::metadata(&legacy).unwrap().modified().unwrap();
        assert_eq!(before, after, "legacy file must not be rewritten");
        assert_eq!(load_from(&legacy).unwrap().name, "");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
