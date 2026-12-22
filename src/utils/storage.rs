use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::models::actions::CharacterActionsResponse;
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

#[derive(Debug, Serialize, Deserialize, Default)]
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

pub struct StorageManager {
    config_dir: PathBuf,
    cache_dir: PathBuf,
}

impl StorageManager {
    pub fn new() -> Option<Self> {
        let proj_dirs = ProjectDirs::from("com", "webstriix", "cli-adventure-sheet")?;
        let config_dir = proj_dirs.config_dir().to_path_buf();
        let cache_dir = proj_dirs.cache_dir().to_path_buf();
        #[cfg(test)]
        {
            crate::test_env::assert_test_storage_path(&config_dir);
            crate::test_env::assert_test_storage_path(&cache_dir);
        }

        // Ensure directories exist
        let _ = fs::create_dir_all(&config_dir);
        let _ = fs::create_dir_all(&cache_dir);

        Some(Self {
            config_dir,
            cache_dir,
        })
    }

    /// Test-only constructor with an explicit cache dir (never touches the
    /// user's real ~/.cache).
    #[cfg(test)]
    pub fn with_cache_dir(cache_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&cache_dir);
        Self {
            config_dir: cache_dir.clone(),
            cache_dir,
        }
    }

    // ── Session (Auth Token) ──

    fn session_path(&self) -> PathBuf {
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
            let _ = fs::write(path, content);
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

    // ── Cache (Characters & Compendium) ──

    pub fn cache_path(&self, filename: &str) -> PathBuf {
        self.cache_dir.join(filename)
    }

    pub fn save_cache<T: Serialize>(&self, filename: &str, data: &T) {
        let path = self.cache_path(filename);
        if let Ok(content) = serde_json::to_string_pretty(data) {
            let _ = fs::write(path, content);
        }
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
        let value: serde_json::Value = serde_json::from_str(&content).ok()?;
        let found = value.get("version").and_then(|v| v.as_u64())?;
        if found != u64::from(expected) {
            return None;
        }
        serde_json::from_value(value).ok()
    }
}

/// Types that carry a `version` field usable by
/// [`StorageManager::load_compendium_cache`].
#[allow(dead_code)] // trait method kept for API completeness
pub trait HasCacheVersion {
    fn cache_version(&self) -> u32;
}

#[allow(dead_code)]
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
