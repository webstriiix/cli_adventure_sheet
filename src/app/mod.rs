use crossterm::event::{Event, KeyCode, KeyModifiers};
use ratatui::Frame;
use std::collections::HashMap;
use uuid::Uuid;

use crate::client::ApiClient;
use crate::models::{
    app_state::{BuilderState, CharacterCreationStep, Screen},
    character::{Character, CharacterClass, CharacterFeat, CharacterSpell, InventoryItem},
    compendium::{
        Background, CharacterRaceLineageResponse, Class, ClassFeature, Feat, Item, Race, Spell,
        SubclassFeature, Subrace,
    },
};
use crate::ui;
use crate::utils::storage::{CharacterListCache, StorageManager};

pub mod actions_view;
pub mod ui_state;
pub use ui_state::UiState;

pub mod builder_spells;
pub mod character;
pub mod class_options;
pub mod class_passives;
#[cfg(test)]
mod class_passives_tests;
pub mod creature_size;
pub mod draft;
pub mod equipment;
pub mod events;
pub mod feats;
pub mod import;
pub mod inventory;
pub mod levelup;
pub mod multiclass;
pub mod server;
pub mod species_options;
pub mod spells;
pub mod submission;
mod temp_hp;
mod weapon_training;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeaturesSubTab {
    All,
    ClassFeatures,
    SpeciesTraits,
    Feats,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AsiMode {
    PlusOneTwo, // +1/+1 to two abilities
}

#[derive(Debug, Clone, PartialEq)]
pub enum LevelUpPrompt {
    SubclassChoice { class_id: i32, class_name: String },
    AsiOrFeat { class_name: String },
}

/// Features & Traits for one of the character's classes, filtered to that
/// class's own level (not the character's total level).
#[derive(Debug, Clone, Default)]
pub struct ClassFeatureSection {
    pub class_name: String,
    pub class_level: i32,
    pub subclass_name: String,
    pub features: Vec<ClassFeature>,
    pub subclass_features: Vec<SubclassFeature>,
}

/// Application state.
///
/// Domain / infrastructure fields live directly on `App`.  All TUI
/// navigation, widget, and modal state lives in `app.ui` (`UiState`).
///
/// `App` implements `Deref<Target = UiState>` so that existing call-sites
/// (`app.screen`, `app.sidebar_focused`, …) continue to compile during the
/// transition to explicit `app.ui.*` access.
pub struct App {
    // ── Infrastructure ────────────────────────────────────────────────────────
    pub client: ApiClient,
    pub rt: tokio::runtime::Handle,
    pub storage: StorageManager,
    pub is_offline: bool,
    /// The server comes from the environment and cannot be changed here.
    pub server_fixed: bool,

    // ── TUI / navigation state (all fields in here) ───────────────────────────
    pub ui: UiState,

    // ── Character builder ─────────────────────────────────────────────────────
    pub builder: BuilderState,

    // ── Compendium reference data ─────────────────────────────────────────────
    pub classes: Vec<Class>,
    pub races: Vec<Race>,
    pub backgrounds: Vec<Background>,
    pub subraces: Vec<Subrace>,

    // ── Character list ────────────────────────────────────────────────────────
    pub characters: Vec<Character>,
    /// Total level per character id, from `GET /characters/{id}/classes`.
    /// Missing id = level unknown (the list shows "Lvl ?").
    pub character_levels: HashMap<Uuid, i32>,

    // ── Active character domain data ──────────────────────────────────────────
    pub active_character: Option<Character>,
    /// The active character's total level (sum of class levels), from the
    /// sheet response. `None` = unknown.
    pub active_total_level: Option<i32>,
    pub active_sheet_spellcasting: Vec<crate::models::character_sheet::SheetSpellcasting>,
    /// The active character's proficiency bonus, from the sheet response.
    /// `None` = unknown, then it is derived from `active_total_level`.
    pub active_proficiency_bonus: Option<i32>,
    pub char_feats: Vec<CharacterFeat>,
    pub char_weapon_masteries: Vec<String>,
    pub char_spells: Vec<CharacterSpell>,
    /// spell_id → source label ("Spellbook", "Paladin", "Oath of Devotion", …)
    pub spell_sources: HashMap<i32, String>,
    pub char_inventory: Vec<InventoryItem>,
    pub char_proficiencies: Vec<crate::models::CharacterProficiency>,
    pub char_classes: Vec<CharacterClass>,
    pub char_race_name: String,
    pub char_class_name: String,
    /// Caster progression from class data ("full", "1/2", "1/3", …).
    pub char_caster_progression: String,
    pub char_bg_name: String,
    pub active_class_id: i32,
    /// Skill proficiencies from background + class choices.
    pub char_chosen_skills: Vec<String>,
    /// Skills with double proficiency (expertise).
    pub char_expertise_skills: Vec<String>,
    /// Subclass display name (empty if none/unknown).
    pub char_subclass_name: String,
    /// Class features up to the character's current level.
    pub char_class_features: Vec<ClassFeature>,
    /// Subclass features up to the character's current level.
    pub char_subclass_features: Vec<SubclassFeature>,
    /// Per-class Features & Traits sections (primary class first).
    pub char_class_sections: Vec<ClassFeatureSection>,
    /// Race traits as `(name, description)` pairs.
    pub char_race_traits: Vec<(String, String)>,
    /// Active species lineage (e.g. "High Elf"), empty when none/unknown.
    pub char_subrace_name: String,
    /// Full active lineage record from `GET /characters/{id}/race-lineage`.
    pub char_race_lineage: Option<CharacterRaceLineageResponse>,
    /// Aggregated combat actions.
    /// Uses spent per counter, for limited uses the server does not track.
    pub spent_uses: HashMap<String, i32>,
    pub char_actions: Option<crate::models::actions::CharacterActionsResponse>,
    /// Class resources (LOH, Channel Divinity, …).
    pub char_resources: Option<crate::models::ClassResourceResponse>,

    // ── Combat state ──────────────────────────────────────────────────────────
    /// Active conditions (Poisoned, Blinded, …).
    pub conditions: Vec<String>,
    /// spell_id of active concentration spell, `None` if not concentrating.
    pub concentrating_on: Option<i32>,

    // ── Spell slots and hit dice ──────────────────────────────────────────────
    /// Max slots per level from the API, indexed [level-1][slot_idx].
    pub char_spell_slots: Vec<Vec<u8>>,
    /// Slots the backend computed for the whole character. `None` = unknown.
    pub char_spellcasting_slots: Option<crate::models::character::SpellcastingSlots>,
    pub spell_slots_used: [u8; 9],
    pub hit_dice_used: [u8; 4],
    /// Which entry of [`App::hit_dice`] the `h` key spends.
    pub hit_die_selected: usize,

    // ── Compendium data for pickers ───────────────────────────────────────────
    pub all_spells: Vec<Spell>,
    pub all_items: Vec<Item>,
    pub all_feats: Vec<Feat>,
    /// Invocations and metamagic. Empty with a backend that does not send
    /// their source.
    pub optional_features: Vec<crate::models::compendium::OptionalFeature>,

    // ── Derived / cached data ─────────────────────────────────────────────────
    pub spells_dirty: bool,

    // ── Death saves (synced with API) ─────────────────────────────────────────
    pub death_saves_success: u8,
    pub death_saves_fail: u8,
}

// ── Deref shims (Step 1 transition — remove when call-sites are updated) ─────

impl std::ops::Deref for App {
    type Target = UiState;
    #[inline]
    fn deref(&self) -> &UiState {
        &self.ui
    }
}

impl std::ops::DerefMut for App {
    #[inline]
    fn deref_mut(&mut self) -> &mut UiState {
        &mut self.ui
    }
}

/// Position of a die size in [`App::hit_dice_used`].
pub fn hit_die_index(die_size: i32) -> Option<usize> {
    [6, 8, 10, 12].iter().position(|&d| d == die_size)
}

impl App {
    pub fn new(client: ApiClient, rt: tokio::runtime::Handle) -> Self {
        let mut app = Self::without_session(client, rt);
        if !app.is_offline {
            app.check_saved_session();
        }
        app
    }

