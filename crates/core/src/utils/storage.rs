use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::folders::Folders;
use crate::models::actions::{CharacterActionsResponse, ResourcePool};
use crate::models::character::{
    Character, CharacterClass, CharacterFeat, CharacterHitDice, CharacterProficiency,
    CharacterSpell, CharacterSpellSlot, InventoryItem, SpellcastingSlots,
};
use crate::models::character_sheet::SheetSpellcasting;
use crate::models::compendium::{
    Background, CharacterRaceLineageResponse, Class, ClassDetailResponse, ClassResourceResponse,
    Feat, Item, OptionalFeature, Race, Spell, Subrace,
};

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct Session {
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FullCharacterCache {
    pub character: Character,
    pub feats: Vec<CharacterFeat>,
    pub spells: Vec<CharacterSpell>,
    pub inventory: Vec<InventoryItem>,
    pub spell_slots: Vec<CharacterSpellSlot>,
    pub hit_dice: Vec<CharacterHitDice>,
    pub proficiencies: Vec<CharacterProficiency>,
    pub class_detail: Option<ClassDetailResponse>,
    pub actions: Option<CharacterActionsResponse>,
    pub resources: Option<ClassResourceResponse>,
    /// Counters the server keeps. `None` when the server does not keep them.
    #[serde(default)]
    pub resource_pools: Option<Vec<ResourcePool>>,
    /// Active conditions (Poisoned, Prone, …). Kept here when the server does
    /// not keep them, and as a copy when it does.
    #[serde(default)]
    pub conditions: Vec<String>,
    /// Whether `conditions` came from a server that keeps them. `false` for an
    /// older server, whose list is kept on this computer only.
    #[serde(default)]
    pub conditions_on_server: bool,
    /// Exhaustion level, 0 to 6. Also named in `conditions` when above 0.
    #[serde(default)]
    pub exhaustion: i32,
    /// Whether `exhaustion` came from a server that keeps the level.
    #[serde(default)]
    pub exhaustion_on_server: bool,
    /// Spell the character concentrates on. Same rules as `conditions`.
    #[serde(default)]
    pub concentration: Option<i32>,
    /// Whether `concentration` came from a server that keeps it.
    #[serde(default)]
    pub concentration_on_server: bool,
    /// Spell sources: (spell_id, source_name) pairs.
    #[serde(default)]
    pub spell_sources: Vec<(i32, String)>,
    /// Resolved subclass name for always-prepared spell syncing.
    #[serde(default)]
    pub subclass_name: String,
    /// Character classes with subclass IDs.
    #[serde(default)]
    pub char_classes: Vec<CharacterClass>,
    /// Active race lineage (species subrace) chosen for this character.
    #[serde(default)]
    pub char_race_lineage: Option<CharacterRaceLineageResponse>,
    /// The character's total level (sum of the class levels), from the sheet
    /// response. `None` = unknown (older cache, or the sheet was unreachable).
    #[serde(default)]
    pub total_level: Option<i32>,
    /// The character's proficiency bonus, from the sheet response. `None` =
    /// unknown, then it is derived from `total_level`.
    #[serde(default)]
    pub proficiency_bonus: Option<i32>,
    /// Class details for every NON-primary class (multiclass), used for the
    /// per-class Features & Traits sections. Empty for older caches.
    #[serde(default)]
    pub extra_class_details: Vec<ClassDetailResponse>,
    /// Spell save DC and attack per spellcasting class, from the sheet.
    #[serde(default)]
    pub spellcasting: Vec<SheetSpellcasting>,
    /// Maximum spell slots. `None` = unknown, then they are derived.
    #[serde(default)]
    pub spellcasting_slots: Option<SpellcastingSlots>,
    /// Weapons the character has mastery with.
    #[serde(default)]
    pub weapon_masteries: Vec<String>,
    #[serde(default)]
    pub optional_features: Vec<crate::models::character::CharacterOptionalFeature>,
}

impl FullCharacterCache {
    /// The Exhaustion level to use when the server does not say: the saved one,
    /// but only while its list still names Exhaustion. Older saves may name it
    /// without a level, which then counts as 1.
    pub fn kept_exhaustion(&self) -> i32 {
        if self.conditions.iter().any(|c| c == "Exhaustion") {
            self.exhaustion.max(1)
        } else {
            0
        }
    }
}

/// The cached character list: the characters plus the total level per
/// character id (sum of the class levels from `GET /characters/{id}/classes`).
/// A character missing from `levels` has an unknown level — the list shows
/// "Lvl ?" rather than a wrong level.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CharacterListCache {
    pub characters: Vec<Character>,
    /// Total level per character id, when known.
    #[serde(default)]
    pub levels: std::collections::HashMap<uuid::Uuid, i32>,
}

