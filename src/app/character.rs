use ratatui::widgets::ListState;
use uuid::Uuid;

use crate::App;
use crate::app::ClassFeatureSection;
use crate::app::submission::EditBaseline;
use crate::models::app_state::{
    BuilderClassEntry, BuilderMode, BuilderState, EditSection, Screen, SheetTab,
};
use crate::models::character::{
    Character, CharacterClass, CharacterClassResponse, CharacterProficiency, CharacterSpell,
    DecisionPoint, DecisionStatus, ProgressionManifest,
};
use crate::models::compendium::{ClassDetailResponse, ClassFeature, SubclassFeature};
use crate::utils::storage::FullCharacterCache;

/// The plain grant value a completed decision-point choice stands for. The
/// backend reports proficiency grants as `"{category}: {name} ({type})"` with
/// id `proficiency:<n>`; those become the canonical skill name (e.g.
/// `"skill: investigation (expertise)"` -> `"Investigation"`). Other choices
/// keep their description unchanged.
pub fn choice_value(c: &crate::models::character::DecisionPointChoice) -> String {
    if !c.id.starts_with("proficiency:") {
        return c.description.clone();
    }
    let mut name = c.description.trim();
    if let Some(stripped) = name.strip_suffix(')')
        && let Some(idx) = stripped.rfind(" (")
    {
        name = &stripped[..idx];
    }
    if let Some((_, rest)) = name.split_once(": ") {
        name = rest;
    }
    match crate::app::submission::canonical_skill(name) {
        Some(canon) => crate::app::submission::skill_display_name(canon).to_string(),
        None => name.to_string(),
    }
}

/// Everything `open_builder_edit` fetched for one character. Borrowed so the
/// hydration itself stays a pure function that tests can drive with fixtures.
pub struct EditFetch<'a> {
    pub character: &'a Character,
    pub classes: &'a [CharacterClassResponse],
    /// `subclass_unlock_level` per entry of `classes` (same order; 3 when unknown).
    pub unlock_levels: &'a [i32],
    pub proficiencies: &'a [CharacterProficiency],
    /// Raw `GET /characters/{id}/weapon-masteries` rows (`mastery_name` used).
    pub masteries: &'a [serde_json::Value],
    pub spells: &'a [CharacterSpell],
    pub manifest: &'a ProgressionManifest,
    /// Number of Level-1 skill slots of the primary class (0 when unknown).
    pub primary_skill_slots: usize,
}

/// Skill names of the character's class-sourced skill proficiencies, in the
/// order the server returned them, minus `claimed` names, capped at `slots`.
/// Rebuilds the L1 skill slots of an edit: the server stores one row per skill
/// and the create request carried no grant key, so the slot picks can only be
/// recovered from the proficiency rows.
pub fn recover_skill_slot_picks(
    profs: &[CharacterProficiency],
    claimed: &[String],
    slots: usize,
) -> Vec<String> {
    let claimed: Vec<String> = claimed
        .iter()
        .filter_map(|c| crate::app::submission::canonical_skill(c).map(str::to_string))
        .collect();
    profs
        .iter()
        .filter(|p| p.category == "skill" && p.source.as_deref() == Some("class"))
        .filter_map(|p| crate::app::submission::canonical_skill(&p.name))
        .filter(|name| !claimed.iter().any(|c| c == name))
        .take(slots)
        .map(|name| crate::app::submission::skill_display_name(name).to_string())
        .collect()
}

/// Expertise picks recovered from class-sourced expertise rows: at most
/// `limit`, skipping `claimed` names, and limited to the Scholar list when
/// `scholar_list` is set (the Wizard Scholar choices come from those six).
pub fn recover_expertise_picks(
    profs: &[CharacterProficiency],
    claimed: &[String],
    limit: usize,
    scholar_list: bool,
) -> Vec<String> {
    const SCHOLAR: [&str; 6] = [
        "arcana",
        "history",
        "investigation",
        "medicine",
        "nature",
        "religion",
    ];
    let claimed: Vec<String> = claimed
        .iter()
        .filter_map(|c| crate::app::submission::canonical_skill(c).map(str::to_string))
        .collect();
    profs
        .iter()
        .filter(|p| {
            p.category == "skill"
                && p.proficiency_type == "expertise"
                && p.source.as_deref() == Some("class")
        })
        .filter_map(|p| crate::app::submission::canonical_skill(&p.name))
        .filter(|name| !scholar_list || SCHOLAR.contains(name))
        .filter(|name| !claimed.iter().any(|c| c == name))
        .take(limit)
        .map(|name| crate::app::submission::skill_display_name(name).to_string())
        .collect()
}

/// Build the builder state for editing an existing character from fetched data.
///
/// Origin choices (background, species, languages, base abilities) are copied
/// from the character and locked by the UI in `BuilderMode::Edit`. The primary
/// class comes first in `multiclass_entries`. Returns a state whose `mode` is
/// `Edit` with the captured baseline; the caller sets screen and step.
pub fn hydrate_edit_builder(f: &EditFetch) -> BuilderState {
    let mut pairs: Vec<(&CharacterClassResponse, i32)> = f
        .classes
        .iter()
        .enumerate()
        .map(|(i, c)| (c, f.unlock_levels.get(i).copied().unwrap_or(3)))
        .collect();
    // Primary first; stable sort keeps the server order for the rest.
    pairs.sort_by_key(|(c, _)| !c.is_primary);
    let entries: Vec<BuilderClassEntry> = pairs
        .iter()
        .map(|(c, unlock)| BuilderClassEntry {
            class_id: c.class_id,
            class_name: c.class_name.clone(),
            source_slug: c.class_source.clone(),
            level: c.level,
            subclass_id: c.subclass_id,
            subclass_short_name: c.subclass_short_name.clone(),
            subclass_unlock_level: *unlock,
        })
        .collect();

    let completed_points: Vec<DecisionPoint> = f
        .manifest
        .decision_points
        .iter()
        .filter(|dp| dp.status == DecisionStatus::Complete)
        .cloned()
        .collect();
    let weapon_mastery_choices: Vec<String> = f
        .masteries
        .iter()
        .filter_map(|m| m.get("mastery_name").and_then(|v| v.as_str()))
        .map(str::to_string)
        .collect();
    let known_spells: Vec<i32> = f.spells.iter().map(|s| s.spell_id).collect();
    let abilities = [
        f.character.strength,
        f.character.dexterity,
        f.character.constitution,
        f.character.intelligence,
        f.character.wisdom,
        f.character.charisma,
    ];

    let mut state = BuilderState {
        multiclass_entries: entries.clone(),
        active_multiclass_index: 0,
        bg_id: f.character.background_id,
        race_id: f.character.race_id,
        subrace_id: f.character.subrace_id,
        abilities,
        ability_scores: abilities,
        bg_ability_bonuses: [0; 6],
        weapon_mastery_choices: weapon_mastery_choices.clone(),
        known_spells: known_spells.clone(),
        chosen_languages: f.character.languages.clone().unwrap_or_default(),
        progression_manifest: Some(f.manifest.clone()),
        ..BuilderState::default()
    };
    state.name.set_value(&f.character.name);
    state.sync_primary_fields_from_entries();

    // Completed grant picks (skills, expertise, languages, masteries, ...).
    for dp in &f.manifest.decision_points {
        if let Some(gk) = &dp.grant_key
            && dp.status == DecisionStatus::Complete
            && !dp.current_choices.is_empty()
        {
            let values: Vec<String> = dp.current_choices.iter().map(choice_value).collect();
            state.grant_choices.insert(gk.clone(), values);
        }
        if let Some(choice) = dp.current_choices.first()
            && dp.choice_type == "asi"
            && dp.status == DecisionStatus::Complete
        {
            state
                .asi_choices
                .insert(dp.level, choice.description.clone());
        }
    }
    // Recover what the create flow stored but the progression does not report
    // (see `recover_skill_slot_picks`). Claimed = picks already attributed.
    let claimed_by_grants: Vec<String> = state.grant_choices.values().flatten().cloned().collect();
    let slot_picks =
        recover_skill_slot_picks(f.proficiencies, &claimed_by_grants, f.primary_skill_slots);
    state.skill_choices = slot_picks.clone();
    let mut claimed_all = claimed_by_grants;
    claimed_all.extend(slot_picks);
    for dp in &f.manifest.decision_points {
        let Some(gk) = dp.grant_key.as_deref() else {
            continue;
        };
        if !gk.ends_with(":expertise") || dp.status == DecisionStatus::Complete {
            continue;
        }
        let picks = recover_expertise_picks(
            f.proficiencies,
            &claimed_all,
            dp.required_count.max(0) as usize,
            gk.contains("wizard:scholar"),
        );
        if !picks.is_empty() {
            claimed_all.extend(picks.iter().cloned());
            state.grant_choices.insert(gk.to_string(), picks);
        }
    }

    state.expertise_choice = state
        .grant_choices
        .iter()
        .find(|(k, _)| k.ends_with(":expertise"))
        .and_then(|(_, v)| v.first().cloned());

    state.mode = BuilderMode::Edit {
        character_id: f.character.id,
        baseline: Box::new(EditBaseline {
            character_id: f.character.id,
            character: f.character.clone(),
            name: f.character.name.clone(),
            class_id: state.class_id,
            level: state.level,
            subclass_id: state.subclass_id,
            classes: entries,
            proficiencies: f.proficiencies.to_vec(),
            completed_points,
            weapon_mastery_choices,
            known_spells,
        }),
    };
    state
}