    /// The app on its login screen, even when a login is saved.
    fn without_session(client: ApiClient, rt: tokio::runtime::Handle) -> Self {
        // Keep the test binary hermetic: without this, building an `App` in
        // a unit test restores a saved session (`check_saved_session`),
        // which fetches and CACHES the compendium and the character list
        // into the developer's real ~/.cache.
        #[cfg(test)]
        crate::test_env::ensure();

        let storage_opt = StorageManager::for_server(client.base_url());
        let is_offline = storage_opt.is_none();
        let storage = storage_opt.expect("Failed to initialize storage");

        Self {
            client,
            rt,
            storage,
            is_offline,
            server_fixed: false,

            ui: UiState::default(),

            builder: BuilderState::default(),

            classes: Vec::new(),
            races: Vec::new(),
            backgrounds: Vec::new(),
            subraces: Vec::new(),

            characters: Vec::new(),
            character_levels: HashMap::new(),

            active_character: None,
            active_total_level: None,
            active_sheet_spellcasting: Vec::new(),
            active_proficiency_bonus: None,
            char_feats: Vec::new(),
            char_weapon_masteries: Vec::new(),
            char_spells: Vec::new(),
            spell_sources: HashMap::new(),
            char_inventory: Vec::new(),
            char_proficiencies: Vec::new(),
            char_classes: Vec::new(),
            char_race_name: String::new(),
            char_class_name: String::new(),
            char_caster_progression: String::new(),
            char_bg_name: String::new(),
            active_class_id: 0,
            char_chosen_skills: Vec::new(),
            char_expertise_skills: Vec::new(),
            char_subclass_name: String::new(),
            char_class_features: Vec::new(),
            char_subclass_features: Vec::new(),
            char_class_sections: Vec::new(),
            char_race_traits: Vec::new(),
            char_subrace_name: String::new(),
            char_race_lineage: None,
            spent_uses: HashMap::new(),
            char_actions: None,
            char_resources: None,
            conditions: Vec::new(),
            concentrating_on: None,
            char_spell_slots: Vec::new(),
            char_spellcasting_slots: None,
            spell_slots_used: [0u8; 9],
            hit_dice_used: [0u8; 4],
            hit_die_selected: 0,

            all_spells: Vec::new(),
            all_items: Vec::new(),
            all_feats: Vec::new(),
            optional_features: Vec::new(),

            spells_dirty: true,

            death_saves_success: 0,
            death_saves_fail: 0,
        }
    }

    pub fn check_saved_session(&mut self) {
        let session = self.storage.load_session();
        if let Some(token) = session.token {
            self.client.set_token(token);
            // Try to fetch initial data
            self.fetch_compendium_data();
            self.fetch_characters();
            if !self.characters.is_empty() || !self.classes.is_empty() {
                self.screen = Screen::CharacterList;
                self.status_msg = "Session restored.".into();
            }
        }
    }

    pub fn logout(&mut self) {
        self.storage.clear_session();
        self.client.clear_token();
        self.screen = Screen::Login;
        self.status_msg = "Logged out.".into();
    }

    pub fn fetch_compendium_data(&mut self) {
        let rt = self.rt.clone();
        let core = rt.block_on(async {
            tokio::join!(
                self.client.get_classes(None, None),
                self.client.get_races(None, None),
                self.client.get_backgrounds(None, None),
                self.client.get_spells(None, None),
                self.client.get_items(None, None),
                self.client.get_compendium_feats(None),
                self.client.get_subraces(),
            )
        });
        // Not part of the core set: without them the builder only loses the
        // invocation and metamagic slots.
        let (invocations, metamagic) = rt.block_on(async {
            tokio::join!(
                self.client.get_optional_features("EI"),
                self.client.get_optional_features("MM"),
            )
        });
        let optional_features: Vec<_> = invocations
            .into_iter()
            .chain(metamagic)
            .flatten()
            .filter(|f| !f.source_slug.is_empty())
            .collect();

        match core {
            (
                Ok(classes),
                Ok(races),
                Ok(backgrounds),
                Ok(spells),
                Ok(items),
                Ok(feats),
                Ok(subraces),
            ) => {
                self.classes = classes.clone();
                self.races = races.clone();
                self.backgrounds = backgrounds.clone();
                self.all_spells = spells.clone();
                self.all_items = items.clone();
                self.all_feats = feats.clone();
                self.optional_features = optional_features.clone();
                self.subraces = subraces.clone();

                // Save to cache
                let cache = crate::utils::storage::CompendiumCache {
                    version: crate::utils::storage::COMPENDIUM_CACHE_VERSION,
                    classes,
                    races,
                    backgrounds,
                    spells,
                    items,
                    feats,
                    subraces,
                    optional_features,
                };
                self.storage.save_cache("compendium.json", &cache);
                self.is_offline = false;
            }
            _ => {
                // Online load failed: name the failing endpoints, then fall
                // back to a VERSIONED cache (old/corrupt caches are ignored).
                let failed: Vec<&str> = [
                    ("classes", core.0.is_err()),
                    ("races", core.1.is_err()),
                    ("backgrounds", core.2.is_err()),
                    ("spells", core.3.is_err()),
                    ("items", core.4.is_err()),
                    ("feats", core.5.is_err()),
                    ("subraces", core.6.is_err()),
                ]
                .into_iter()
                .filter_map(|(name, bad)| if bad { Some(name) } else { None })
                .collect();
                self.status_msg = format!(
                    "Compendium load failed ({}). Check the server.",
                    failed.join(", ")
                );
                match self
                    .storage
                    .load_compendium_cache::<crate::utils::storage::CompendiumCache>(
                        "compendium.json",
                        crate::utils::storage::COMPENDIUM_CACHE_VERSION,
                    ) {
                    Some(cache) => {
                        self.classes = cache.classes;
                        self.races = cache.races;
                        self.backgrounds = cache.backgrounds;
                        self.all_spells = cache.spells;
                        self.all_items = cache.items;
                        self.all_feats = cache.feats;
                        self.optional_features = cache.optional_features;
                        self.subraces = cache.subraces;
                        // Persistent, visible indicator (not just status_msg).
                        self.cache_banner = Some(format!(
                            "Offline: data from cache (v{}) — {}",
                            cache.version,
                            failed.join(", ")
                        ));
                        self.is_offline = true;
                    }
                    None => {
                        self.cache_banner =
                            Some("Offline: no usable cache (missing or old version).".to_string());
                        self.is_offline = true;
                    }
                }
            }
        }
    }

    pub fn fetch_characters(&mut self) {
        let rt = self.rt.clone();
        match rt.block_on(self.client.get_characters()) {
            Ok(chars) => {
                self.characters = chars.clone();
                // The character list carries no level, so read it from the
                // class levels of each character (concurrently, bounded).
                self.character_levels = self.fetch_character_levels(&chars);
                self.storage.save_cache(
                    "characters.json",
                    &CharacterListCache {
                        characters: chars,
                        levels: self.character_levels.clone(),
                    },
                );
                self.is_offline = false;
                if self.selected_char >= self.characters.len() {
                    self.selected_char = self.characters.len().saturating_sub(1);
                }
                let idx = self.selected_char;
                self.char_list_state.select(Some(idx));
            }
            Err(_) => {
                // Fallback to cache. The cache file used to be a bare list of
                // characters; that shape still loads, but without levels.
                if let Some(cache) = self
                    .storage
                    .load_cache::<CharacterListCache>("characters.json")
                {
                    self.characters = cache.characters;
                    self.character_levels = cache.levels;
                    self.is_offline = true;
                    self.status_msg = "Loaded characters from cache (Offline).".into();
                } else if let Some(chars) =
                    self.storage.load_cache::<Vec<Character>>("characters.json")
                {
                    self.characters = chars;
                    self.character_levels = HashMap::new();
                    self.is_offline = true;
                    self.status_msg = "Loaded characters from cache (Offline).".into();
                }
                if self.selected_char >= self.characters.len() {
                    self.selected_char = self.characters.len().saturating_sub(1);
                }
                let idx = self.selected_char;
                self.char_list_state.select(Some(idx));
            }
        }
    }

    /// How many class-level requests may run at once while filling the list.
    const CHARACTER_LEVEL_CONCURRENCY: usize = 4;

    /// Total level of each character, from `GET /characters/{id}/classes`.
    ///
    /// The requests run concurrently but bounded, so a long character list does
    /// not open one connection per character. A character whose classes cannot
    /// be read stays out of the map: its level is unknown, and the list says
    /// "Lvl ?" instead of showing a wrong level.
    fn fetch_character_levels(&self, characters: &[Character]) -> HashMap<Uuid, i32> {
        let rt = self.rt.clone();
        let client = self.client.clone();
        let permits = std::sync::Arc::new(tokio::sync::Semaphore::new(
            Self::CHARACTER_LEVEL_CONCURRENCY,
        ));

        rt.block_on(async {
            let mut set = tokio::task::JoinSet::new();
            for ch in characters {
                let client = client.clone();
                let permits = permits.clone();
                let id = ch.id;
                set.spawn(async move {
                    let _permit = permits.acquire_owned().await;
                    let levels = client
                        .get_character_classes(id)
                        .await
                        .ok()
                        .map(|classes| classes.iter().map(|cc| cc.level).collect::<Vec<i32>>());
                    (id, levels)
                });
            }

            let mut levels: HashMap<Uuid, i32> = HashMap::new();
            while let Some(joined) = set.join_next().await {
                let Ok((id, class_levels)) = joined else {
                    continue;
                };
                let Some(class_levels) = class_levels else {
                    continue;
                };
                if let Some(total) = crate::models::total_level_from_class_responses(&class_levels)
                {
                    levels.insert(id, total);
                }
            }
            levels
        })
    }