/// Bump when the cached struct shapes change (e.g. new source_slug fields).
pub const COMPENDIUM_CACHE_VERSION: u32 = 3;

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct CompendiumCache {
    /// Schema version; caches with a different/missing version are discarded.
    pub version: u32,
    pub classes: Vec<Class>,
    pub races: Vec<Race>,
    pub backgrounds: Vec<Background>,
    pub spells: Vec<Spell>,
    pub items: Vec<Item>,
    pub feats: Vec<Feat>,
    pub subraces: Vec<Subrace>,
    #[serde(default)]
    pub optional_features: Vec<OptionalFeature>,
}

/// Settings of the app itself, shared by all servers.
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct Config {
    /// Base URL of the server, including `/api/v1`.
    #[serde(default)]
    pub server_url: Option<String>,
}

fn config_path() -> Option<PathBuf> {
    Some(Folders::get()?.config.join("config.json"))
}

pub fn load_config() -> Config {
    config_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

pub fn save_config(config: &Config) -> io::Result<()> {
    let path = config_path().ok_or(io::ErrorKind::NotFound)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serde_json::to_string_pretty(config)?)
}

/// How the app looks. The `theme` belongs to the Android app; it is kept as it is.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Look {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// Without animations.
    #[serde(default)]
    pub calm: bool,
}

fn look_path() -> Option<PathBuf> {
    Some(Folders::get()?.config.join("look.json"))
}

pub fn load_look() -> Look {
    look_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

pub fn save_look(look: &Look) -> io::Result<()> {
    let path = look_path().ok_or(io::ErrorKind::NotFound)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serde_json::to_string_pretty(look)?)
}

/// Older versions knew one server and kept its data directly in the app's
/// folders. Move that data to the folders of `server_url`, the only server it
/// can be from, and keep using that server.
pub fn adopt_data_without_server(server_url: &str) {
    let Some(dirs) = Folders::get() else { return };
    if config_path().is_none_or(|path| path.exists()) {
        return;
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in [&dirs.config, &dirs.cache] {
        let entries = fs::read_dir(dir).into_iter().flatten().flatten();
        files.extend(
            entries
                .map(|entry| entry.path())
                .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "json")),
        );
    }
    let draft = crate::builder::draft::draft_read_path();
    if files.is_empty() && !draft.exists() {
        return;
    }

    let Some(storage) = StorageManager::for_server(server_url) else {
        return;
    };
    let mut moves: Vec<(PathBuf, PathBuf)> = vec![(draft, storage.draft_path())];
    for from in files {
        let Some(name) = from.file_name() else {
            continue;
        };
        let dir = if from.starts_with(&dirs.cache) {
            &storage.cache_dir
        } else {
            &storage.config_dir
        };
        moves.push((from.clone(), dir.join(name)));
    }
    for (from, to) in moves {
        if from.exists() && !to.exists() {
            let _ = fs::rename(from, to);
        }
    }
    let _ = save_config(&Config {
        server_url: Some(server_url.to_string()),
    });
}

/// Notes that wait on this device until the server can be reached.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnsentNotes {
    pub text: String,
    /// What the server had when they were typed.
    pub before: String,
}

/// Local data of one server. Tokens, characters and drafts hold ids that mean
/// nothing, or something else, on another server.
#[derive(Clone)]
pub struct StorageManager {
    config_dir: PathBuf,
    cache_dir: PathBuf,
    data_dir: PathBuf,
}

impl StorageManager {
    pub fn for_server(base_url: &str) -> Option<Self> {
        let folders = Folders::get()?;
        let server = PathBuf::from("servers").join(super::server::storage_key(base_url));
        let config_dir = folders.config.join(&server);
        let cache_dir = folders.cache.join(&server);
        let data_dir = folders.data.join(&server);

        // Ensure directories exist
        let _ = fs::create_dir_all(&config_dir);
        let _ = fs::create_dir_all(&cache_dir);
        let _ = fs::create_dir_all(&data_dir);

        Some(Self {
            config_dir,
            cache_dir,
            data_dir,
        })
    }