/// Merge a stateless preview with the baseline's completed decision points.
///
/// Each preview point whose (class, source, level, choice_type, grant_key)
/// matches a completed baseline point is replaced by that baseline point, so it
/// stays `Complete` with its recorded choices. Points at new levels (or not in
/// the baseline) keep the preview's status.
pub fn merge_edit_preview(
    preview: Vec<DecisionPoint>,
    completed: &[DecisionPoint],
) -> Vec<DecisionPoint> {
    preview
        .into_iter()
        .map(|dp| {
            completed
                .iter()
                .find(|c| {
                    c.class_name == dp.class_name
                        && c.source_slug == dp.source_slug
                        && c.level == dp.level
                        && c.choice_type == dp.choice_type
                        && c.grant_key == dp.grant_key
                })
                .cloned()
                .unwrap_or(dp)
        })
        .collect()
}

impl App {
    /// Open the builder to edit an existing character (`e` in the list/sheet).
    /// Fetches the character's current state and hydrates `self.builder` in
    /// `BuilderMode::Edit`. On a fetch error the screen does not change.
    pub fn open_builder_edit(&mut self, character_id: Uuid, return_to_sheet: bool) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        let fetched = rt.block_on(async {
            let character = client.get_character(character_id).await?;
            let classes = client.get_character_classes(character_id).await?;
            let mut unlock_levels = Vec::with_capacity(classes.len());
            let mut primary_skill_slots = 0usize;
            for (idx, c) in classes.iter().enumerate() {
                let unlock = match client
                    .get_class_detail(&c.class_name, &c.class_source)
                    .await
                {
                    Ok(d) => {
                        if idx == 0 {
                            primary_skill_slots =
                                crate::ui::builder::step_class::parse_skill_choices_pub(&d.class).0;
                        }
                        d.subclasses
                            .first()
                            .map(|s| s.subclass.unlock_level)
                            .unwrap_or(3)
                    }
                    Err(_) => 3,
                };
                unlock_levels.push(unlock);
            }
            let proficiencies = client.get_proficiencies(character_id).await?;
            let masteries = client.get_weapon_masteries(character_id).await?;
            let spells = client.get_character_spells(character_id).await?;
            let feats = client.get_feats(character_id).await?;
            // An older backend has no such endpoint.
            let optional_features = client
                .get_character_optional_features(character_id)
                .await
                .unwrap_or_default();
            let manifest = client.get_progression_manifest(character_id).await?;
            Ok::<_, crate::client::ApiError>((
                character,
                classes,
                unlock_levels,
                proficiencies,
                masteries,
                spells,
                feats,
                optional_features,
                manifest,
                primary_skill_slots,
            ))
        });