    // ── Render dispatch ──

    pub fn render(&mut self, frame: &mut Frame) {
        match self.screen {
            Screen::Server => ui::server::render(self, frame),
            Screen::Login => ui::login::render(self, frame),
            Screen::CharacterList => ui::char_list::render(self, frame),
            Screen::CharacterBuilder => ui::builder::render(self, frame),
            Screen::CharacterSheet => ui::sheet::render(self, frame),
            Screen::EditCharacter => ui::edit_character::render(self, frame),
        }
    }

    // ── Event dispatch ──

    pub fn handle_event(&mut self, event: Event) {
        if let Event::Key(key) = event {
            // Keys typed on the login screen spell out the password.
            if self.screen != Screen::Login {
                tracing::debug!("Input event: {key:?}");
            }
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                self.should_quit = true;
                return;
            }

            match self.screen {
                Screen::Server => crate::app::events::server::handle_server_key(self, key),
                Screen::Login => crate::app::events::auth::handle_login_key(self, key),
                Screen::CharacterList => {
                    crate::app::events::character_list::handle_char_list_key(self, key)
                }
                Screen::CharacterBuilder => crate::ui::builder::handle_key(self, key),
                Screen::CharacterSheet => crate::app::events::sheet::handle_sheet_key(self, key),
                Screen::EditCharacter => {
                    crate::app::events::edit::handle_edit_character_key(self, key)
                }
            }
        }
    }

    /// Calculate AC from equipped armor + shield in inventory.
    /// Without armor the best unarmored formula applies (see `class_passives`).
    pub fn calc_ac(&self, dex_mod: i32) -> i32 {
        let ability_mod = self.ac_ability_modifier(dex_mod);
        let worn = self.worn();
        let mut base = self.unarmored_ac(ability_mod, worn.shield);
        let mut shield_bonus = 0i32;

        for inv in self.char_inventory.iter().filter(|i| i.is_equipped) {
            if let Some(item) = self.all_items.iter().find(|i| i.id == inv.item_id) {
                let itype = item
                    .item_type
                    .as_deref()
                    .unwrap_or("")
                    .split('|')
                    .next()
                    .unwrap_or("");

                // Helper to extract AC value from JSON
                let extract_ac = |val: &serde_json::Value| -> i32 {
                    if let Some(n) = val.as_i64() {
                        return n as i32;
                    }
                    if let Some(obj) = val.as_object()
                        && let Some(ac) = obj.get("ac").and_then(|v| v.as_i64())
                    {
                        return ac as i32;
                    }
                    0
                };

                match itype {
                    "LA" => {
                        let ac = item.armor_class.as_ref().map(extract_ac).unwrap_or(11);
                        base = ac + ability_mod;
                    }
                    "MA" => {
                        let ac = item.armor_class.as_ref().map(extract_ac).unwrap_or(13);
                        base = ac + ability_mod.min(2);
                    }
                    "HA" => {
                        let ac = item.armor_class.as_ref().map(extract_ac).unwrap_or(16);
                        base = ac;
                    }
                    "S" => {
                        shield_bonus = 2;
                    }
                    _ => {}
                }
            }
        }
        if worn.armor {
            base += self.armored_ac_bonus();
        }
        base + shield_bonus
    }

    /// The modifier that goes into AC: Dexterity, or Intelligence when it is
    /// higher and a class grants Intelligent Defense. It only replaces the
    /// modifier, so medium armor still caps it at +2 and heavy armor ignores it.
    fn ac_ability_modifier(&self, dex_mod: i32) -> i32 {
        let int_mod = self.active_character.as_ref().map_or(dex_mod, |c| {
            crate::models::rules::ability_modifier(c.intelligence)
        });
        if int_mod > dex_mod && self.has_class_feature("Intelligent Defense") {
            int_mod
        } else {
            dex_mod
        }
    }

    /// Derives combat actions from inventory (weapons) and class features.
    /// This ensures weapon attacks are visible even if the API fails or is offline.
    pub fn derive_actions(&self) -> Vec<crate::models::actions::ActionEntry> {
        let mut derived = Vec::new();
        let character = match &self.active_character {
            Some(c) => c,
            None => return derived,
        };

        let str_mod = crate::models::rules::ability_modifier(character.strength);
        let dex_mod = crate::models::rules::ability_modifier(character.dexterity);
        let level = self
            .active_total_level
            .unwrap_or_else(|| crate::models::rules::level_from_xp(character.experience_pts));
        let prof = crate::models::rules::proficiency_bonus(level);

        // Scan inventory for weapons
        for inv in self.char_inventory.iter().filter(|i| i.is_equipped) {
            if let Some(item) = self.all_items.iter().find(|i| i.id == inv.item_id) {
                let itype_full = item.item_type.as_deref().unwrap_or("");
                let itype = itype_full.split('|').next().unwrap_or("");
                if itype == "M" || itype == "R" {
                    // 'M'elee Weapon, 'R'anged Weapon
                    let is_finesse = item
                        .properties
                        .as_ref()
                        .map(|p| {
                            p.iter().any(|s| {
                                let code = crate::utils::weapon_properties::parse_property_code(s);
                                matches!(code.to_lowercase().as_str(), "f" | "finesse")
                            })
                        })
                        .unwrap_or(false);
                    let is_ranged = itype == "R";

                    let monk_die = self.monk_weapon_die(item);
                    let can_use_dex = is_finesse || monk_die.is_some();
                    let ability_mod = if is_ranged || (can_use_dex && dex_mod > str_mod) {
                        dex_mod
                    } else {
                        str_mod
                    };

                    let proficient = self.is_weapon_proficient(item);
                    let mut hit_bonus = ability_mod + if proficient { prof } else { 0 };
                    if is_ranged {
                        hit_bonus += self.ranged_attack_bonus();
                    }
                    let mut damage =
                        crate::utils::weapon_properties::weapon_damage(item, ability_mod);
                    if let Some(die) = monk_die {
                        damage = class_passives::with_martial_die(damage, die);
                    }

                    let mut desc = format!(
                        "Proficiency with a {} allows you to add your proficiency bonus to the attack roll for any attack you make with it.",
                        item.name
                    );
                    if !proficient {
                        desc.push_str(" You do not have that proficiency.");
                    }

                    if let Some(props) = &item.properties
                        && !props.is_empty()
                    {
                        desc.push_str("\n\nProperties:\n");
                        for prop in props {
                            let code = crate::utils::weapon_properties::parse_property_code(prop);
                            let prop_name = crate::utils::weapon_properties::property_name(code);
                            let prop_desc =
                                crate::utils::weapon_properties::property_description(code);
                            desc.push_str(&format!("{}. {}\n", prop_name, prop_desc));
                        }
                    }

                    // Always check for mastery info from backend
                    let mut mastery_details = Vec::new();
                    if let Some(masteries) = &item.mastery {
                        for mastery in masteries {
                            let code =
                                crate::utils::weapon_properties::parse_property_code(mastery);
                            let mut name = crate::utils::weapon_mastery::get_mastery_property(code);
                            let mut desc_text =
                                crate::utils::weapon_mastery::get_mastery_description(name);
                            if name == "—" {
                                let desc_direct =
                                    crate::utils::weapon_mastery::get_mastery_description(code);
                                if desc_direct != "No description available." {
                                    name = code;
                                    desc_text = desc_direct;
                                }
                            }
                            if name != "—" {
                                mastery_details.push((name, desc_text));
                            }
                        }
                    }
                    if mastery_details.is_empty() {
                        let name = crate::utils::weapon_mastery::get_mastery_property(&item.name);
                        let desc_text = crate::utils::weapon_mastery::get_mastery_description(name);
                        if name != "—" {
                            mastery_details.push((name, desc_text));
                        }
                    }
                    if !mastery_details.is_empty() {
                        desc.push_str("\nMastery:\n");
                        for (name, d) in mastery_details {
                            desc.push_str(&format!("{}: {}\n", name, d));
                        }
                    }

                    derived.push(crate::models::actions::ActionEntry {
                        name: item.name.clone(),
                        source: Some("Inventory".into()),
                        description: Some(desc),
                        range: Some(crate::utils::weapon_properties::weapon_range(item)),
                        hit_bonus: Some(format!("{:+}", hit_bonus)),
                        damage: Some(damage),
                        max_uses: None,
                        current_uses: None,
                        reset_type: None,
                        time: None,
                    });
                }
            }
        }

        // Add default Unarmed Strike
        let unarmed_desc = "Instead of using a weapon to make a melee attack, you can use a punch, kick, head-butt, or similar forceful blow.\n\n\
            Damage. You make an attack roll against the target. On a hit, the target takes Bludgeoning damage equal to 1 plus your Strength modifier.\n\n\
            Grapple. The target must succeed on a Strength or Dexterity saving throw (it chooses which), or it has the Grappled condition. The DC equals 8 + your Strength modifier and Proficiency Bonus.\n\n\
            Shove. The target must succeed on a Strength or Dexterity saving throw (it chooses which), or you either push it 5 feet away or cause it to have the Prone condition. The DC equals 8 + your Strength modifier and Proficiency Bonus.";

        let (unarmed_mod, unarmed_damage) = self.unarmed_strike(str_mod, dex_mod);
        derived.push(crate::models::actions::ActionEntry {
            name: "Unarmed Strike".into(),
            source: Some("Rules".into()),
            description: Some(unarmed_desc.into()),
            range: Some("5 ft.".into()),
            hit_bonus: Some(format!("{:+}", prof + unarmed_mod)),
            damage: Some(unarmed_damage),
            max_uses: None,
            current_uses: None,
            reset_type: None,
            time: None,
        });

        // Add Paladin resources (Lay on Hands, Channel Divinity)
        if self.char_class_name.eq_ignore_ascii_case("paladin") {
            // Lay on Hands
            let loh_max = self
                .char_resources
                .as_ref()
                .and_then(|r| r.lay_on_hands_pool)
                .unwrap_or_else(|| level * 5);

            let loh_desc = self
                .char_class_features
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case("lay on hands"))
                .and_then(|f| f.entries.as_ref())
                .map(|e| crate::models::compendium::json_array_to_text(e))
                .unwrap_or_else(|| "As an action, you can touch a creature and draw power from the pool to restore a number of hit points to that creature, up to the maximum amount remaining in your pool.".into());

            derived.push(crate::models::actions::ActionEntry {
                name: "Lay on Hands".into(),
                source: Some("Paladin".into()),
                description: Some(loh_desc),
                range: Some("Touch".into()),
                hit_bonus: None,
                damage: None,
                max_uses: Some(loh_max),
                current_uses: None,
                reset_type: Some("Long Rest".into()),
                time: Some(serde_json::json!([{"number": 1, "unit": "action"}])),
            });

            // Channel Divinity
            let cd_max = if let Some(r) = &self.char_resources {
                r.channel_divinity_uses
            } else {
                // Fallback: level-based logic (class_table extraction is unreliable with 5etools format)
                Some(if level >= 18 {
                    3
                } else if level >= 7 {
                    2
                } else {
                    1
                })
            };

            if let Some(max) = cd_max {
                let cd_desc = self
                    .char_class_features
                    .iter()
                    .find(|f| f.name.eq_ignore_ascii_case("channel divinity"))
                    .and_then(|f| f.entries.as_ref())
                    .map(|e| crate::models::compendium::json_array_to_text(e))
                    .unwrap_or_else(|| {
                        "You can use your Channel Divinity to create various effects.".into()
                    });

                derived.push(crate::models::actions::ActionEntry {
                    name: "Channel Divinity".into(),
                    source: Some("Paladin".into()),
                    description: Some(cd_desc),
                    range: None,
                    hit_bonus: None,
                    damage: None,
                    max_uses: Some(max),
                    current_uses: None,
                    reset_type: Some("Short or Long Rest".into()),
                    time: None,
                });
            }
        }