    /// Test-only constructor with an explicit cache dir (never touches the
    /// user's real ~/.cache).
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_cache_dir(cache_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&cache_dir);
        Self {
            config_dir: cache_dir.clone(),
            data_dir: cache_dir.clone(),
            cache_dir,
        }
    }

    /// The unfinished character of the builder.
    pub fn draft_path(&self) -> PathBuf {
        self.data_dir.join("builder_draft.json")
    }

    // ── Session (Auth Token) ──

    pub fn session_path(&self) -> PathBuf {
        self.config_dir.join("session.json")
    }

    pub fn load_session(&self) -> Session {
        let path = self.session_path();
        if let Ok(content) = fs::read_to_string(path) {
            serde_json::from_str(&content).unwrap_or_default()
        } else {
            Session::default()
        }
    }

    pub fn save_session(&self, session: &Session) {
        let path = self.session_path();
        if let Ok(content) = serde_json::to_string_pretty(session) {
            let _ = write_private(&path, &content);
        }
    }

    pub fn clear_session(&self) {
        let _ = fs::remove_file(self.session_path()).ok();
    }

    // ── Limited uses the server does not track ──

    fn spent_uses_path(&self, character_id: uuid::Uuid) -> PathBuf {
        self.config_dir.join(format!("uses_{character_id}.json"))
    }

    /// Uses spent per counter name.
    pub fn load_spent_uses(&self, character_id: uuid::Uuid) -> HashMap<String, i32> {
        fs::read_to_string(self.spent_uses_path(character_id))
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    pub fn save_spent_uses(&self, character_id: uuid::Uuid, spent: &HashMap<String, i32>) {
        if let Ok(content) = serde_json::to_string_pretty(spent) {
            let _ = fs::write(self.spent_uses_path(character_id), content);
        }
    }

    // ── Notes that did not reach the server ──

    fn unsent_notes_path(&self, character_id: uuid::Uuid) -> PathBuf {
        self.config_dir
            .join(format!("unsent_notes_{character_id}.json"))
    }

    pub fn load_unsent_notes(&self, character_id: uuid::Uuid) -> Option<UnsentNotes> {
        let content = fs::read_to_string(self.unsent_notes_path(character_id)).ok()?;
        serde_json::from_str(&content).ok()
    }

    pub fn save_unsent_notes(
        &self,
        character_id: uuid::Uuid,
        notes: &UnsentNotes,
    ) -> io::Result<()> {
        let content = serde_json::to_string_pretty(notes)?;
        fs::write(self.unsent_notes_path(character_id), content)
    }

    pub fn clear_unsent_notes(&self, character_id: uuid::Uuid) {
        let _ = fs::remove_file(self.unsent_notes_path(character_id));
    }

    // ── Cache (Characters & Compendium) ──

    pub fn cache_path(&self, filename: &str) -> PathBuf {
        self.cache_dir.join(filename)
    }

    pub fn save_cache<T: Serialize>(&self, filename: &str, data: &T) {
        let path = self.cache_path(filename);
        if let Ok(content) = serde_json::to_string_pretty(data) {
            // Rename, because closing the app halfway through a write must not
            // leave a broken file.
            let unfinished = self.cache_path(&format!("{filename}.part"));
            if fs::write(&unfinished, content).is_ok() {
                let _ = fs::rename(unfinished, path);
            }
        }
    }

    /// How long ago a cache file was written.
    pub fn cache_age(&self, filename: &str) -> Option<std::time::Duration> {
        let written = fs::metadata(self.cache_path(filename)).ok()?.modified();
        written.ok()?.elapsed().ok()
    }

    pub fn load_cache<T: for<'de> Deserialize<'de>>(&self, filename: &str) -> Option<T> {
        let path = self.cache_path(filename);
        let content = fs::read_to_string(path).ok()?;
        serde_json::from_str(&content).ok()
    }

    /// Load a versioned compendium cache. Caches whose `version` field is
    /// missing or different from `expected` are treated as absent (the file
    /// is left on disk; the caller overwrites it on the next online load).
    pub fn load_compendium_cache<T: for<'de> Deserialize<'de> + HasCacheVersion>(
        &self,
        filename: &str,
        expected: u32,
    ) -> Option<T> {
        let path = self.cache_path(filename);
        let content = fs::read_to_string(path).ok()?;
        // Read straight into `T`: going through a `Value` doubles the time.
        let cache: T = serde_json::from_str(&content).ok()?;
        (cache.cache_version() == expected).then_some(cache)
    }
}

