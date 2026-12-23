use crate::models::features::Feature;
use crate::text_input::TextInputState;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CharacterCreationStep {
    Class,
    Background,
    Species,
    Languages,
    Abilities,
    Equipment,
    Spells,
    Summary,
}

impl CharacterCreationStep {
    /// Stable on-disk index used by `app::draft::BuilderDraft`.
    pub fn to_index(self) -> usize {
        match self {
            CharacterCreationStep::Class => 0,
            CharacterCreationStep::Background => 1,
            CharacterCreationStep::Species => 2,
            CharacterCreationStep::Languages => 3,
            CharacterCreationStep::Abilities => 4,
            CharacterCreationStep::Equipment => 5,
            CharacterCreationStep::Spells => 6,
            CharacterCreationStep::Summary => 7,
        }
    }

    /// Inverse of [`to_index`]; unknown indices fall back to Class.
    pub fn from_index(i: usize) -> Self {
        match i {
            0 => CharacterCreationStep::Class,
            1 => CharacterCreationStep::Background,
            2 => CharacterCreationStep::Species,
            3 => CharacterCreationStep::Languages,
            4 => CharacterCreationStep::Abilities,
            5 => CharacterCreationStep::Equipment,
            6 => CharacterCreationStep::Spells,
            7 => CharacterCreationStep::Summary,
            _ => CharacterCreationStep::Class,
        }
    }
}

impl std::fmt::Display for CharacterCreationStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BgAbilityChoice {
    pub options: Vec<String>,
    pub weights: Vec<i32>,
    pub selected_idx: Option<usize>, // Which option was selected
}

// Several BuilderState fields are written by orphaned sub-step modules
// (step_summary, step_details, step_spells, …) that are not yet declared in
// `ui/builder/mod.rs`.  They are kept because the builder rework (Phase 1b+)
// will wire those steps back in.  `dead_code` is silenced at the struct level
// until then.
#[allow(dead_code)]
pub const MAX_STANDARD_TOTAL_LEVEL: i32 = 20;

/// One structured ASI or feat choice made in the builder.
///
/// `bumps` are the +1/+2 stat increases (only used when `feat_id` is None).
/// Keyed by `(class_id, level)`; re-submitting the same slot replaces it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuilderAsiChoice {
    pub class_id: i32,
    pub level: i32,
    pub bumps: [i32; 6],
    pub feat_id: Option<i32>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum BuilderMode {
    #[default]
    Create,
    /// Editing an existing character. `baseline` is the server state captured
    /// when the builder was opened; origin steps are locked in this mode.
    Edit {
        character_id: uuid::Uuid,
        baseline: Box<crate::builder::submission::EditBaseline>,
    },
}

/// One spell chosen in the builder's Spells step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuilderSpellPick {
    /// What grants it: `class:<id>`, `subclass:<class id>` or `feat:<id>`.
    pub source: String,
    pub spell_id: i32,
    /// False only for a spellbook spell that is not prepared.
    pub prepared: bool,
    #[serde(default)]
    pub in_spellbook: bool,
}