        derived
    }

    /// Returns the max spell slots for a given slot index (0=1st level).
    ///
    /// The backend's count for the whole character wins. Without it (older
    /// cache) the slots are derived from the class levels, never from the
    /// total level: a Wizard 5 / Fighter 3 casts as a level 5 wizard.
    pub fn spell_slots_max_for_slot(&self, slot_idx: usize) -> u8 {
        use crate::models::rules::{multiclass_caster_level, spell_slots_max};

        if let Some(info) = &self.char_spellcasting_slots {
            return info
                .slots
                .iter()
                .find(|s| s.level == slot_idx as i32 + 1)
                .map_or(0, |s| s.max as u8);
        }

        let total_level = self.active_total_level.unwrap_or(1);
        let casters: Vec<_> = self
            .char_classes
            .iter()
            .filter_map(|cc| {
                let class = self.classes.iter().find(|c| c.id == cc.class_id)?;
                // The compendium does not say which subclasses cast spells.
                // All of them (Eldritch Knight, Scholar) are third casters.
                let subclass_casts = || {
                    self.char_class_sections
                        .iter()
                        .filter(|s| s.class_name == class.name)
                        .flat_map(|s| &s.subclass_features)
                        .any(|f| f.name == "Spellcasting" && f.level <= cc.level)
                };
                let progression = match class.caster_progression.as_deref() {
                    Some(progression) => progression,
                    None if subclass_casts() => "1/3",
                    None => return None,
                };
                Some((cc, class, progression))
            })
            .collect();
        if casters.len() > 1 {
            let caster_level = casters
                .iter()
                .map(|(cc, class, progression)| {
                    let round_up = class.source_slug.eq_ignore_ascii_case("XPHB");
                    multiclass_caster_level(progression, cc.level, round_up)
                })
                .sum();
            return spell_slots_max("full", caster_level, slot_idx);
        }
        // Slots per class level: the class's own table when it is loaded.
        let from_table = |table: &[Vec<u8>], level: i32| {
            table
                .get((level as usize).saturating_sub(1))
                .and_then(|row| row.get(slot_idx))
                .copied()
                .unwrap_or(0)
        };
        match casters.first() {
            // One caster among several classes: only its own level counts.
            Some((cc, _, _))
                if cc.class_id == self.active_class_id && !self.char_spell_slots.is_empty() =>
            {
                from_table(&self.char_spell_slots, cc.level)
            }
            Some((cc, _, progression)) => spell_slots_max(progression, cc.level, slot_idx),
            None if !self.char_spell_slots.is_empty() => {
                from_table(&self.char_spell_slots, total_level)
            }
            None => spell_slots_max(&self.char_caster_progression, total_level, slot_idx),
        }
    }

    /// Warlock slots, when the character has any.
    pub fn pact_magic(&self) -> Option<&crate::models::character::PactMagicSlots> {
        self.char_spellcasting_slots.as_ref()?.pact_magic.as_ref()
    }

    /// The ability that governs spellcasting for the character's class.
    pub fn spellcasting_ability(&self) -> Option<&'static str> {
        // First try to look up from the actual class data
        if let Some(class) = self.classes.iter().find(|cl| cl.id == self.active_class_id)
            && let Some(ability) = &class.spellcasting_ability
        {
            return crate::models::rules::ability_key(ability);
        }
        // Fallback based on class name
        match self.char_class_name.to_lowercase().as_str() {
            "wizard" => Some("int"),
            "sorcerer" | "bard" | "warlock" | "paladin" => Some("cha"),
            "cleric" | "druid" | "ranger" => Some("wis"),
            _ => None,
        }
    }

    pub fn spell_save_dc(&self) -> Option<i32> {
        if let Some(first) = self.active_sheet_spellcasting.first() {
            return Some(first.save_dc);
        }
        let ability = self.spellcasting_ability()?;
        let character = self.active_character.as_ref()?;
        let score = crate::models::rules::ch_ability_score(character, ability);
        let modifier = crate::models::rules::ability_modifier(score);
        let level = self
            .active_total_level
            .unwrap_or_else(|| crate::models::rules::level_from_xp(character.experience_pts));
        let prof = crate::models::rules::proficiency_bonus(level);
        Some(8 + prof + modifier)
    }

    pub fn spell_attack_bonus(&self) -> Option<i32> {
        if let Some(first) = self.active_sheet_spellcasting.first() {
            return Some(first.attack_bonus);
        }
        let ability = self.spellcasting_ability()?;
        let character = self.active_character.as_ref()?;
        let score = crate::models::rules::ch_ability_score(character, ability);
        let modifier = crate::models::rules::ability_modifier(score);
        let level = self
            .active_total_level
            .unwrap_or_else(|| crate::models::rules::level_from_xp(character.experience_pts));
        let prof = crate::models::rules::proficiency_bonus(level);
        Some(prof + modifier)
    }

    /// Returns a list of (Class Name, Ability Mod, Attack Bonus, Save DC) for all classes.
    pub fn multiclass_spell_stats(&self) -> Vec<(String, i32, i32, i32)> {
        let character = match &self.active_character {
            Some(c) => c,
            None => return Vec::new(),
        };

        // The backend's own numbers also cover casting subclasses.
        if !self.active_sheet_spellcasting.is_empty() {
            return self
                .active_sheet_spellcasting
                .iter()
                .map(|s| {
                    let score = crate::models::rules::ch_ability_score(character, &s.ability);
                    (
                        s.class_name.clone(),
                        crate::models::rules::ability_modifier(score),
                        s.attack_bonus,
                        s.save_dc,
                    )
                })
                .collect();
        }

        let mut results = Vec::new();
        // For each class entry in char_classes
        for cc in &self.char_classes {
            // Find class name and spellcasting ability from compendium
            if let Some(class_data) = self.classes.iter().find(|c| c.id == cc.class_id)
                && let Some(ability_key) = class_data
                    .spellcasting_ability
                    .as_deref()
                    .and_then(crate::models::rules::ability_key)
            {
                let score = crate::models::rules::ch_ability_score(character, ability_key);
                let modifier = crate::models::rules::ability_modifier(score);
                // The character's real level (sum of the class levels).
                let char_level = self.active_total_level.unwrap_or_else(|| {
                    crate::models::rules::level_from_xp(character.experience_pts)
                });
                let prof = crate::models::rules::proficiency_bonus(char_level);

                results.push((
                    class_data.name.clone(),
                    modifier,
                    prof + modifier,
                    8 + prof + modifier,
                ));
            }
        }

        // If empty, fall back to single-class method
        if results.is_empty()
            && let (Some(atk), Some(dc)) = (self.spell_attack_bonus(), self.spell_save_dc())
        {
            let ability = self.spellcasting_ability().unwrap_or("");
            let score = crate::models::rules::ch_ability_score(character, ability);
            let modifier = crate::models::rules::ability_modifier(score);
            results.push((self.char_class_name.clone(), modifier, atk, dc));
        }

        results
    }

    /// Extract walk speed from race's `speed` JsonValue.
    pub fn race_speed(&self) -> i32 {
        let race = self
            .active_character
            .as_ref()
            .and_then(|c| c.race_id)
            .and_then(|rid| self.races.iter().find(|r| r.id == rid));

        if let Some(r) = race {
            // Speed can be a plain number or {"walk": 30, "fly": 50, ...}
            if let Some(n) = r.speed.as_i64() {
                return n as i32;
            }
            if let Some(obj) = r.speed.as_object()
                && let Some(walk) = obj.get("walk").and_then(|v| v.as_i64())
            {
                return walk as i32;
            }
        }
        30 // fallback
    }

    /// Helper to resolve feat / item / spell name
    /// The character's background. Looked up by id, because two editions of
    /// a background share one name.
    pub fn background(&self) -> Option<&Background> {
        let id = self.active_character.as_ref()?.background_id?;
        self.backgrounds.iter().find(|b| b.id == id)
    }

    /// Classes the character has, each with whether it is the primary one.
    pub fn classes_taken(&self) -> Vec<(&Class, bool)> {
        let by_id = |id: i32| self.classes.iter().find(|c| c.id == id);
        if self.char_classes.is_empty() {
            return by_id(self.active_class_id)
                .map(|class| (class, true))
                .into_iter()
                .collect();
        }
        let primary = self
            .char_classes
            .iter()
            .position(|cc| cc.is_primary)
            .unwrap_or(0);
        let mut taken: Vec<_> = self
            .char_classes
            .iter()
            .enumerate()
            .filter_map(|(i, cc)| Some((by_id(cc.class_id)?, i == primary)))
            .collect();
        taken.sort_by_key(|(_, is_primary)| !is_primary);
        taken
    }

    /// Hit dice of every class as `(die size, total, used)`, smallest die
    /// first. Classes with the same die share one pool.
    pub fn hit_dice(&self) -> Vec<(i32, i32, i32)> {
        let class = |id: i32| self.classes.iter().find(|c| c.id == id);
        let mut totals = std::collections::BTreeMap::new();
        for cc in &self.char_classes {
            if let Some(c) = class(cc.class_id) {
                *totals.entry(c.hit_die).or_insert(0) += cc.level;
            }
        }
        if totals.is_empty() {
            let die = class(self.active_class_id).map_or(8, |c| c.hit_die);
            totals.insert(die, self.active_total_level.unwrap_or(1));
        }
        totals
            .into_iter()
            .map(|(die, total)| {
                let used = hit_die_index(die).map_or(0, |i| self.hit_dice_used[i] as i32);
                (die, total, used.min(total))
            })
            .collect()
    }

    /// The primary entry of `char_classes`; its position says nothing.
    pub fn primary_char_class(&self) -> Option<&crate::models::character::CharacterClass> {
        self.char_classes
            .iter()
            .find(|cc| cc.is_primary)
            .or(self.char_classes.first())
    }

    pub fn primary_class(&self) -> Option<&Class> {
        self.classes_taken()
            .into_iter()
            .find_map(|(class, is_primary)| is_primary.then_some(class))
    }

    pub fn feat_name(&self, feat_id: i32) -> String {
        self.all_feats
            .iter()
            .find(|f| f.id == feat_id)
            .map(|f| f.name.clone())
            .unwrap_or_else(|| format!("Feat #{feat_id}"))
    }

    pub fn item_name(&self, item_id: i32) -> String {
        self.all_items
            .iter()
            .find(|i| i.id == item_id)
            .map(|i| i.name.clone())
            .unwrap_or_else(|| format!("Item #{item_id}"))
    }

    pub fn spell_name(&self, spell_id: i32) -> String {
        self.all_spells
            .iter()
            .find(|s| s.id == spell_id)
            .map(|s| {
                let source = s.source_slug.as_str();
                if source.is_empty() {
                    s.name.clone()
                } else {
                    format!("{} {}", s.name, source)
                }
            })
            .unwrap_or_else(|| format!("Spell #{spell_id}"))
    }

    /// Ensures any "always prepared" spells from class/subclass additional_spells (API data)
    /// are present in the character's spell list and marked as prepared.
    /// Falls back to interpreting class features text for older editions.
    pub fn sync_always_prepared_spells(&mut self) {
        let char_level = self.active_total_level.unwrap_or(1);

        // Collect (spell_id, source_name) pairs
        let mut to_add: Vec<(i32, String)> = Vec::new();

        // Parse class and subclass additional_spells from the API response
        if let Some(detail) = &self.class_detail.clone() {
            // Class-level additional_spells (e.g. XPHB Paladin: Divine Smite at 2, Find Steed at 5)
            if let Some(additional) = &detail.class.additional_spells {
                Self::collect_additional_spells(
                    additional,
                    char_level,
                    &self.all_spells,
                    &detail.class.name,
                    &mut to_add,
                );
            }

            // Subclass-level additional_spells (oath/domain/circle spells)
            // Only include spells from the character's chosen subclass
            let subclass_name_lower = self.char_subclass_name.to_lowercase();
            for swf in &detail.subclasses {
                let matches = !subclass_name_lower.is_empty()
                    && (swf.subclass.name.to_lowercase() == subclass_name_lower
                        || swf.subclass.short_name.to_lowercase() == subclass_name_lower);
                if matches {
                    // PHB format: subclass.additional_spells JSON
                    if let Some(additional) = &swf.subclass.additional_spells {
                        Self::collect_additional_spells(
                            additional,
                            char_level,
                            &self.all_spells,
                            &swf.subclass.name,
                            &mut to_add,
                        );
                    }
                    // XPHB format: subclass features with spell tables (e.g. "Oath of Glory Spells")
                    Self::collect_spells_from_subclass_features(
                        &swf.features,
                        char_level,
                        &self.all_spells,
                        &swf.subclass.name,
                        &mut to_add,
                    );
                }
            }
        }

        // Also check class features text for "always have the X spell prepared" (legacy fallback)
        for feature in &self.char_class_features {
            if let crate::models::features::Feature::GrantsSpell { spell_name } =
                feature.interpret()
            {
                let target_name = spell_name.to_lowercase();
                if let Some(spell) = self.all_spells.iter().find(|s| {
                    let s_name = s.name.to_lowercase();
                    s_name == target_name || s_name.starts_with(&format!("{} ", target_name))
                }) && !to_add.iter().any(|(id, _)| *id == spell.id)
                {
                    to_add.push((spell.id, self.char_class_name.clone()));
                }
            }
        }

        // Apply: add missing spells and mark existing as prepared
        for (spell_id, source_name) in &to_add {
            // Another printing of the same spell counts as already known.
            let name_of = |id: i32| self.all_spells.iter().find(|s| s.id == id).map(|s| &s.name);
            let name = name_of(*spell_id);
            let known = self
                .char_spells
                .iter()
                .map(|cs| cs.spell_id)
                .find(|id| id == spell_id || (name.is_some() && name_of(*id) == name));
            let spell_id = &known.unwrap_or(*spell_id);
            if !self.char_spells.iter().any(|cs| cs.spell_id == *spell_id) {
                let character_id = self.active_character.as_ref().map(|c| c.id);
                if let Some(cid) = character_id {
                    let rt = self.rt.clone();
                    let req = crate::models::character::AddSpellRequest {
                        spell_id: *spell_id,
                        is_prepared: Some(true),
                    };
                    match rt.block_on(self.client.add_spell(cid, &req)) {
                        Ok(cs) => self.char_spells.push(cs),
                        Err(_) => {
                            self.char_spells
                                .push(crate::models::character::CharacterSpell {
                                    character_id: cid,
                                    spell_id: *spell_id,
                                    is_prepared: true,
                                    ..Default::default()
                                });
                        }
                    }
                }
                self.spell_sources.insert(*spell_id, source_name.clone());
            } else if let Some(cs) = self
                .char_spells
                .iter_mut()
                .find(|cs| cs.spell_id == *spell_id)
            {
                cs.is_prepared = true;
                self.spell_sources.insert(*spell_id, source_name.clone());
            }
        }

        // Persist subclass name to cache if we have one
        if !self.char_subclass_name.is_empty() {
            self.persist_subclass_to_cache();
        }
    }

    /// Parse additional_spells JSON (from class or subclass) and collect (spell_id, source_name)
    /// pairs of spells that should be always prepared/known at the given character level.
    ///
    /// additional_spells format:
    /// ```json
    /// [{"prepared": {"2": ["divine smite|xphb"], "5": ["find steed|xphb"]}}]
    /// ```
    pub(crate) fn collect_additional_spells(
        additional: &serde_json::Value,
        char_level: i32,
        all_spells: &[crate::models::compendium::Spell],
        source_name: &str,
        out: &mut Vec<(i32, String)>,
    ) {
        let arr = match additional.as_array() {
            Some(a) => a,
            None => return,
        };
        for entry in arr {
            let obj = match entry.as_object() {
                Some(o) => o,
                None => continue,
            };
            for (_key, level_map) in obj {
                let level_map_obj = match level_map.as_object() {
                    Some(o) => o,
                    None => continue,
                };
                for (level_str, spell_names) in level_map_obj {
                    let required_level: i32 = match level_str.parse::<i32>() {
                        Ok(l) => l,
                        Err(_) => continue,
                    };
                    if required_level > char_level {
                        continue;
                    }
                    let names_arr = match spell_names.as_array() {
                        Some(a) => a,
                        None => continue,
                    };
                    for name_val in names_arr {
                        let raw_name = match name_val.as_str() {
                            Some(s) => s,
                            None => continue,
                        };
                        // "fireball|xphb": the same name exists in several books.
                        let mut parts = raw_name.split('|').map(str::trim);
                        let spell_name = parts.next().unwrap_or(raw_name);
                        let book = parts.next().unwrap_or("");
                        let named = |s: &&crate::models::compendium::Spell| {
                            s.name.eq_ignore_ascii_case(spell_name)
                        };
                        if let Some(spell) = all_spells
                            .iter()
                            .filter(named)
                            .find(|s| s.source_slug.eq_ignore_ascii_case(book))
                            .or_else(|| all_spells.iter().find(named))
                            && !out.iter().any(|(id, _)| *id == spell.id)
                        {
                            out.push((spell.id, source_name.to_string()));
                        }
                    }
                }
            }
        }
    }

    /// Parse subclass features for spell-granting entries (XPHB 2024 format).
    /// Looks for features named like "{Subclass} Spells" that contain a table of spells.
    /// Handles nested entry structures and both `,` and `•` (U+2022) as spell separators.
    fn collect_spells_from_subclass_features(
        features: &[crate::models::compendium::SubclassFeature],
        char_level: i32,
        all_spells: &[crate::models::compendium::Spell],
        source_name: &str,
        out: &mut Vec<(i32, String)>,
    ) {
        for feature in features {
            let name_lower = feature.name.to_lowercase();

            // Skip features that don't grant spells (e.g. flavor text, abilities)
            if !name_lower.contains("spells")
                && !name_lower.contains("domain")
                && !name_lower.contains("circle")
            {
                continue;
            }

            let entries = match &feature.entries {
                Some(e) => e,
                None => continue,
            };

            // Flatten all nested entries to find tables at any depth
            let mut tables: Vec<Vec<(String, String)>> = Vec::new();
            Self::collect_tables_from_entries(entries, &mut tables);

            for rows in &tables {
                for (level_str, spells_str) in rows {
                    let level_num = level_str
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .parse::<i32>()
                        .unwrap_or(0);
                    if level_num == 0 || level_num > char_level {
                        continue;
                    }
                    Self::add_spell_names(spells_str, all_spells, source_name, out);
                }
            }
        }
    }

    /// Recursively walk JSON entries and collect all (level, spells) pairs from tables.
    fn collect_tables_from_entries(
        entries: &[serde_json::Value],
        out: &mut Vec<Vec<(String, String)>>,
    ) {
        for entry in entries {
            if let serde_json::Value::Object(obj) = entry {
                if obj.get("type").and_then(|t| t.as_str()) == Some("table")
                    && let Some(rows) = obj.get("rows").and_then(|r| r.as_array())
                {
                    let mut pairs = Vec::new();
                    for row in rows {
                        if let Some(arr) = row.as_array()
                            && arr.len() >= 2
                        {
                            let level_s = arr[0].as_str().unwrap_or("");
                            let spells_val = &arr[1];
                            let spells_s = match spells_val {
                                serde_json::Value::String(s) => s.clone(),
                                serde_json::Value::Array(a) => a
                                    .iter()
                                    .filter_map(|v| v.as_str())
                                    .collect::<Vec<_>>()
                                    .join("•"),
                                _ => String::new(),
                            };
                            if !level_s.is_empty() && !spells_s.is_empty() {
                                pairs.push((level_s.to_string(), spells_s));
                            }
                        }
                    }
                    if !pairs.is_empty() {
                        out.push(pairs);
                    }
                }
                // Recurse into sub-entries (5etools often nests: entries → entries → table)
                if let Some(sub) = obj.get("entries")
                    && let Some(arr) = sub.as_array()
                {
                    Self::collect_tables_from_entries(arr, out);
                }
                // Also check for items (type: "list" often has refs to spells)
                if let Some(items) = obj.get("items")
                    && let Some(arr) = items.as_array()
                {
                    Self::collect_tables_from_entries(arr, out);
                }
            }
        }
    }

    /// Split a spell-name string by `,` or `•` (U+2022) and add matching spells.
    fn add_spell_names(
        raw: &str,
        all_spells: &[crate::models::compendium::Spell],
        source_name: &str,
        out: &mut Vec<(i32, String)>,
    ) {
        for part in raw.split([',', '•']) {
            let spell_name = part.trim().split('|').next().unwrap_or(part.trim()).trim();
            if spell_name.is_empty() {
                continue;
            }
            if let Some(spell) = all_spells
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(spell_name))
                && !out.iter().any(|(id, _)| *id == spell.id)
            {
                out.push((spell.id, source_name.to_string()));
            }
        }
    }

    pub fn always_prepared_spell_ids(&self) -> Vec<i32> {
        self.spell_sources
            .iter()
            .filter(|(_, src)| src.as_str() != "Spellbook")
            .map(|(id, _)| *id)
            .chain(
                self.char_spells
                    .iter()
                    .filter(|cs| cs.always_prepared)
                    .map(|cs| cs.spell_id),
            )
            .collect()
    }

    pub fn spellcasting_classes(&self) -> Vec<(String, i32, i32, i32)> {
        self.multiclass_spell_stats()
    }

    pub fn filtered_mastery_weapons(&self) -> Vec<&Item> {
        let search = if self.screen == Screen::CharacterBuilder {
            self.builder.feat_picker_search.value().to_lowercase()
        } else {
            self.picker_search.to_lowercase()
        };

        self.all_items
            .iter()
            .filter(|i| {
                // Check if weapon is in hardcoded mastery list
                if !crate::utils::weapon_mastery::has_mastery(&i.name) {
                    return false;
                }

                // Apply search filter if any
                if !search.is_empty() {
                    return i.name.to_lowercase().contains(&search);
                }
                true
            })
            .collect()
    }

    pub fn toggle_proficiency(&mut self, category: &str, name: &str) {
        let char_id = match self.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };

        // Find existing
        let existing = self
            .char_proficiencies
            .iter()
            .find(|p| p.category == category && p.name == name)
            .cloned();

        let rt = self.rt.clone();
        match existing {
            None => {
                // Add "proficiency"
                let req = crate::models::AddProficiencyRequest {
                    category: category.to_string(),
                    name: name.to_string(),
                    proficiency_type: "proficiency".to_string(),
                };
                if let Ok(new_prof) = rt.block_on(self.client.add_proficiency(char_id, &req)) {
                    self.char_proficiencies.push(new_prof);
                }
            }
            Some(prof) if prof.proficiency_type == "proficiency" => {
                // Patch to "expertise"
                let req = crate::models::PatchProficiencyRequest {
                    proficiency_type: "expertise".to_string(),
                };
                if let Ok(updated) =
                    rt.block_on(self.client.patch_proficiency(char_id, prof.id, &req))
                    && let Some(p) = self.char_proficiencies.iter_mut().find(|p| p.id == prof.id)
                {
                    p.proficiency_type = updated.proficiency_type;
                }
            }
            Some(prof) => {
                // Delete (back to None)
                if rt
                    .block_on(self.client.delete_proficiency(char_id, prof.id))
                    .is_ok()
                {
                    self.char_proficiencies.retain(|p| p.id != prof.id);
                }
            }
        }
    }

    /// Re-calculates derived actions (LOH, Channel Divinity, Weapons) and merges them
    /// into the current character action state.
    pub fn refresh_derived_actions(&mut self) {
        let derived = self.derive_actions();
        if let Some(ref mut actions) = self.char_actions {
            for la in derived {
                if la.max_uses.is_some() {
                    if let Some(existing) =
                        actions.limited_use.iter_mut().find(|a| a.name == la.name)
                    {
                        existing.max_uses = la.max_uses;
                        existing.description = la.description.clone();
                    } else {
                        actions.limited_use.push(la.clone());
                    }
                }
                if let Some(existing) = actions.all.iter_mut().find(|a| a.name == la.name) {
                    existing.max_uses = la.max_uses;
                    existing.description = la.description.clone();
                } else {
                    actions.all.push(la.clone());
                }
                if (la.hit_bonus.is_some() || la.damage.is_some())
                    && !actions.attack.iter().any(|a| a.name == la.name)
                {
                    actions.attack.push(la);
                }
            }
        }
    }

    /// Collects all skill proficiencies from the various builder sources,
    /// detects duplicates, and returns Vec<(skill_name, source_tag, is_duplicate)>.
    /// source_tag format: "class", "species", "feat", "background".
    /// is_duplicate = true if this skill already appeared from a higher-priority source.
    /// Source priority (high -> low): Class > Background > Species > Feat.
    #[allow(dead_code)] // used by unit tests; kept so the aggregation rules stay tested
    pub fn aggregate_skill_proficiencies(&self) -> Vec<(String, String, bool)> {
        let mut result = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

        // Helper closure
        let mut add_skills = |skills: Vec<String>, source: &str| {
            for s in skills {
                let key = s.to_lowercase();
                let is_dup = seen.contains(&key);
                if !is_dup {
                    seen.insert(key.clone());
                }
                result.push((s, source.to_string(), is_dup));
            }
        };

        // 1. Class (highest priority)
        add_skills(self.builder.skill_choices.clone(), "class");

        // 2. Background (fixed skills, not chosen by the user — still included in the list)
        if let Some(bg_id) = self.builder.bg_id
            && let Some(bg) = self.backgrounds.iter().find(|b| b.id == bg_id)
        {
            // Extract skills from background using the same logic as format_mechanic_list
            let mut bg_skills = Vec::new();
            if let Some(list) = &bg.skill_proficiencies {
                for val in list {
                    match val {
                        serde_json::Value::String(s) => {
                            bg_skills.push(s.to_string());
                        }
                        serde_json::Value::Object(map) => {
                            for (k, v) in map {
                                if let Some(true) = v.as_bool() {
                                    bg_skills.push(k.to_string());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            // Normalize skill names for consistent comparison
            let normalized_bg_skills: Vec<String> = bg_skills
                .iter()
                .map(|s| {
                    let mut chars = s.chars();
                    match chars.next() {
                        None => String::new(),
                        Some(f) => {
                            let mut result = f.to_uppercase().collect::<String>();
                            result.push_str(&chars.as_str()[1..]);
                            result
                        }
                    }
                })
                .collect();

            add_skills(normalized_bg_skills, "background");
        }

        // 3. Species (Human Skillful, dll)
        if let Some(ref race_skill) = self.builder.race_skill_choice {
            add_skills(vec![race_skill.clone()], "species");
        }

        // 4. Feat Skill
        add_skills(self.builder.feat_skill_choices.clone(), "feat");

        result
    }

    #[allow(dead_code)] // no longer used by drafting; kept for callers
    pub fn is_online(&mut self) -> bool {
        let rt = self.rt.clone();
        let online = rt.block_on(self.client.check_health());
        self.is_offline = !online;
        online
    }

    // ── Local builder draft (no server draft) ──────────────────────────────
    //
    // The wizard persists every choice to a local JSON file so it can be
    // resumed offline. This NEVER touches the network.

    /// Snapshot the current builder state as a versioned draft.
    pub fn to_draft(&self) -> crate::app::draft::BuilderDraft {
        let b = &self.builder;
        crate::app::draft::BuilderDraft {
            version: crate::app::draft::DRAFT_VERSION,
            step_index: b.step.to_index(),
            class_id: b.class_id,
            level: b.level,
            subclass_id: b.subclass_id,
            name: b.name.value().to_owned(),
            personality: b.trait_text.value().to_owned(),
            age: b.age.value().to_owned(),
            height: b.height.value().to_owned(),
            weight: b.weight.value().to_owned(),
            appearance: b.appearance.value().to_owned(),
            alignment: b.alignment.clone(),
            ideal: b.ideal.value().to_owned(),
            bond: b.bond.value().to_owned(),
            flaw: b.flaw.value().to_owned(),
            background_id: b.bg_id,
            bg_ability_bonuses: b.bg_ability_bonuses,
            background_feat_id: b.background_feat_id,
            background_skill_replacements: b.background_skill_replacements.clone(),
            grant_choices: b.grant_choices.clone(),
            species_id: b.race_id,
            lineage_id: b.lineage_id,
            race_lineage_id: b.race_lineage_id,
            lineage_spellcasting_ability: b.lineage_spellcasting_ability.clone(),
            lineage_chosen_cantrip: b.lineage_chosen_cantrip.clone(),
            keen_senses_choice: b.keen_senses_choice.clone(),
            race_skill_choice: b.race_skill_choice.clone(),
            skill_choices: b.skill_choices.clone(),
            feat_skill_choices: b.feat_skill_choices.clone(),
            weapon_mastery_choices: b.weapon_mastery_choices.clone(),
            known_spells: b.known_spells.clone(),
            chosen_languages: b.chosen_languages.clone(),
            abilities: b.abilities,
            bg_ability_bonuses_applied: b.bg_ability_bonuses,
            equipment_picks: b.equipment_picks.clone(),
            equipment_skipped: b.equipment_skipped,
            spell_picks: b.spell_picks.clone(),
            hp_method: b.hp_method.as_wire().to_string(),
            expertise_choice: b.expertise_choice.clone(),
            structured_asi_choices: b.structured_asi_choices.clone(),
            multiclass_entries: b.multiclass_entries.clone(),
        }
    }

    /// Restore builder state from a loaded draft (does not touch the network).
    pub fn apply_draft(&mut self, d: &crate::app::draft::BuilderDraft) {
        let b = &mut self.builder;
        b.step = CharacterCreationStep::from_index(d.step_index);
        b.class_id = d.class_id;
        b.level = d.level;
        b.subclass_id = d.subclass_id;
        b.name.set_value(&d.name);
        b.trait_text.set_value(&d.personality);
        b.age.set_value(&d.age);
        b.height.set_value(&d.height);
        b.weight.set_value(&d.weight);
        b.appearance.set_value(&d.appearance);
        b.alignment = d.alignment.clone();
        b.ideal.set_value(&d.ideal);
        b.bond.set_value(&d.bond);
        b.flaw.set_value(&d.flaw);
        b.bg_id = d.background_id;
        b.bg_ability_bonuses = d.bg_ability_bonuses;
        b.background_feat_id = d.background_feat_id;
        b.background_skill_replacements = d.background_skill_replacements.clone();
        b.grant_choices = d.grant_choices.clone();
        b.race_id = d.species_id;
        b.lineage_id = d.lineage_id;
        b.race_lineage_id = d.race_lineage_id;
        b.lineage_spellcasting_ability = d.lineage_spellcasting_ability.clone();
        b.lineage_chosen_cantrip = d.lineage_chosen_cantrip.clone();
        b.keen_senses_choice = d.keen_senses_choice.clone();
        b.race_skill_choice = d.race_skill_choice.clone();
        b.skill_choices = d.skill_choices.clone();
        b.feat_skill_choices = d.feat_skill_choices.clone();
        b.weapon_mastery_choices = d.weapon_mastery_choices.clone();
        b.known_spells = d.known_spells.clone();
        b.chosen_languages = d.chosen_languages.clone();
        b.abilities = d.abilities;
        // Past the Abilities step the scores are the player's own.
        if d.step_index > CharacterCreationStep::Abilities.to_index() {
            b.ability_scores = d.abilities;
            let mut sorted = d.abilities;
            sorted.sort_unstable();
            if sorted == [8, 10, 12, 13, 14, 15] {
                b.ability_method = crate::models::app_state::AbilityMethod::StandardArray;
                b.standard_scores = Some(d.abilities);
            } else {
                b.ability_method = crate::models::app_state::AbilityMethod::Manual;
            }
        }
        b.equipment_picks = d.equipment_picks.clone();
        b.equipment_skipped = d.equipment_skipped;
        b.spell_picks = d.spell_picks.clone();
        b.hp_method = match d.hp_method.as_str() {
            "auto" => crate::app::submission::HpMethod::Auto,
            _ => crate::app::submission::HpMethod::Average,
        };
        b.expertise_choice = d.expertise_choice.clone();
        b.structured_asi_choices = d.structured_asi_choices.clone();
        b.multiclass_entries = d.multiclass_entries.clone();
        // The draft stores the species feat as a pick, by name.
        self.sync_species_feat();
        let b = &mut self.builder;
        // A subclass without a confirmed class is meaningless; repairs drafts
        // saved while the right pane could confirm a subclass with no class.
        if b.class_id.is_none() && b.multiclass_entries.is_empty() {
            b.subclass_id = None;
        }
        b.active_multiclass_index = 0;
        b.adding_multiclass = false;
        b.draft_id = None; // never a server draft
        b.focus_index = 0;
    }

    /// Persist the current builder state to the local draft file.
    ///
    /// Returns `true` on success. Never performs a network call.
    pub fn save_draft(&mut self) -> bool {
        // Editing an existing character: the server is the source of truth, so
        // the local create-draft file is neither written nor touched.
        if self.builder.is_edit_mode() {
            return true;
        }
        let draft = self.to_draft();
        let path = self.storage.draft_path();
        match crate::app::draft::save_to(&path, &draft) {
            Ok(()) => {
                tracing::info!("Builder draft saved to {}", path.display());
                true
            }
            Err(e) => {
                tracing::error!("Failed to write builder draft: {e}");
                self.status_msg = format!("Could not save draft: {e}");
                false
            }
        }
    }

    /// Delete the local draft file (after a successful save or a discard).
    pub fn discard_draft(&mut self) {
        let path = self.storage.draft_path();
        if let Err(e) = crate::app::draft::delete_file(&path) {
            tracing::warn!("Failed to delete builder draft: {e}");
        }
    }
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn test_app() -> App {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        App::new(ApiClient::new(), rt.handle().clone())
    }

    #[test]
    fn save_draft_is_a_noop_in_edit_mode() {
        crate::test_env::ensure();
        let _lock = crate::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("cad_edit_draft_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: serialized by ENV_LOCK; restored below.
        let saved = std::env::var_os("XDG_DATA_HOME");
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        let mut app = test_app();
        let path = app.storage.draft_path();
        assert!(
            path.starts_with(&dir),
            "draft path must be under the temp dir"
        );
        // An existing create draft must survive untouched.
        app.builder.name.set_value("Create Draft");
        assert!(app.save_draft());
        let before = std::fs::read_to_string(&path).expect("create draft written");

        app.builder.name.set_value("Edited Name");
        app.builder.mode = crate::models::app_state::BuilderMode::Edit {
            character_id: uuid::Uuid::nil(),
            baseline: Box::new(crate::app::submission::EditBaseline {
                character_id: uuid::Uuid::nil(),
                character: crate::models::character::Character::default(),
                name: "Old".into(),
                class_id: None,
                level: 1,
                subclass_id: None,
                classes: Vec::new(),
                proficiencies: Vec::new(),
                completed_points: Vec::new(),
                weapon_mastery_choices: Vec::new(),
                known_spells: Vec::new(),
            }),
        };
        assert!(app.save_draft(), "edit-mode save_draft must report success");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        // With no prior draft, edit mode must not create one.
        let _ = std::fs::remove_file(&path);
        assert!(app.save_draft());
        assert!(
            !path.exists(),
            "edit mode must not write builder_draft.json"
        );

        // SAFETY: still serialized by ENV_LOCK.
        if let Some(saved) = saved {
            unsafe { std::env::set_var("XDG_DATA_HOME", saved) };
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn app_draft_roundtrip_restores_structured_asi_choices() {
        use crate::models::app_state::BuilderAsiChoice;
        let mut app = test_app();
        app.builder.structured_asi_choices = vec![BuilderAsiChoice {
            class_id: 3,
            level: 8,
            bumps: [0; 6],
            feat_id: Some(17),
            label: "Alert".into(),
        }];
        let draft = app.to_draft();
        let mut fresh = test_app();
        fresh.apply_draft(&draft);
        assert_eq!(
            fresh.builder.structured_asi_choices,
            app.builder.structured_asi_choices
        );
    }

    #[test]
    fn app_draft_roundtrip_restores_multiclass_entries() {
        use crate::models::app_state::BuilderClassEntry;
        let mut app = test_app();
        app.builder.multiclass_entries = vec![BuilderClassEntry {
            class_id: 1,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level: 5,
            subclass_id: Some(133),
            subclass_short_name: None,
            subclass_unlock_level: 3,
        }];
        let draft = app.to_draft();
        let mut fresh = test_app();
        fresh.apply_draft(&draft);
        assert_eq!(
            fresh.builder.multiclass_entries,
            app.builder.multiclass_entries
        );
    }

    #[test]
    fn apply_draft_drops_subclass_when_no_class_is_confirmed() {
        let mut src = test_app();
        src.builder.class_id = None;
        src.builder.multiclass_entries.clear();
        src.builder.subclass_id = Some(133);
        let draft = src.to_draft();
        let mut fresh = test_app();
        fresh.apply_draft(&draft);
        assert_eq!(fresh.builder.class_id, None);
        assert_eq!(fresh.builder.subclass_id, None);
    }

    #[test]
    fn apply_draft_keeps_subclass_when_class_is_confirmed() {
        let mut src = test_app();
        src.builder.class_id = Some(1);
        src.builder.subclass_id = Some(133);
        let draft = src.to_draft();
        let mut fresh = test_app();
        fresh.apply_draft(&draft);
        assert_eq!(fresh.builder.subclass_id, Some(133));
    }

    fn set_skills(app: &mut App, class: &[&str], species: Option<&str>, feat: &[&str]) {
        app.builder.skill_choices = class.iter().map(|s| s.to_string()).collect();
        app.builder.race_skill_choice = species.map(|s| s.to_string());
        app.builder.feat_skill_choices = feat.iter().map(|s| s.to_string()).collect();
    }

    #[test]
    fn test_merge_class_species_feat_no_duplicate() {
        let mut app = test_app();
        set_skills(
            &mut app,
            &["Stealth", "Perception"],
            Some("Insight"),
            &["Acrobatics"],
        );
        let result = app.aggregate_skill_proficiencies();
        // 4 unique, no is_duplicate=true
        assert_eq!(result.len(), 4);
        assert!(!result.iter().any(|(_, _, dup)| *dup));
        // Source order: class first, then species, then feat
        assert_eq!(result[0].1, "class");
        assert_eq!(result[1].1, "class");
        assert_eq!(result[2].1, "species");
        assert_eq!(result[3].1, "feat");
    }

    #[test]
    fn test_merge_duplicate_flag_for_lower_priority_source() {
        let mut app = test_app();
        // Stealth from Class (high priority) AND from Feat (low priority)
        set_skills(&mut app, &["Stealth"], None, &["Stealth"]);
        let result = app.aggregate_skill_proficiencies();
        assert_eq!(result.len(), 2);
        // The one from class: not a duplicate; the one from feat: duplicate
        assert!(!result[0].2);
        assert!(result[1].2);
        assert_eq!(result[1].0, "Stealth");
        assert_eq!(result[1].1, "feat");
    }

    #[test]
    fn test_merge_duplicate_detection_case_insensitive() {
        let mut app = test_app();
        set_skills(&mut app, &["stealth"], None, &["Stealth"]);
        let result = app.aggregate_skill_proficiencies();
        assert!(
            result[1].2,
            "feat 'Stealth' must be detected as a duplicate of class 'stealth'"
        );
    }

    #[test]
    fn test_merge_species_flag_when_class_already_has() {
        let mut app = test_app();
        set_skills(&mut app, &["Insight"], Some("Insight"), &[]);
        let result = app.aggregate_skill_proficiencies();
        assert!(result[1].2, "species Insight is a duplicate of class");
        assert_eq!(result[1].1, "species");
    }

    #[test]
    fn test_merge_empty_builder_returns_empty() {
        let app = test_app();
        assert!(app.aggregate_skill_proficiencies().is_empty());
    }

    #[test]
    fn test_spellcasting_prefers_backend_sheet_values() {
        let mut app = test_app();
        app.active_sheet_spellcasting = vec![crate::models::character_sheet::SheetSpellcasting {
            class_id: None,
            class_name: "Wizard".into(),
            ability: "int".into(),
            save_dc: 16,
            attack_bonus: 8,
        }];
        assert_eq!(app.spell_save_dc(), Some(16));
        assert_eq!(app.spell_attack_bonus(), Some(8));
    }
}