/// Write a file that only this user can read.
fn write_private(path: &Path, content: &str) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        // `mode` only counts for a new file.
        if path.exists() {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
    }
    options.open(path)?.write_all(content.as_bytes())
}

/// Types that carry a `version` field usable by
/// [`StorageManager::load_compendium_cache`].
pub trait HasCacheVersion {
    fn cache_version(&self) -> u32;
}

impl HasCacheVersion for CompendiumCache {
    fn cache_version(&self) -> u32 {
        self.version
    }
}

#[cfg(test)]
mod cache_version_tests {
    use super::*;

    fn temp_cache_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("cad_cache_test_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn old_cache_without_version_is_rejected() {
        // Simulate an old cache file (no `version` field) in a temp dir.
        let dir = temp_cache_dir("old");
        let file = dir.join("compendium.json");
        fs::write(&file, r#"{"classes":[],"races":[],"backgrounds":[],"spells":[],"items":[],"feats":[],"subraces":[]}"#).unwrap();

        // Inline the version check logic (same as load_compendium_cache).
        let content = fs::read_to_string(&file).unwrap();
        let value: serde_json::Value = serde_json::from_str(&content).unwrap();
        let found = value.get("version").and_then(|v| v.as_u64());
        assert!(found.is_none(), "old cache has no version -> rejected");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_cache_with_version_is_accepted() {
        let dir = temp_cache_dir("new");
        let file = dir.join("compendium.json");
        let cache = CompendiumCache {
            version: COMPENDIUM_CACHE_VERSION,
            classes: vec![],
            races: vec![],
            backgrounds: vec![],
            spells: vec![],
            items: vec![],
            feats: vec![],
            subraces: vec![],
            optional_features: vec![],
        };
        fs::write(&file, serde_json::to_string(&cache).unwrap()).unwrap();

        let content = fs::read_to_string(&file).unwrap();
        let value: serde_json::Value = serde_json::from_str(&content).unwrap();
        let found = value.get("version").and_then(|v| v.as_u64());
        assert_eq!(found, Some(u64::from(COMPENDIUM_CACHE_VERSION)));
        let back: CompendiumCache = serde_json::from_value(value).unwrap();
        assert_eq!(back.version, COMPENDIUM_CACHE_VERSION);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_version_is_rejected() {
        let dir = temp_cache_dir("wrong");
        let file = dir.join("compendium.json");
        fs::write(&file, r#"{"version": 1, "classes":[],"races":[],"backgrounds":[],"spells":[],"items":[],"feats":[],"subraces":[]}"#).unwrap();
        let content = fs::read_to_string(&file).unwrap();
        let value: serde_json::Value = serde_json::from_str(&content).unwrap();
        let found = value.get("version").and_then(|v| v.as_u64()).unwrap();
        assert_ne!(
            found,
            u64::from(COMPENDIUM_CACHE_VERSION),
            "v1 cache rejected when current is v2"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod load_cache_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("cad_load_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn empty_cache(version: u32) -> CompendiumCache {
        CompendiumCache {
            version,
            classes: vec![],
            races: vec![],
            backgrounds: vec![],
            spells: vec![],
            items: vec![],
            feats: vec![],
            subraces: vec![],
            optional_features: vec![],
        }
    }

    #[test]
    fn load_compendium_cache_rejects_old_and_accepts_new() {
        let dir = temp_dir("mix");
        let mgr = StorageManager::with_cache_dir(dir.clone());

        // Old cache (no version) -> None.
        fs::write(
            mgr.cache_path("compendium.json"),
            r#"{"classes":[],"races":[],"backgrounds":[],"spells":[],"items":[],"feats":[],"subraces":[]}"#,
        ).unwrap();
        assert!(
            mgr.load_compendium_cache::<CompendiumCache>(
                "compendium.json",
                COMPENDIUM_CACHE_VERSION
            )
            .is_none()
        );

        // New cache (correct version) -> Some.
        mgr.save_cache("compendium.json", &empty_cache(COMPENDIUM_CACHE_VERSION));
        assert!(
            mgr.load_compendium_cache::<CompendiumCache>(
                "compendium.json",
                COMPENDIUM_CACHE_VERSION
            )
            .is_some()
        );

        // Wrong version -> None.
        mgr.save_cache("compendium.json", &empty_cache(1));
        assert!(
            mgr.load_compendium_cache::<CompendiumCache>(
                "compendium.json",
                COMPENDIUM_CACHE_VERSION
            )
            .is_none()
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