fn default_unlock_level() -> i32 {
    3
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuilderClassEntry {
    pub class_id: i32,
    pub class_name: String,
    pub source_slug: String,
    pub level: i32,
    pub subclass_id: Option<i32>,
    pub subclass_short_name: Option<String>,
    /// Level at which this class picks its subclass (3 for most classes).
    #[serde(default = "default_unlock_level")]
    pub subclass_unlock_level: i32,
}

/// Everything the player chose in the character builder so far.
#[allow(dead_code)]
pub struct BuilderState {
    pub mode: BuilderMode,
    pub multiclass_entries: Vec<BuilderClassEntry>,
    /// Index into `multiclass_entries` of the class shown in the right pane.
    pub active_multiclass_index: usize,
    pub step: CharacterCreationStep,
    pub name: TextInputState,
    pub race_id: Option<i32>,
    /// The class that has been **confirmed** (Tab/confirm) and will be saved.
    pub class_id: Option<i32>,
    /// The class currently **highlighted for preview** (Enter in the list).
    /// The right pane renders this class's details; it becomes `class_id` on Tab-confirm.
    #[allow(dead_code)] // preview highlight wired in the picker rework
    pub previewed_class_id: Option<i32>,
    pub subclass_id: Option<i32>,
    pub bg_id: Option<i32>,
    #[allow(dead_code)] // race/species bonus feat (Versatile) — wired in species picker rework
    pub bonus_feat_id: Option<i32>,
    pub background_feat_id: Option<i32>, // background bonus feat
    pub race_skill_choice: Option<String>, // Human Skillful: bonus skill proficiency
    pub builder_pending_feature: Option<Feature>,
    /// Weapon masteries chosen via FeatWeaponMastery step (weapon names).
    pub weapon_mastery_choices: Vec<String>,
    /// Skill proficiencies chosen via FeatSkillChoice step.
    pub feat_skill_choices: Vec<String>,
    pub bg_ability_bonuses: [i32; 6],
    pub bg_ability_choices: Vec<BgAbilityChoice>, // Parsed choices
    pub abilities: [i32; 6],
    pub ability_mode: AbilityMode,
    pub ability_focus: usize,
    pub standard_pool: Vec<bool>,
    pub skill_choices: Vec<String>,
    pub background_skill_replacements: Vec<String>, // Skills chosen to replace duplicate background skills
    /// HP method chosen on the Summary step for level-ups (Average default).
    pub hp_method: crate::builder::submission::HpMethod,
    /// XPHB-only list filter toggled with `x` (Class/Background/Species).
    /// Inert when the backend did not return source_slug values.
    pub xphb_filter_on: bool,
    /// Expertise chosen from a class feature (e.g. Wizard Scholar, level 2).
    /// `None` until the player picks one; the plan never invents a value.
    pub expertise_choice: Option<String>,
    pub known_spells: Vec<i32>,
    pub age: TextInputState,
    pub height: TextInputState,
    pub weight: TextInputState,
    pub appearance: TextInputState, // eye, hair, skin
    pub alignment: String,          // kept as String: driven by list picker, not typed
    pub trait_text: TextInputState,
    pub ideal: TextInputState,
    pub bond: TextInputState,
    pub flaw: TextInputState,
    pub skip_subclass: bool,
    pub spellcasting_type: String,
    pub language_count: i32,
    pub draft_id: Option<uuid::Uuid>,
    /// A loaded local draft awaiting the Resume/Discard decision in the
    /// character list. `None` when there is nothing to resume.
    #[allow(dead_code)] // read on Resume; written on builder entry
    pub pending_draft: Option<crate::builder::draft::BuilderDraft>,
    pub level: i32,
    pub species_id: Option<i32>,
    pub lineage_id: Option<i32>,
    pub subrace_id: Option<i32>, // alias for lineage_id used in step_race
    pub race_lineages: Vec<crate::models::RaceLineage>,
    pub race_lineage_id: Option<i32>,
    pub lineage_spellcasting_ability: Option<String>, // "int" | "wis" | "cha"
    pub lineage_chosen_cantrip: Option<String>,       // e.g. "Minor Illusion"
    pub keen_senses_choice: Option<String>,           // "insight" | "perception" | "survival"
    pub chosen_languages: Vec<String>,                // 2 languages from Standard Languages
    /// Generic grant picker (duplicate background skill, class grants).
    pub active_grant_picker: Option<crate::models::grant_picker::GrantPicker>,
    /// Picks per `grant_key` (e.g. `class:...:skill`), persisted in the draft.
    pub grant_choices: std::collections::BTreeMap<String, Vec<String>>,
    pub ability_scores: [i32; 6],      // used by step_abilities
    pub ability_method: AbilityMethod, // StandardArray / PointBuy / Manual
    /// The standard array as placed by the player; `None` = the class default.
    pub standard_scores: Option<[i32; 6]>,
    /// Chosen option per equipment group (see `app::equipment`); 0 when absent.
    pub equipment_picks: std::collections::BTreeMap<String, usize>,
    /// The player wants no starting equipment at all.
    pub equipment_skipped: bool,
    /// Spellcasting ability of an origin Magic Initiate, set on save.
    pub background_feat_ability: Option<String>,
    /// The same for the feat granted by the species.
    pub bonus_feat_ability: Option<String>,
    /// Class options an edited character already had.
    pub saved_class_options: crate::builder::class_options::SavedClassOptions,
    /// Equipment without a compendium item, written to the notes on save.
    pub equipment_notes: Vec<String>,
    pub spell_picks: Vec<BuilderSpellPick>,
    /// Per-feature choices: key = ClassFeature.id, value = Vec of chosen strings
    /// (weapon names, skill names, feat names, etc.).
    pub class_feature_choices: std::collections::HashMap<i32, Vec<String>>,
    /// ASI choices: key = character_level (4, 8, 12, 16, 20), value = description
    /// (e.g., "+2 Intelligence" or "Feat: Tough").
    pub asi_choices: std::collections::HashMap<i32, String>,
    /// Structured ASI/feat choices, keyed by `(class_id, level)` (upserted).
    /// Sent to the backend only at final submission (Create mode).
    pub structured_asi_choices: Vec<BuilderAsiChoice>,
    pub progression_manifest: Option<crate::models::ProgressionManifest>,
    pub progression_slot_level: Option<i32>,
}

impl Default for BuilderState {
    fn default() -> Self {
        Self {
            mode: BuilderMode::Create,
            multiclass_entries: Vec::new(),
            active_multiclass_index: 0,
            step: CharacterCreationStep::Class,
            name: TextInputState::new(60),
            race_id: None,
            class_id: None,
            previewed_class_id: None,
            subclass_id: None,
            bg_id: None,
            bonus_feat_id: None,
            background_feat_id: None,
            race_skill_choice: None,
            builder_pending_feature: None,
            weapon_mastery_choices: Vec::new(),
            feat_skill_choices: Vec::new(),
            bg_ability_bonuses: [0; 6],
            bg_ability_choices: Vec::new(),
            abilities: [10; 6], // default to 10 for point buy / manual
            ability_mode: AbilityMode::Manual,
            ability_focus: 0,
            standard_pool: vec![true; 6],
            skill_choices: Vec::new(),
            hp_method: crate::builder::submission::HpMethod::default(),
            xphb_filter_on: false,
            expertise_choice: None,
            known_spells: Vec::new(),
            age: TextInputState::new(0),
            height: TextInputState::new(0),
            weight: TextInputState::new(0),
            appearance: TextInputState::new(0),
            alignment: String::new(),
            trait_text: TextInputState::new(0),
            ideal: TextInputState::new(0),
            bond: TextInputState::new(0),
            flaw: TextInputState::new(0),
            skip_subclass: false,
            spellcasting_type: String::new(),
            language_count: 0,
            draft_id: None,
            pending_draft: None,
            level: 1,
            species_id: None,
            lineage_id: None,
            subrace_id: None,
            race_lineages: Vec::new(),
            race_lineage_id: None,
            lineage_spellcasting_ability: None,
            lineage_chosen_cantrip: None,
            keen_senses_choice: None,
            chosen_languages: Vec::new(),
            active_grant_picker: None,
            grant_choices: std::collections::BTreeMap::new(),
            ability_scores: [8; 6],
            ability_method: AbilityMethod::StandardArray,
            standard_scores: None,
            equipment_picks: std::collections::BTreeMap::new(),
            equipment_skipped: false,
            background_feat_ability: None,
            bonus_feat_ability: None,
            saved_class_options: Default::default(),
            equipment_notes: Vec::new(),
            spell_picks: Vec::new(),
            class_feature_choices: std::collections::HashMap::new(),
            asi_choices: std::collections::HashMap::new(),
            structured_asi_choices: Vec::new(),
            progression_manifest: None,
            progression_slot_level: None,
            background_skill_replacements: Vec::new(),
        }
    }
}

impl BuilderState {
    #[allow(dead_code)] // kept for future validation wiring
    pub fn all_abilities_set(&self) -> bool {
        match self.ability_mode {
            AbilityMode::Manual => true,
            AbilityMode::StandardArray => self.abilities.iter().all(|&v| v != 0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AbilityMode {
    Manual,
    #[allow(dead_code)] // reserved: standard-array mode returns in the picker rework
    StandardArray,
}

/// Method used in the 5-step builder's ability score allocation step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AbilityMethod {
    #[allow(dead_code)] // reserved: standard-array mode re-enters in the picker rework
    StandardArray,
    PointBuy,
    Manual,
}

impl BuilderState {
    /// The class currently shown in the right pane (multiclass-aware).
    pub fn active_class_entry(&self) -> Option<&BuilderClassEntry> {
        self.multiclass_entries.get(self.active_multiclass_index)
    }

    pub fn active_class_id(&self) -> Option<i32> {
        self.active_class_entry()
            .map(|e| e.class_id)
            .or(self.class_id)
    }

    pub fn active_class_level(&self) -> i32 {
        self.active_class_entry()
            .map(|e| e.level)
            .unwrap_or(self.level)
    }

    /// Keep the legacy primary fields (`class_id`, `level`, `subclass_id`)
    /// mirrored with `multiclass_entries[0]` so single-class callers still work.
    pub fn sync_primary_fields_from_entries(&mut self) {
        if let Some(first) = self.multiclass_entries.first() {
            self.class_id = Some(first.class_id);
            self.level = first.level;
            self.subclass_id = first.subclass_id;
        }
    }

    pub fn total_builder_level(&self) -> i32 {
        if self.multiclass_entries.is_empty() {
            self.level
        } else {
            self.multiclass_entries.iter().map(|e| e.level).sum()
        }
    }

    pub fn is_manual_mode(&self) -> bool {
        matches!(self.ability_method, AbilityMethod::Manual)
    }

    /// True when the builder edits an existing character (`BuilderMode::Edit`).
    pub fn is_edit_mode(&self) -> bool {
        matches!(self.mode, BuilderMode::Edit { .. })
    }

    pub fn can_increase_level(&self) -> bool {
        self.is_manual_mode() || self.total_builder_level() < MAX_STANDARD_TOTAL_LEVEL
    }

    pub fn exceeds_standard_level_cap(&self) -> bool {
        self.total_builder_level() > MAX_STANDARD_TOTAL_LEVEL
    }

    #[allow(dead_code)]
    pub fn add_multiclass_entry(&mut self, entry: BuilderClassEntry) -> Result<(), &'static str> {
        if entry.level < 1 {
            return Err("class level must be at least 1");
        }
        if self
            .multiclass_entries
            .iter()
            .any(|e| e.class_id == entry.class_id)
        {
            return Err("class is already in multiclass list");
        }
        let is_2024 = entry.source_slug.eq_ignore_ascii_case("XPHB");
        let is_2014 = entry.source_slug.eq_ignore_ascii_case("PHB");
        let has_2024 = self
            .multiclass_entries
            .iter()
            .any(|e| e.source_slug.eq_ignore_ascii_case("XPHB"));
        let has_2014 = self
            .multiclass_entries
            .iter()
            .any(|e| e.source_slug.eq_ignore_ascii_case("PHB"));
        if (is_2024 && has_2014) || (is_2014 && has_2024) {
            return Err("2024 (XPHB) and 2014 (PHB) classes cannot be multiclassed together");
        }
        if !self.is_manual_mode()
            && self.total_builder_level() + entry.level > MAX_STANDARD_TOTAL_LEVEL
        {
            return Err("total level cannot exceed 20 outside Manual mode");
        }
        self.multiclass_entries.push(entry);
        Ok(())
    }

    #[allow(dead_code)]
    pub fn adjust_multiclass_level(&mut self, class_id: i32, delta: i32) -> bool {
        let total = self.total_builder_level();
        let manual = self.is_manual_mode();
        let Some(entry) = self
            .multiclass_entries
            .iter_mut()
            .find(|e| e.class_id == class_id)
        else {
            return false;
        };
        let next = entry.level + delta;
        if next < 1 {
            return false;
        }
        if delta > 0 && !manual && total + delta > MAX_STANDARD_TOTAL_LEVEL {
            return false;
        }
        entry.level = next;
        true
    }

    #[allow(dead_code)]
    pub fn remove_multiclass_entry(&mut self, class_id: i32) -> bool {
        let before = self.multiclass_entries.len();
        self.multiclass_entries.retain(|e| e.class_id != class_id);
        self.multiclass_entries.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_mode_defaults_to_create() {
        assert_eq!(BuilderState::default().mode, BuilderMode::Create);
    }

    #[test]
    fn level_cap_enforced_for_standard_and_point_buy_only() {
        let mut st = BuilderState::default();
        for method in [AbilityMethod::StandardArray, AbilityMethod::PointBuy] {
            st.ability_method = method;
            st.level = 19;
            assert!(st.can_increase_level());
            st.level = 20;
            assert!(!st.can_increase_level());
            assert!(!st.exceeds_standard_level_cap());
        }

        st.ability_method = AbilityMethod::Manual;
        st.level = 20;
        assert!(st.can_increase_level());
        st.level = 21;
        assert!(st.exceeds_standard_level_cap());
    }

    #[test]
    fn multiclass_entries_compute_total_level_and_enforce_cap() {
        let mut st = BuilderState {
            ability_method: AbilityMethod::StandardArray,
            ..BuilderState::default()
        };
        st.add_multiclass_entry(BuilderClassEntry {
            class_id: 1,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level: 5,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        })
        .unwrap();
        st.add_multiclass_entry(BuilderClassEntry {
            class_id: 2,
            class_name: "Tactician".into(),
            source_slug: "TacticianR20".into(),
            level: 3,
            subclass_id: None,
            subclass_short_name: Some("Scholar".into()),
            subclass_unlock_level: 3,
        })
        .unwrap();
        assert_eq!(st.total_builder_level(), 8);
        assert!(st.adjust_multiclass_level(1, 12));
        assert_eq!(st.total_builder_level(), 20);
        assert!(!st.adjust_multiclass_level(1, 1));

        st.ability_method = AbilityMethod::Manual;
        assert!(st.adjust_multiclass_level(1, 1));
        assert_eq!(st.total_builder_level(), 21);
        assert!(st.exceeds_standard_level_cap());
    }

    #[test]
    fn multiclass_rejects_duplicate_and_2024_2014_mix() {
        let mut st = BuilderState::default();
        st.add_multiclass_entry(BuilderClassEntry {
            class_id: 1,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level: 1,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        })
        .unwrap();

        assert!(
            st.add_multiclass_entry(BuilderClassEntry {
                class_id: 1,
                class_name: "Wizard".into(),
                source_slug: "XPHB".into(),
                level: 1,
                subclass_id: None,
                subclass_short_name: None,
                subclass_unlock_level: 3,
            })
            .is_err()
        );
        assert!(
            st.add_multiclass_entry(BuilderClassEntry {
                class_id: 2,
                class_name: "Fighter".into(),
                source_slug: "PHB".into(),
                level: 1,
                subclass_id: None,
                subclass_short_name: None,
                subclass_unlock_level: 3,
            })
            .is_err()
        );
    }
}