        match fetched {
            Ok((
                character,
                classes,
                unlock_levels,
                proficiencies,
                masteries,
                spells,
                feats,
                optional_features,
                manifest,
                primary_skill_slots,
            )) => {
                let fetch = EditFetch {
                    character: &character,
                    classes: &classes,
                    unlock_levels: &unlock_levels,
                    proficiencies: &proficiencies,
                    masteries: &masteries,
                    spells: &spells,
                    manifest: &manifest,
                    primary_skill_slots,
                };
                self.builder = hydrate_edit_builder(&fetch);
                self.load_saved_class_options(&feats, &optional_features);
                self.edit_return_to_sheet = return_to_sheet;
                self.status_msg.clear();
                self.screen = Screen::CharacterBuilder;
            }
            Err(e) => {
                self.status_msg = format!("Could not open character for editing: {e}");
            }
        }
    }

    /// Fill the Level field with the real level: the sum of the class levels.
    /// XP only decides for a character whose classes are unknown.
    pub fn init_edit_level(&mut self, character: &Character) {
        let class_levels: i32 = self
            .char_classes
            .iter()
            .filter(|cc| cc.character_id == character.id)
            .map(|cc| cc.level)
            .sum();
        self.edit_original_level = if class_levels > 0 {
            class_levels
        } else {
            character.level_from_xp()
        };
        self.edit_original_xp = character.experience_pts;
        self.edit_buffers[2] = self.edit_original_level.to_string();
    }

    pub fn open_edit_character(&mut self, character: &Character, return_to_sheet: bool) {
        self.edit_character_id = Some(character.id);
        self.edit_return_to_sheet = return_to_sheet;
        self.edit_section = EditSection::Fields;
        self.edit_field_index = 0;

        self.edit_buffers[0] = character.name.clone();
        self.edit_buffers[1] = character.experience_pts.to_string();
        self.edit_buffers[3] = character.max_hp.to_string();
        self.edit_buffers[4] = character.current_hp.to_string();
        self.edit_buffers[5] = character.temp_hp.to_string();
        self.edit_buffers[6] = character.strength.to_string();
        self.edit_buffers[7] = character.dexterity.to_string();
        self.edit_buffers[8] = character.constitution.to_string();
        self.edit_buffers[9] = character.intelligence.to_string();
        self.edit_buffers[10] = character.wisdom.to_string();
        self.edit_buffers[11] = character.charisma.to_string();
        self.edit_buffers[12] = if character.inspiration {
            "Yes".to_string()
        } else {
            "No".to_string()
        };
        self.edit_buffers[13] = character.size.clone().unwrap_or_default();
        self.edit_original_race_id = character.race_id;

        self.edit_race_index = self
            .races
            .iter()
            .position(|r| Some(r.id) == character.race_id)
            .unwrap_or(0);
        self.edit_race_state = ListState::default();
        let idx = self.edit_race_index;
        self.edit_race_state.select(Some(idx));

        self.edit_bg_index = if let Some(bg_id) = character.background_id {
            self.backgrounds
                .iter()
                .position(|b| b.id == bg_id)
                .unwrap_or(0)
        } else {
            0
        };
        self.edit_bg_state = ListState::default();
        let idx = self.edit_bg_index;
        self.edit_bg_state.select(Some(idx));

        // Authoritative fetch of classes for this character to ensure subclass info is accurate
        let rt = self.rt.clone();
        if let Ok(classes) = rt.block_on(self.client.get_character_classes(character.id)) {
            self.char_classes = classes
                .iter()
                .map(|ccr| CharacterClass {
                    id: 0,
                    character_id: character.id,
                    class_id: ccr.class_id,
                    level: ccr.level,
                    is_primary: ccr.is_primary,
                    subclass_id: ccr.subclass_id,
                })
                .collect();

            // Sync active_class_id and try to pre-load class detail if there's a subclass
            if let Some(primary) = classes.iter().find(|cc| cc.is_primary) {
                self.active_class_id = primary.class_id;
                let (name, source) = self
                    .classes
                    .iter()
                    .find(|cl| cl.id == primary.class_id)
                    .map(|cl| (cl.name.clone(), cl.source_slug.clone()))
                    .unwrap_or_else(|| ("".to_string(), "".to_string()));

                if !name.is_empty()
                    && let Ok(detail) = rt.block_on(self.client.get_class_detail(&name, &source))
                {
                    self.class_detail = Some(detail);
                }
            }
        }

        self.init_edit_level(character);

        // Initialize class picker index
        let current_class_id = self.active_class_id;
        self.edit_class_index = self
            .classes
            .iter()
            .position(|c| c.id == current_class_id)
            .unwrap_or(0);
        self.edit_class_state = ListState::default();
        let idx = self.edit_class_index;
        self.edit_class_state.select(Some(idx));

        // Initialize subclass picker index from fetched data
        let current_subclass_id = self.primary_char_class().and_then(|cc| cc.subclass_id);
        self.edit_subclass_index = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                d.subclasses
                    .iter()
                    .position(|swf| Some(swf.subclass.id) == current_subclass_id)
            })
            .unwrap_or(0);
        self.edit_subclass_state = ListState::default();
        let idx = self.edit_subclass_index;
        self.edit_subclass_state.select(Some(idx));

        self.multiclass_selected = 0;
        self.multiclass_section = crate::models::app_state::MulticlassSection::List;
        self.screen = Screen::EditCharacter;
        self.status_msg = "Editing character".to_string();
    }

    /// Fetch the class detail of every non-primary class (skipping failures).
    fn fetch_extra_class_details(
        &self,
        char_classes: &[CharacterClass],
    ) -> Vec<ClassDetailResponse> {
        let rt = self.rt.clone();
        let client = self.client.clone();
        char_classes
            .iter()
            .filter(|cc| !cc.is_primary)
            .filter_map(|cc| self.classes.iter().find(|cl| cl.id == cc.class_id))
            .filter_map(|cl| {
                rt.block_on(client.get_class_detail(&cl.name, &cl.source_slug))
                    .ok()
            })
            .collect()
    }

    pub fn load_character_sheet(&mut self, character_id: Uuid) {
        let rt = self.rt.clone();
        self.status_msg = "Loading character sheet...".into();

        // 1. Try to fetch from API
        match rt.block_on(self.client.get_character(character_id)) {
            Ok(c) => {
                // Find class source slug for detail fetch
                let first_class_id = c.class_id.unwrap_or(1);
                let (class_name, class_source) = self
                    .classes
                    .iter()
                    .find(|cl| cl.id == first_class_id)
                    .map(|cl| (cl.name.clone(), cl.source_slug.clone()))
                    .unwrap_or_else(|| ("Unknown".into(), "PHB".into()));

                // Fetch character classes from API (includes authoritative subclass data)
                let char_classes_result = rt.block_on(self.client.get_character_classes(c.id));

                // The sheet response carries the authoritative total level and
                // proficiency bonus; XP says nothing about the real level.
                let sheet_result = rt.block_on(self.client.get_character_sheet(c.id));
                let (total_level, proficiency_bonus) = match &sheet_result {
                    Ok(sheet) => (Some(sheet.total_level()), Some(sheet.proficiency_bonus)),
                    Err(_) => (None, None),
                };

                let level = total_level
                    .unwrap_or_else(|| crate::models::rules::level_from_xp(c.experience_pts));

                // Parallel fetch all related data
                let (
                    feats,
                    spells,
                    inventory,
                    slots,
                    hit_dice,
                    detail,
                    actions,
                    resources,
                    profs,
                    lineage,
                    spellcasting_slots,
                    masteries,
                    optional_features,
                ) = rt.block_on(async {
                    tokio::join!(
                        self.client.get_feats(c.id),
                        self.client.get_character_spells(c.id),
                        self.client.get_inventory(c.id),
                        self.client.get_spell_slots(c.id),
                        self.client.get_hit_dice(c.id),
                        self.client.get_class_detail(&class_name, &class_source),
                        self.client.get_character_actions(c.id),
                        self.client
                            .get_class_resources(&class_name, &class_source, level),
                        self.client.get_proficiencies(c.id),
                        self.client.get_character_race_lineage(c.id),
                        self.client.get_spellcasting_slots(c.id),
                        self.client.get_weapon_masteries(c.id),
                        self.client.get_character_optional_features(c.id),
                    )
                });

                // Build char_classes from API response (authoritative)
                let char_classes: Vec<CharacterClass> = char_classes_result
                    .as_ref()
                    .map(|ccs| {
                        ccs.iter()
                            .map(|ccr| CharacterClass {
                                id: 0,
                                character_id: c.id,
                                class_id: ccr.class_id,
                                level: ccr.level,
                                is_primary: ccr.is_primary,
                                subclass_id: ccr.subclass_id,
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                // Extract subclass_name from API response (primary class)
                let api_subclass_name: String = char_classes_result
                    .as_ref()
                    .ok()
                    .and_then(|ccs: &Vec<CharacterClassResponse>| {
                        ccs.iter().find(|cc| cc.is_primary)
                    })
                    .and_then(|cc| cc.subclass_name.clone())
                    .unwrap_or_default();

                // Class details for the non-primary classes (multiclass sections).
                let extra_class_details = self.fetch_extra_class_details(&char_classes);

                // Preserve existing cache's spell_sources, use API data for subclass
                let filename = format!("char_{}.json", character_id);
                let existing_cache = self.storage.load_cache::<FullCharacterCache>(&filename);

                let cache = FullCharacterCache {
                    character: c.clone(),
                    feats: feats.unwrap_or_default(),
                    spells: spells.unwrap_or_default(),
                    inventory: inventory.unwrap_or_default(),
                    spell_slots: slots.unwrap_or_default(),
                    hit_dice: hit_dice.unwrap_or_default(),
                    proficiencies: profs.unwrap_or_default(),
                    class_detail: detail.ok(),
                    actions: actions.ok(),
                    resources: resources.ok(),
                    spell_sources: existing_cache
                        .as_ref()
                        .map(|ec| ec.spell_sources.clone())
                        .unwrap_or_default(),
                    subclass_name: api_subclass_name,
                    char_classes: if !char_classes.is_empty() {
                        char_classes
                    } else {
                        vec![CharacterClass {
                            id: 0,
                            character_id: c.id,
                            class_id: c.class_id.unwrap_or(0),
                            level,
                            is_primary: true,
                            subclass_id: None,
                        }]
                    },
                    char_race_lineage: lineage.ok().flatten(),
                    total_level,
                    proficiency_bonus,
                    extra_class_details,
                    spellcasting: sheet_result.map(|s| s.spellcasting).unwrap_or_default(),
                    spellcasting_slots: spellcasting_slots.ok(),
                    weapon_masteries: masteries
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|m| m.get("mastery_name").and_then(|v| v.as_str()))
                        .map(str::to_string)
                        .collect(),
                    optional_features: optional_features.unwrap_or_default(),
                };

                // Save to local cache for offline use
                self.storage.save_cache(&filename, &cache);

                self.apply_character_data(cache);
                self.is_offline = false;
                self.status_msg = "Character sheet loaded.".into();
            }
            Err(e) => {
                // 2. Fallback to local cache
                let filename = format!("char_{}.json", character_id);
                if let Some(cache) = self.storage.load_cache::<FullCharacterCache>(&filename) {
                    self.apply_character_data(cache);
                    self.is_offline = true;
                    self.status_msg = "Loaded from local cache (Offline).".into();
                } else {
                    self.status_msg = format!("Failed to load character: {}", e);
                }
            }
        }
    }

    /// Internal helper to populate the App state with a character's data.
    fn apply_character_data(&mut self, cache: FullCharacterCache) {
        let c = cache.character;
        let first_class_id = c.class_id.unwrap_or(1);

        self.active_character = Some(c.clone());
        self.active_total_level = cache.total_level;
        self.active_proficiency_bonus = cache.proficiency_bonus;
        self.active_class_id = first_class_id;
        self.char_feats = cache.feats;
        self.char_spells = cache.spells;
        self.active_sheet_spellcasting = cache.spellcasting;
        self.char_spellcasting_slots = cache.spellcasting_slots;
        self.char_weapon_masteries = cache.weapon_masteries;
        self.char_inventory = cache.inventory;
        self.char_proficiencies = cache.proficiencies;
        self.char_actions = cache.actions;
        self.spent_uses = self.storage.load_spent_uses(c.id);
        self.char_resources = cache.resources;
        self.class_detail = cache.class_detail;

        // Character level needed early for class initialization
        let char_level = cache
            .total_level
            .unwrap_or_else(|| crate::models::rules::level_from_xp(c.experience_pts));

        // UI State — restore char_classes from cache if available
        self.char_classes = if !cache.char_classes.is_empty() {
            cache.char_classes
        } else {
            vec![crate::models::character::CharacterClass {
                id: 0,
                character_id: c.id,
                class_id: c.class_id.unwrap_or(0),
                level: char_level,
                is_primary: true,
                subclass_id: None,
            }]
        };

        // Names
        self.char_race_name = self
            .races
            .iter()
            .find(|r| Some(r.id) == c.race_id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "Unknown".into());

        // Active species lineage: prefer the 2024 lineage record, fall back to the
        // legacy 2014 subrace table.
        self.char_race_lineage = cache.char_race_lineage;
        self.char_subrace_name = if let Some(lin) = &self.char_race_lineage {
            lin.lineage_name.clone()
        } else {
            c.subrace_id
                .and_then(|sid| self.subraces.iter().find(|sr| sr.id == sid))
                .map(|sr| sr.name.clone())
                .unwrap_or_default()
        };

        let active_class = self.classes.iter().find(|cl| cl.id == first_class_id);
        self.char_class_name = active_class
            .map(|cl| cl.name.clone())
            .unwrap_or_else(|| "Unknown".into());
        self.char_caster_progression = active_class
            .and_then(|cl| cl.caster_progression.clone())
            .unwrap_or_default();

        self.char_bg_name = self
            .backgrounds
            .iter()
            .find(|b| Some(b.id) == c.background_id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| "None".into());

        // Skills
        let mut skills = Vec::new();
        if let Some(bg) = self
            .backgrounds
            .iter()
            .find(|b| Some(b.id) == c.background_id)
            && let Some(prof) = &bg.skill_proficiencies
        {
            for entry in prof {
                if let Some(s) = entry.as_str() {
                    skills.push(s.to_lowercase());
                } else if let Some(obj) = entry.as_object() {
                    for (key, val) in obj {
                        if val.as_bool().unwrap_or(false) {
                            skills.push(key.to_lowercase());
                        }
                    }
                }
            }
        }
        // Notes-based skills
        if let Some(ref notes) = c.notes
            && let Some(start) = notes.find("[SKILLS:")
        {
            let after = &notes[start + 8..];
            if let Some(end) = after.find(']') {
                for s in after[..end].split(',') {
                    let trimmed = s.trim().to_lowercase();
                    if !trimmed.is_empty() && !skills.contains(&trimmed) {
                        skills.push(trimmed);
                    }
                }
            }
        }
        // Load skills from character_proficiencies (primary source of truth)
        // Merge with those from notes as a fallback for old data.
        for prof in &self.char_proficiencies {
            if prof.category == "skill" {
                let key = prof.name.to_lowercase();
                if !skills.iter().any(|s| s.to_lowercase() == key) {
                    skills.push(prof.name.clone());
                }
            }
        }
        self.char_chosen_skills = skills;

        // Expertise
        self.char_expertise_skills = self
            .char_feats
            .iter()
            .filter(|cf| {
                self.all_feats
                    .iter()
                    .find(|f| f.id == cf.feat_id)
                    .map(|f| f.name.to_lowercase().contains("expertise"))
                    .unwrap_or(false)
            })
            .filter_map(|cf| cf.chosen_ability.as_ref())
            .flat_map(|s| s.split(',').map(|p| p.trim().to_lowercase().to_string()))
            .filter(|s| !s.is_empty())
            .collect();

        // Primary class entry: drives the subclass name and the legacy single-class lists.
        let primary = self
            .char_classes
            .iter()
            .find(|cc| cc.is_primary)
            .or(self.char_classes.first())
            .cloned();
        let primary_level = primary.as_ref().map(|cc| cc.level).unwrap_or(char_level);

        // Subclass — get subclass_id from the primary char_classes entry, then look up by ID
        let subclass_id = primary.as_ref().and_then(|cc| cc.subclass_id);
        self.char_subclass_name = if let Some(sid) = subclass_id {
            self.class_detail
                .as_ref()
                .and_then(|d| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                .map(|swf| swf.subclass.name.clone())
                .unwrap_or_default()
        } else {
            cache.subclass_name.clone()
        };

        // Features & Traits (primary class, filtered by the primary class's own level)
        self.char_class_features = self
            .class_detail
            .as_ref()
            .map(|d| {
                d.features
                    .iter()
                    .filter(|f| f.level <= primary_level && !f.is_subclass_gate)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        // Subclass features — match by subclass_id, not name
        self.char_subclass_features = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                subclass_id
                    .and_then(|sid| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                    .map(|swf| {
                        swf.features
                            .iter()
                            .filter(|f| f.level <= primary_level)
                            .cloned()
                            .collect()
                    })
            })
            .unwrap_or_default();

        // Per-class sections for every class the character has.
        self.char_class_sections = build_class_sections(
            &self.char_classes,
            self.class_detail.as_ref(),
            &cache.extra_class_details,
        );
        self.add_options_to_class_sections(&cache.optional_features);

        self.char_race_traits =
            if let Some(race) = self.races.iter().find(|r| Some(r.id) == c.race_id) {
                let mut traits = Vec::new();
                if let Some(entries) = &race.entries {
                    for entry in entries {
                        if let Some(obj) = entry.as_object() {
                            let name = obj
                                .get("name")
                                .and_then(|v| v.as_str())
                                .map(crate::utils::clean_5etools_markup)
                                .unwrap_or_default();
                            // Recursively flatten so nested sections and lists are
                            // kept, and strip 5e-tools tags from every string.
                            let desc = obj
                                .get("entries")
                                .map(crate::utils::clean_entry_to_lines)
                                .map(|lines| lines.join("\n"))
                                .unwrap_or_default();
                            if !name.is_empty() {
                                traits.push((name, desc));
                            }
                        } else if let Some(s) = entry.as_str() {
                            let cleaned = crate::utils::clean_5etools_markup(s);
                            if !cleaned.is_empty() {
                                traits.push((cleaned, String::new()));
                            }
                        }
                    }
                }
                traits
            } else {
                Vec::new()
            };

        // Spell slots from API class definition
        self.char_spell_slots = self
            .class_detail
            .as_ref()
            .and_then(|d| d.class.spell_slots.as_ref())
            .map(|rows| {
                rows.iter()
                    .map(|row| row.iter().map(|&v| v as u8).collect())
                    .collect()
            })
            .unwrap_or_default();

        // Spell sources
        self.spell_sources = cache.spell_sources.into_iter().collect();

        // Resources
        self.spell_slots_used = [0; 9];
        for slot in cache.spell_slots {
            if slot.slot_level >= 1 && slot.slot_level <= 9 {
                self.spell_slots_used[(slot.slot_level - 1) as usize] = slot.expended as u8;
            }
        }

        self.hit_dice_used = [0; 4];
        self.hit_die_selected = 0;
        for hd in cache.hit_dice {
            if let Some(i) = crate::app::hit_die_index(hd.die_size) {
                self.hit_dice_used[i] = hd.expended as u8;
            }
        }

        self.death_saves_success = c.death_saves_successes as u8;
        self.death_saves_fail = c.death_saves_failures as u8;

        // Mark spells dirty so sync runs on next render
        self.spells_dirty = true;

        // Merge derived actions into the stored char_actions
        let derived = self.derive_actions();
        if let Some(ref mut actions) = self.char_actions {
            for la in derived {
                // If it's a limited use action, merge into limited_use
                if la.max_uses.is_some() {
                    if !actions.limited_use.iter().any(|a| a.name == la.name) {
                        actions.limited_use.push(la.clone());
                    } else {
                        // Update max_uses in case level changed
                        if let Some(existing) =
                            actions.limited_use.iter_mut().find(|a| a.name == la.name)
                        {
                            existing.max_uses = la.max_uses;
                        }
                    }
                }
                // Also merge into 'all' if not present
                if !actions.all.iter().any(|a| a.name == la.name) {
                    actions.all.push(la.clone());
                } else {
                    if let Some(existing) = actions.all.iter_mut().find(|a| a.name == la.name) {
                        existing.max_uses = la.max_uses;
                    }
                }
                // Merge into 'attack' if it has hit_bonus/damage and not present
                if (la.hit_bonus.is_some() || la.damage.is_some())
                    && !actions.attack.iter().any(|a| a.name == la.name)
                {
                    actions.attack.push(la);
                }
            }
        } else {
            // If no char_actions from API, create it from derived
            let mut actions = crate::models::actions::CharacterActionsResponse {
                all: Vec::new(),
                attack: Vec::new(),
                action: Vec::new(),
                bonus_action: Vec::new(),
                reaction: Vec::new(),
                other: Vec::new(),
                limited_use: Vec::new(),
            };
            for la in derived {
                actions.all.push(la.clone());
                if la.max_uses.is_some() {
                    actions.limited_use.push(la.clone());
                }
                if la.hit_bonus.is_some() || la.damage.is_some() {
                    actions.attack.push(la);
                }
            }
            self.char_actions = Some(actions);
        }

        // Check if the character is missing a subclass despite meeting the level requirement
        let subclass_gate = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                d.features
                    .iter()
                    .find(|f| f.is_subclass_gate)
                    .map(|f| f.level)
            })
            .unwrap_or(3);

        let has_subclass = self
            .primary_char_class()
            .and_then(|cc| cc.subclass_id)
            .is_some();

        // The level of this class decides, not the total of a multiclass.
        let primary_level = self.primary_char_class().map_or(char_level, |cc| cc.level);

        if primary_level >= subclass_gate && !has_subclass {
            let class_name = self.char_class_name.clone();
            self.level_up_queue
                .push(crate::app::LevelUpPrompt::SubclassChoice {
                    class_id: first_class_id,
                    class_name,
                });
        }

        self.screen = Screen::CharacterSheet;
        self.sheet_tab = SheetTab::CoreStats;
        self.sheet_tab_index = 0;
        self.sidebar_focused = true;
        self.content_scroll = 0;
    }

    /// Save the current in-memory char_subclass_name, spell_sources, and char_classes to the local cache.
    pub fn persist_subclass_to_cache(&mut self) {
        if let Some(character) = &self.active_character {
            let filename = format!("char_{}.json", character.id);
            if let Some(mut cache) = self.storage.load_cache::<FullCharacterCache>(&filename) {
                cache.subclass_name = self.char_subclass_name.clone();
                cache.spell_sources = self
                    .spell_sources
                    .iter()
                    .map(|(id, src)| (*id, src.clone()))
                    .collect();
                cache.char_classes = self.char_classes.clone();
                self.storage.save_cache(&filename, &cache);
            }
        }
    }

    /// Re-calculate char_subclass_features from current state (used after subclass selection).
    pub fn refresh_subclass_features(&mut self) {
        let primary = self
            .char_classes
            .iter()
            .find(|cc| cc.is_primary)
            .or(self.char_classes.first())
            .cloned();
        let subclass_id = primary.as_ref().and_then(|cc| cc.subclass_id);
        let char_level = primary
            .as_ref()
            .map(|cc| cc.level)
            .unwrap_or_else(|| self.active_total_level.unwrap_or(1));

        self.char_subclass_name = if let Some(sid) = subclass_id {
            self.class_detail
                .as_ref()
                .and_then(|d| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                .map(|swf| swf.subclass.name.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };

        self.char_subclass_features = self
            .class_detail
            .as_ref()
            .and_then(|d| {
                subclass_id
                    .and_then(|sid| d.subclasses.iter().find(|swf| swf.subclass.id == sid))
                    .map(|swf| {
                        swf.features
                            .iter()
                            .filter(|f| f.level <= char_level)
                            .cloned()
                            .collect()
                    })
            })
            .unwrap_or_default();

        // Keep the primary section (always first) in step with the new subclass.
        if let Some(sec) = self.char_class_sections.first_mut()
            && sec.class_name == self.char_class_name
        {
            sec.subclass_name = self.char_subclass_name.clone();
            sec.subclass_features = self.char_subclass_features.clone();
        }

        // Mark spells dirty since subclass changed (may affect always-prepared spells)
        self.spells_dirty = true;
    }

    pub fn save_notes(&mut self) {
        let (character_id, final_notes) = {
            let c = match &self.active_character {
                Some(c) => c,
                None => return,
            };

            let existing_notes = c.notes.as_deref().unwrap_or("");
            let skills_tag = if let Some(start) = existing_notes.find("[SKILLS:") {
                let end = existing_notes[start..]
                    .find(']')
                    .map(|e| start + e + 1)
                    .unwrap_or(existing_notes.len());
                Some(existing_notes[start..end].to_string())
            } else {
                None
            };

            let notes = if let Some(tag) = skills_tag {
                if self.notes_buffer.trim().is_empty() {
                    tag
                } else {
                    format!("{}\n{}", self.notes_buffer, tag)
                }
            } else {
                self.notes_buffer.clone()
            };

            (c.id, notes)
        };

        // Update local state immediately for responsiveness
        if let Some(active) = self.active_character.as_mut() {
            active.notes = Some(final_notes.clone());
        }

        let Some(character_ref) = self.active_character.as_ref() else {
            self.status_msg = "No active character to save notes".into();
            return;
        };
        let update = crate::models::character::UpdateCharacterRequest {
            notes: Some(final_notes),
            ..crate::models::character::UpdateCharacterRequest::from_character(character_ref)
        };

        let rt = self.rt.clone();
        match rt.block_on(self.client.update_character(character_id, &update)) {
            Ok(updated) => {
                self.active_character = Some(updated.clone());
                // Cache updated version
                let filename = format!("char_{}.json", character_id);
                if let Some(mut cache) = self.storage.load_cache::<FullCharacterCache>(&filename) {
                    cache.character = updated;
                    self.storage.save_cache(&filename, &cache);
                }
                self.status_msg = "Notes saved.".into();
            }
            Err(e) => {
                self.status_msg = format!("Offline: Saved notes locally. (Error: {e})");
                // In offline mode, we still save to disk
                let filename = format!("char_{}.json", character_id);
                if let Some(mut cache) = self.storage.load_cache::<FullCharacterCache>(&filename)
                    && let Some(active) = &self.active_character
                {
                    cache.character = active.clone();
                    self.storage.save_cache(&filename, &cache);
                }
            }
        }
    }

    /// Fetch and refresh the progression manifest from the backend if a draft or character is active,
    /// or fall back to stateless `POST /progression/preview` in Create mode.
    /// The character whose progression manifest the builder should fetch.
    /// Create mode only trusts the draft id: `active_character` is the sheet
    /// the user last viewed, which belongs to someone else.
    pub(crate) fn manifest_character_id(&self) -> Option<Uuid> {
        match &self.builder.mode {
            BuilderMode::Edit { character_id, .. } => Some(*character_id),
            BuilderMode::Create => self.builder.draft_id,
        }
    }

    pub fn refresh_progression_manifest(&mut self) {
        // Edit mode: preview the live class/level list, then keep every point
        // the character already had completed (see `merge_edit_preview`).
        if let BuilderMode::Edit { baseline, .. } = &self.builder.mode {
            let completed = baseline.completed_points.clone();
            let req = crate::models::character::ProgressionPreviewRequest {
                classes: self
                    .builder
                    .multiclass_entries
                    .iter()
                    .map(|e| crate::models::character::ClassLevelInput {
                        class_name: e.class_name.clone(),
                        source_slug: e.source_slug.clone(),
                        level: e.level,
                        subclass_short_name: e.subclass_short_name.clone(),
                    })
                    .collect(),
            };
            let rt = self.rt.clone();
            let client = self.client.clone();
            match rt.block_on(client.preview_progression(&req)) {
                Ok(preview) => {
                    let (class_name, class_source) = self
                        .builder
                        .multiclass_entries
                        .first()
                        .map(|e| (e.class_name.clone(), e.source_slug.clone()))
                        .unwrap_or_default();
                    let character_id = match &self.builder.mode {
                        BuilderMode::Edit { character_id, .. } => *character_id,
                        BuilderMode::Create => Uuid::nil(),
                    };
                    self.builder.progression_manifest = Some(ProgressionManifest {
                        character_id,
                        total_level: preview.total_level,
                        class_name,
                        class_source,
                        decision_points: merge_edit_preview(preview.decision_points, &completed),
                    });
                }
                Err(e) => {
                    tracing::warn!("Could not preview edit progression manifest: {}", e);
                }
            }
            return;
        }

        let char_id = self.manifest_character_id();

        if let Some(id) = char_id {
            let rt = self.rt.clone();
            let client = self.client.clone();
            // Always overwrite: the manifest must reflect the *current* class+level
            // combination, not a stale snapshot from a prior class selection.
            match rt.block_on(client.get_progression_manifest(id)) {
                Ok(manifest) => {
                    self.builder.progression_manifest = Some(manifest);
                }
                Err(e) => {
                    // Don't clobber a good existing manifest on a transient failure;
                    // just log and let the tree continue with synthetic slots.
                    tracing::warn!("Could not fetch progression manifest: {}", e);
                }
            }
            return;
        }

        if !self.builder.multiclass_entries.is_empty() {
            let first = &self.builder.multiclass_entries[0];
            let req = crate::models::character::ProgressionPreviewRequest {
                classes: self
                    .builder
                    .multiclass_entries
                    .iter()
                    .map(|e| crate::models::character::ClassLevelInput {
                        class_name: e.class_name.clone(),
                        source_slug: e.source_slug.clone(),
                        level: e.level,
                        subclass_short_name: e.subclass_short_name.clone(),
                    })
                    .collect(),
            };
            let rt = self.rt.clone();
            let client = self.client.clone();
            match rt.block_on(client.preview_progression(&req)) {
                Ok(preview) => {
                    self.builder.progression_manifest = Some(crate::models::ProgressionManifest {
                        character_id: uuid::Uuid::nil(),
                        total_level: preview.total_level,
                        class_name: first.class_name.clone(),
                        class_source: first.source_slug.clone(),
                        decision_points: preview.decision_points,
                    });
                }
                Err(e) => {
                    tracing::warn!("Could not preview multiclass progression manifest: {}", e);
                }
            }
            return;
        }

        if let Some(class_id) = self.builder.class_id
            && let Some(cls) = self.classes.iter().find(|c| c.id == class_id)
        {
            let subclass_short_name = self.builder.subclass_id.and_then(|sc_id| {
                self.class_detail
                    .as_ref()
                    .and_then(|d| d.subclasses.iter().find(|s| s.subclass.id == sc_id))
                    .map(|s| s.subclass.short_name.clone())
            });
            let req = crate::models::character::ProgressionPreviewRequest {
                classes: vec![crate::models::character::ClassLevelInput {
                    class_name: cls.name.clone(),
                    source_slug: cls.source_slug.clone(),
                    level: self.builder.level,
                    subclass_short_name,
                }],
            };
            let rt = self.rt.clone();
            let client = self.client.clone();
            match rt.block_on(client.preview_progression(&req)) {
                Ok(preview) => {
                    self.builder.progression_manifest = Some(crate::models::ProgressionManifest {
                        character_id: uuid::Uuid::nil(),
                        total_level: preview.total_level,
                        class_name: cls.name.clone(),
                        class_source: cls.source_slug.clone(),
                        decision_points: preview.decision_points,
                    });
                }
                Err(e) => {
                    tracing::warn!("Could not preview progression manifest: {}", e);
                }
            }
        }
    }
}

/// Build the Features & Traits sections: the primary class first, then the
/// other classes in `char_classes` order. Each class is filtered to its own
/// level. A class whose detail is unavailable gets no section.
pub fn build_class_sections(
    char_classes: &[CharacterClass],
    primary: Option<&ClassDetailResponse>,
    extras: &[ClassDetailResponse],
) -> Vec<ClassFeatureSection> {
    if char_classes.is_empty() {
        return Vec::new();
    }
    let primary_idx = char_classes
        .iter()
        .position(|cc| cc.is_primary)
        .unwrap_or(0);
    let order =
        std::iter::once(primary_idx).chain((0..char_classes.len()).filter(|i| *i != primary_idx));
    order
        .filter_map(|i| {
            let cc = &char_classes[i];
            let detail = if i == primary_idx {
                primary
            } else {
                extras.iter().find(|d| d.class.id == cc.class_id)
            }?;
            Some(section_for_class(cc, detail))
        })
        .collect()
}

fn section_for_class(cc: &CharacterClass, detail: &ClassDetailResponse) -> ClassFeatureSection {
    let mut features: Vec<ClassFeature> = detail
        .features
        .iter()
        .filter(|f| !f.is_subclass_gate && f.level <= cc.level)
        .cloned()
        .collect();
    features.sort_by_key(|f| f.level);

    let (subclass_name, subclass_features) = match cc
        .subclass_id
        .and_then(|sid| detail.subclasses.iter().find(|swf| swf.subclass.id == sid))
    {
        Some(swf) => {
            let mut sf: Vec<SubclassFeature> = swf
                .features
                .iter()
                .filter(|f| f.level <= cc.level)
                .cloned()
                .collect();
            sf.sort_by_key(|f| f.level);
            (swf.subclass.name.clone(), sf)
        }
        None => (String::new(), Vec::new()),
    };

    ClassFeatureSection {
        class_name: detail.class.name.clone(),
        class_level: cc.level,
        subclass_name,
        features,
        subclass_features,
    }
}

#[cfg(test)]
mod edit_hydrate_tests {
    use super::*;
    use crate::models::app_state::CharacterCreationStep;
    use crate::models::character::{DecisionPointChoice, DecisionStatus};

    fn dp(level: i32, choice: &str, status: DecisionStatus, grant: Option<&str>) -> DecisionPoint {
        DecisionPoint {
            name: String::new(),
            level,
            choice_type: choice.into(),
            required_count: 1,
            current_choices: Vec::new(),
            status,
            grant_key: grant.map(str::to_string),
            class_name: Some("Wizard".into()),
            source_slug: Some("XPHB".into()),
            subclass_short_name: None,
            options: None,
        }
    }

    fn class_resp(id: i32, name: &str, level: i32, primary: bool) -> CharacterClassResponse {
        CharacterClassResponse {
            class_id: id,
            class_name: name.into(),
            class_source: "XPHB".into(),
            level,
            is_primary: primary,
            subclass_id: None,
            subclass_name: None,
            subclass_short_name: None,
            subclass_source: None,
        }
    }

    #[test]
    fn choice_value_maps_proficiency_grants_to_canonical_skill_names() {
        let choice = |id: &str, description: &str| DecisionPointChoice {
            id: id.into(),
            description: description.into(),
        };
        assert_eq!(
            choice_value(&choice("proficiency:7", "skill: investigation (expertise)")),
            "Investigation"
        );
        assert_eq!(
            choice_value(&choice("proficiency:3", "skill: arcana (proficiency)")),
            "Arcana"
        );
        // Non-proficiency choices pass through untouched.
        assert_eq!(
            choice_value(&choice("inv", "Investigation")),
            "Investigation"
        );
        assert_eq!(choice_value(&choice("lang:elvish", "Elvish")), "Elvish");
        assert_eq!(
            choice_value(&choice("int", "+2 Intelligence")),
            "+2 Intelligence"
        );
    }

    #[test]
    fn hydrate_converts_backend_proficiency_expertise_to_plain_skill() {
        crate::test_env::ensure();
        let character = Character {
            name: "Biru".into(),
            ..Default::default()
        };
        let classes = vec![class_resp(28, "Wizard", 2, true)];
        let mut expertise_dp = dp(
            2,
            "expertise",
            DecisionStatus::Complete,
            Some("28:2:expertise"),
        );
        expertise_dp.current_choices = vec![DecisionPointChoice {
            id: "proficiency:7".into(),
            description: "skill: investigation (expertise)".into(),
        }];
        let manifest = ProgressionManifest {
            character_id: character.id,
            total_level: 2,
            class_name: "Wizard".into(),
            class_source: "XPHB".into(),
            decision_points: vec![expertise_dp],
        };
        let proficiencies = vec![CharacterProficiency {
            id: 7,
            character_id: character.id,
            category: "skill".into(),
            name: "investigation".into(),
            proficiency_type: "expertise".into(),
            source: Some("class".into()),
        }];
        let fetch = EditFetch {
            character: &character,
            classes: &classes,
            unlock_levels: &[3],
            proficiencies: &proficiencies,
            masteries: &[],
            spells: &[],
            manifest: &manifest,
            primary_skill_slots: 0,
        };
        let b = hydrate_edit_builder(&fetch);
        assert_eq!(
            b.grant_choices.get("28:2:expertise"),
            Some(&vec!["Investigation".to_string()])
        );
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(crate::client::ApiClient::new(), rt.handle().clone());
        app.builder = b;
        assert_eq!(
            crate::ui::builder::step_class::expertise_proficiency_gap(&app),
            None
        );
    }

    #[test]
    fn hydrate_builds_entries_abilities_and_grants_from_fixture() {
        let character = Character {
            name: "Biru".into(),
            background_id: Some(136),
            race_id: Some(40),
            subrace_id: Some(15),
            strength: 9,
            dexterity: 16,
            constitution: 19,
            intelligence: 20,
            wisdom: 14,
            charisma: 16,
            languages: Some(vec!["Common".into(), "Draconic".into()]),
            ..Default::default()
        };
        // Tactician listed first but not primary: primary must come first.
        let classes = vec![
            class_resp(24, "Tactician", 3, false),
            class_resp(28, "Wizard", 5, true),
        ];
        let mut skill_dp = dp(
            2,
            "expertise",
            DecisionStatus::Complete,
            Some("28:2:expertise"),
        );
        skill_dp.current_choices = vec![DecisionPointChoice {
            id: "inv".into(),
            description: "Investigation".into(),
        }];
        let mut asi_dp = dp(4, "asi", DecisionStatus::Complete, None);
        asi_dp.current_choices = vec![DecisionPointChoice {
            id: "int".into(),
            description: "+2 Intelligence".into(),
        }];
        let manifest = ProgressionManifest {
            character_id: character.id,
            total_level: 8,
            class_name: "Wizard".into(),
            class_source: "XPHB".into(),
            decision_points: vec![
                skill_dp,
                asi_dp,
                dp(5, "asi", DecisionStatus::Pending, None),
            ],
        };
        let masteries = vec![serde_json::json!({"mastery_name": "Dagger", "source_level": 1})];
        let spells = vec![CharacterSpell {
            character_id: character.id,
            spell_id: 133,
            is_prepared: true,
            ..Default::default()
        }];
        let fetch = EditFetch {
            character: &character,
            classes: &classes,
            unlock_levels: &[3, 3],
            proficiencies: &[],
            masteries: &masteries,
            spells: &spells,
            manifest: &manifest,
            primary_skill_slots: 0,
        };
        let b = hydrate_edit_builder(&fetch);

        assert!(b.is_edit_mode());
        assert_eq!(b.multiclass_entries.len(), 2);
        assert_eq!(b.multiclass_entries[0].class_name, "Wizard");
        assert_eq!(b.multiclass_entries[1].class_name, "Tactician");
        assert_eq!(b.active_multiclass_index, 0);
        assert_eq!(b.class_id, Some(28));
        assert_eq!(b.level, 5);
        assert_eq!(b.total_builder_level(), 8);
        assert_eq!(b.bg_id, Some(136));
        assert_eq!(b.race_id, Some(40));
        assert_eq!(b.subrace_id, Some(15));
        assert_eq!(b.abilities, [9, 16, 19, 20, 14, 16]);
        assert_eq!(b.ability_scores, b.abilities);
        assert_eq!(b.bg_ability_bonuses, [0; 6]);
        assert_eq!(b.name.value(), "Biru");
        assert_eq!(b.chosen_languages, vec!["Common", "Draconic"]);
        assert_eq!(b.weapon_mastery_choices, vec!["Dagger"]);
        assert_eq!(b.known_spells, vec![133]);
        assert_eq!(
            b.grant_choices.get("28:2:expertise"),
            Some(&vec!["Investigation".to_string()])
        );
        assert_eq!(b.expertise_choice.as_deref(), Some("Investigation"));
        assert_eq!(
            b.asi_choices.get(&4).map(String::as_str),
            Some("+2 Intelligence")
        );
        assert!(!b.asi_choices.contains_key(&5));
        assert_eq!(b.step, CharacterCreationStep::Class);

        let BuilderMode::Edit {
            character_id,
            baseline,
        } = &b.mode
        else {
            panic!("expected Edit mode");
        };
        assert_eq!(*character_id, character.id);
        assert_eq!(baseline.classes, b.multiclass_entries);
        assert_eq!(baseline.completed_points.len(), 2);
        assert_eq!(baseline.level, 5);
        assert_eq!(baseline.class_id, Some(28));
    }

    #[test]
    fn merge_keeps_completed_points_and_leaves_new_levels_pending() {
        let mut done = dp(4, "asi", DecisionStatus::Complete, None);
        done.current_choices = vec![DecisionPointChoice {
            id: "int".into(),
            description: "+2 Intelligence".into(),
        }];
        let preview = vec![
            dp(2, "expertise", DecisionStatus::Pending, Some("g2")),
            dp(4, "asi", DecisionStatus::Pending, None),
            dp(6, "asi", DecisionStatus::Pending, None),
        ];
        let merged = merge_edit_preview(preview, &[done.clone()]);
        assert_eq!(merged.len(), 3);
        // Level 2 is not in the baseline: stays pending from the preview.
        assert_eq!(merged[0].status, DecisionStatus::Pending);
        // Level 4 ASI was completed: stays complete with its choice.
        assert_eq!(merged[1], done);
        // New higher-level slot is pending.
        assert_eq!(merged[2].status, DecisionStatus::Pending);
        assert_eq!(merged[2].level, 6);
    }
}

#[cfg(test)]
mod skill_recovery_tests {
    use super::*;
    use crate::app::submission::tests_support::prof;

    #[test]
    fn skill_slot_recovery_keeps_order_skips_claimed_and_caps_at_slots() {
        let profs = vec![
            prof("skill", "investigation", "expertise", Some("class")),
            prof("skill", "insight", "proficiency", Some("background")),
            prof("skill", "religion", "proficiency", Some("class")),
            prof("skill", "medicine", "proficiency", Some("class")),
        ];
        let got = recover_skill_slot_picks(&profs, &["Medicine".to_string()], 2);
        assert_eq!(
            got,
            vec!["Investigation".to_string(), "Religion".to_string()]
        );
    }

    #[test]
    fn expertise_recovery_respects_scholar_list_and_claims() {
        let profs = vec![
            prof("skill", "investigation", "expertise", Some("class")),
            prof("skill", "stealth", "expertise", Some("class")),
            prof("skill", "history", "expertise", Some("class")),
        ];
        let got = recover_expertise_picks(&profs, &["History".to_string()], 1, true);
        assert_eq!(got, vec!["Investigation".to_string()]);
        // Stealth is not on the Scholar list, so it is never recovered as Scholar.
        let got = recover_expertise_picks(&profs, &[], 3, true);
        assert!(!got.contains(&"Stealth".to_string()), "{got:?}");
    }

    #[test]
    fn recovered_skill_names_use_standard_display_casing() {
        // Regression: only the first letter was capitalised, so the picker's exact
        // match against "Sleight of Hand" / "Animal Handling" never hit.
        let profs = vec![
            prof("skill", "sleight of hand", "proficiency", Some("class")),
            prof("skill", "animal handling", "proficiency", Some("class")),
        ];
        let got = recover_skill_slot_picks(&profs, &[], 2);
        assert_eq!(
            got,
            vec!["Sleight of Hand".to_string(), "Animal Handling".to_string()]
        );
    }

    #[test]
    fn recovered_expertise_names_use_standard_display_casing() {
        let profs = vec![prof("skill", "sleight of hand", "expertise", Some("class"))];
        let got = recover_expertise_picks(&profs, &[], 1, false);
        assert_eq!(got, vec!["Sleight of Hand".to_string()]);
    }
}

#[cfg(test)]
mod manifest_id_tests {
    use super::*;
    use crate::models::app_state::BuilderMode;

    fn test_app() -> App {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        App::new(crate::client::ApiClient::new(), rt.handle().clone())
    }

    #[test]
    fn create_mode_never_uses_last_viewed_character_for_manifest() {
        crate::test_env::ensure();
        let _lock = crate::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut app = test_app();
        let viewed = Character {
            id: Uuid::new_v4(),
            name: "Viewed".into(),
            ..Default::default()
        };
        app.active_character = Some(viewed.clone());
        app.builder.mode = BuilderMode::Create;
        app.builder.draft_id = None;

        assert_ne!(app.manifest_character_id(), Some(viewed.id));
        assert_eq!(app.manifest_character_id(), None);

        app.refresh_progression_manifest();
        assert!(
            app.builder
                .progression_manifest
                .as_ref()
                .is_none_or(|m| m.character_id != viewed.id),
            "a new character must not receive another character's manifest"
        );
    }
}

#[cfg(test)]
mod class_sections_tests {
    use super::*;
    use crate::models::compendium::{Class, Subclass, SubclassWithFeatures};

    fn class(id: i32, name: &str) -> Class {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": name,
            "source_slug": "PHB",
            "hit_die": 6,
            "skill_choices": null,
            "starting_equipment": null,
        }))
        .unwrap()
    }

    fn feat(name: &str, level: i32, gate: bool) -> ClassFeature {
        ClassFeature {
            id: 0,
            name: name.into(),
            source_slug: "PHB".into(),
            class_name: String::new(),
            level,
            entries: None,
            is_subclass_gate: gate,
        }
    }

    fn sub_feat(name: &str, level: i32) -> SubclassFeature {
        SubclassFeature {
            id: 0,
            name: name.into(),
            source_slug: "PHB".into(),
            subclass_short_name: String::new(),
            subclass_source: "PHB".into(),
            class_name: String::new(),
            level,
            header: None,
            entries: None,
        }
    }

    fn subclass(id: i32, name: &str, features: Vec<SubclassFeature>) -> SubclassWithFeatures {
        SubclassWithFeatures {
            subclass: Subclass {
                id,
                name: name.into(),
                short_name: name.into(),
                source_slug: "PHB".into(),
                class_name: String::new(),
                class_source: "PHB".into(),
                unlock_level: 3,
                fluff_text: None,
                fluff_image_url: None,
                additional_spells: None,
            },
            features,
        }
    }

    fn wizard_detail() -> ClassDetailResponse {
        ClassDetailResponse {
            class: class(1, "Wizard"),
            features: vec![
                feat("Spellcasting", 1, false),
                feat("Ritual Adept", 1, false),
                feat("Scholar", 2, false),
                feat("Memorize Spell", 5, false),
                feat("Empowered Evocation", 10, false),
                feat("Evocation Gate", 3, true),
            ],
            subclasses: vec![subclass(
                100,
                "Evoker",
                vec![
                    sub_feat("Evocation Savant", 3),
                    sub_feat("Potent Cantrip", 6),
                    sub_feat("Sculpt Spells", 10),
                ],
            )],
        }
    }

    fn tactician_detail() -> ClassDetailResponse {
        ClassDetailResponse {
            class: class(2, "Tactician"),
            features: vec![
                feat("Tactical Mind", 1, false),
                feat("Maneuver", 2, false),
                feat("Tactical Shift", 3, false),
                feat("Tactical Master", 9, false),
            ],
            subclasses: vec![subclass(200, "Scholar", vec![sub_feat("Study", 3)])],
        }
    }

    fn cc(class_id: i32, level: i32, is_primary: bool, subclass_id: Option<i32>) -> CharacterClass {
        CharacterClass {
            id: 0,
            character_id: Uuid::nil(),
            class_id,
            level,
            is_primary,
            subclass_id,
        }
    }

    #[test]
    fn sections_filter_each_class_by_its_own_level_primary_first() {
        let classes = vec![cc(1, 5, true, Some(100)), cc(2, 5, false, Some(200))];
        let secs = build_class_sections(&classes, Some(&wizard_detail()), &[tactician_detail()]);

        assert_eq!(secs.len(), 2);
        let wiz = &secs[0];
        let tac = &secs[1];
        assert_eq!(wiz.class_name, "Wizard");
        assert_eq!(wiz.class_level, 5);
        assert_eq!(wiz.subclass_name, "Evoker");
        assert!(wiz.features.iter().all(|f| f.name != "Empowered Evocation"));
        assert!(wiz.features.iter().any(|f| f.name == "Memorize Spell"));
        assert!(wiz.features.iter().all(|f| f.name != "Evocation Gate"));
        assert!(
            wiz.subclass_features
                .iter()
                .any(|f| f.name == "Evocation Savant")
        );
        assert!(
            wiz.subclass_features
                .iter()
                .all(|f| f.name != "Potent Cantrip")
        );
        assert!(
            wiz.subclass_features
                .iter()
                .all(|f| f.name != "Sculpt Spells")
        );

        assert_eq!(tac.class_name, "Tactician");
        assert_eq!(tac.class_level, 5);
        assert_eq!(tac.subclass_name, "Scholar");
        assert_eq!(tac.features.len(), 3);
        assert_eq!(tac.subclass_features.len(), 1);
        assert!(tac.features.iter().all(|f| f.name != "Tactical Master"));
    }

    #[test]
    fn primary_section_comes_first_even_when_listed_later() {
        let classes = vec![cc(2, 5, false, None), cc(1, 5, true, Some(100))];
        let secs = build_class_sections(&classes, Some(&wizard_detail()), &[tactician_detail()]);
        assert_eq!(secs[0].class_name, "Wizard");
        assert_eq!(secs[1].class_name, "Tactician");
    }

    #[test]
    fn class_without_detail_gets_no_section() {
        let classes = vec![cc(1, 5, true, None), cc(2, 5, false, None)];
        let secs = build_class_sections(&classes, Some(&wizard_detail()), &[]);
        assert_eq!(secs.len(), 1);
        assert_eq!(secs[0].class_name, "Wizard");
    }

    #[test]
    fn cache_without_extra_class_details_still_deserializes() {
        let cache = FullCharacterCache::default();
        let mut value = serde_json::to_value(&cache).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("extra_class_details")
            .expect("field is serialized");
        let back: FullCharacterCache = serde_json::from_value(value).unwrap();
        assert!(back.extra_class_details.is_empty());
    }
}
