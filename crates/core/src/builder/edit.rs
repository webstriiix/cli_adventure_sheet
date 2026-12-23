//! Editing an existing character with the builder: its saved choices become
//! builder choices again.

use uuid::Uuid;

use crate::Core;
use crate::builder::state::{BuilderClassEntry, BuilderMode, BuilderState};
use crate::builder::submission::EditBaseline;
use crate::models::character::{
    Character, CharacterClassResponse, CharacterProficiency, CharacterSpell, DecisionPoint,
    DecisionStatus, ProgressionManifest,
};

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
    match crate::builder::submission::canonical_skill(name) {
        Some(canon) => crate::builder::submission::skill_display_name(canon).to_string(),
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
        .filter_map(|c| crate::builder::submission::canonical_skill(c).map(str::to_string))
        .collect();
    profs
        .iter()
        .filter(|p| p.category == "skill" && p.source.as_deref() == Some("class"))
        .filter_map(|p| crate::builder::submission::canonical_skill(&p.name))
        .filter(|name| !claimed.iter().any(|c| c == name))
        .take(slots)
        .map(|name| crate::builder::submission::skill_display_name(name).to_string())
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
        .filter_map(|c| crate::builder::submission::canonical_skill(c).map(str::to_string))
        .collect();
    profs
        .iter()
        .filter(|p| {
            p.category == "skill"
                && p.proficiency_type == "expertise"
                && p.source.as_deref() == Some("class")
        })
        .filter_map(|p| crate::builder::submission::canonical_skill(&p.name))
        .filter(|name| !scholar_list || SCHOLAR.contains(name))
        .filter(|name| !claimed.iter().any(|c| c == name))
        .take(limit)
        .map(|name| crate::builder::submission::skill_display_name(name).to_string())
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

impl Core {
    /// Open the builder to edit an existing character (`e` in the list/sheet).
    /// Fetches the character's current state and hydrates `self.builder` in
    /// `BuilderMode::Edit`. Returns whether it did; a fetch error changes
    /// nothing.
    pub fn open_builder_edit(&mut self, character_id: Uuid) -> bool {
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
                            primary_skill_slots = super::class::parse_skill_choices(&d.class).0;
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
                self.status_msg.clear();
                true
            }
            Err(e) => {
                self.status_msg = format!("Could not open character for editing: {e}");
                false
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

#[cfg(test)]
mod edit_hydrate_tests {
    use super::*;
    use crate::builder::state::CharacterCreationStep;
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
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.builder = b;
        assert_eq!(
            crate::builder::class::expertise_proficiency_gap(&core),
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
    use crate::builder::submission::tests_support::prof;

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
    use crate::builder::state::BuilderMode;

    fn test_app() -> Core {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        Core::new(crate::client::ApiClient::new(), rt.handle().clone())
    }

    #[test]
    fn create_mode_never_uses_last_viewed_character_for_manifest() {
        crate::test_env::ensure();
        let _lock = crate::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut core = test_app();
        let viewed = Character {
            id: Uuid::new_v4(),
            name: "Viewed".into(),
            ..Default::default()
        };
        core.active_character = Some(viewed.clone());
        core.builder.mode = BuilderMode::Create;
        core.builder.draft_id = None;

        assert_ne!(core.manifest_character_id(), Some(viewed.id));
        assert_eq!(core.manifest_character_id(), None);

        core.refresh_progression_manifest();
        assert!(
            core.builder
                .progression_manifest
                .as_ref()
                .is_none_or(|m| m.character_id != viewed.id),
            "a new character must not receive another character's manifest"
        );
    }
}
