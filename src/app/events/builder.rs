use crate::app::App;
use crate::models::{
    CreateCharacterRequest, SelectRaceLineageRequest, UpdateCharacterRequest,
    app_state::BuilderState,
};

pub fn submit_character_from_builder(app: &mut App) {
    let b = &app.builder;

    let class_id = match b.class_id {
        Some(id) => id,
        None => {
            app.status_msg = "No class selected!".to_string();
            return;
        }
    };

    // Calculate max HP using dynamic D&D 5e formula
    let hit_die = app
        .classes
        .iter()
        .find(|c| c.id == class_id)
        .map(|c| c.hit_die)
        .unwrap_or(8);
    let con_mod = (b.abilities[2] + b.bg_ability_bonuses[2] - 10).div_euclid(2);
    let max_hp = crate::models::rules::calculate_max_hp(hit_die, con_mod, b.level);

    // Pack lore into notes since the API has no dedicated fields for it
    let notes = {
        let mut parts = Vec::new();
        if !b.age.is_empty() {
            parts.push(format!("Age: {}", b.age.value()));
        }
        if !b.height.is_empty() {
            parts.push(format!("Height: {}", b.height.value()));
        }
        if !b.weight.is_empty() {
            parts.push(format!("Weight: {}", b.weight.value()));
        }
        if !b.appearance.is_empty() {
            parts.push(format!("Appearance: {}", b.appearance.value()));
        }
        if !b.alignment.is_empty() {
            parts.push(format!("Alignment: {}", b.alignment));
        }
        if !b.trait_text.is_empty() {
            parts.push(format!("Personality: {}", b.trait_text.value()));
        }
        if !b.ideal.is_empty() {
            parts.push(format!("Ideal: {}", b.ideal.value()));
        }
        if !b.bond.is_empty() {
            parts.push(format!("Bond: {}", b.bond.value()));
        }
        if !b.flaw.is_empty() {
            parts.push(format!("Flaw: {}", b.flaw.value()));
        }
        // Skill proficiencies are now synced via the /proficiencies endpoint (not the notes tag).
        // The [SKILLS:...] tag is kept only as a legacy fallback for old data.
        let mut legacy_skills: Vec<String> = Vec::new();
        legacy_skills.extend(b.skill_choices.iter().cloned());
        if let Some(ref race_skill) = b.race_skill_choice {
            legacy_skills.push(race_skill.clone());
        }
        legacy_skills.extend(b.feat_skill_choices.iter().cloned());
        if !legacy_skills.is_empty() {
            parts.push(format!("[SKILLS:{}]", legacy_skills.join(",")));
        }

        // NOTE: Sync to /proficiencies will be done AFTER the character is created/updated,
        // because it needs a character_id. Do it at the end of this function (after final_character).

        if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n"))
        }
    };

    let mut langs = vec!["common".to_string()];
    langs.extend(b.chosen_languages.iter().cloned());

    let req = CreateCharacterRequest {
        name: b.name.value().trim().to_string(),
        class_id,
        race_id: b.race_id,
        subrace_id: None,
        background_id: b.bg_id,
        strength: b.abilities[0] + b.bg_ability_bonuses[0],
        dexterity: b.abilities[1] + b.bg_ability_bonuses[1],
        constitution: b.abilities[2] + b.bg_ability_bonuses[2],
        intelligence: b.abilities[3] + b.bg_ability_bonuses[3],
        wisdom: b.abilities[4] + b.bg_ability_bonuses[4],
        charisma: b.abilities[5] + b.bg_ability_bonuses[5],
        max_hp,
        bonus_feat_id: b.bonus_feat_id,
        background_feat_id: b.background_feat_id,
        languages: Some(langs),
    };

    let rt = app.rt.clone();
    tracing::info!("Attempting sync for Step 5...");
    let final_character = if let Some(draft_id) = app.builder.draft_id {
        let update_req = UpdateCharacterRequest {
            name: req.name.clone(),
            class_id,
            strength: req.strength,
            dexterity: req.dexterity,
            constitution: req.constitution,
            intelligence: req.intelligence,
            wisdom: req.wisdom,
            charisma: req.charisma,
            max_hp,
            // runtime fields required by server validation
            current_hp: Some(max_hp),
            temp_hp: Some(0),
            inspiration: Some(false),
            notes: notes.clone(),
            experience_pts: Some(crate::models::rules::xp_from_level(app.builder.level)),
            race_id: req.race_id,
            subrace_id: req.subrace_id,
            background_id: req.background_id,
            subclass_id: app.builder.subclass_id,
            languages: req.languages.clone(),
            ..Default::default()
        };
        rt.block_on(app.client.update_character(draft_id, &update_req))
    } else {
        match rt.block_on(app.client.create_character(&req)) {
            Ok(c) => {
                let xp = crate::models::rules::xp_from_level(app.builder.level);
                let update = UpdateCharacterRequest {
                    notes: notes.clone(),
                    experience_pts: Some(xp),
                    ..UpdateCharacterRequest::from_character(&c, class_id)
                };
                let _ = rt.block_on(app.client.update_character(c.id, &update));
                Ok(c)
            }
            Err(e) => Err(e),
        }
    };

    match final_character {
        Ok(character) => {
            let id = character.id;
            tracing::info!("Sync Successful for Character {id}");
            app.active_class_id = class_id;

            // Update primary class level and subclass if level is elevated or subclass is selected
            if app.builder.level > 1 || app.builder.subclass_id.is_some() {
                let patch_req = crate::models::character::PatchCharacterClassRequest {
                    subclass_id: app.builder.subclass_id,
                    level: Some(app.builder.level),
                };
                let _ = rt.block_on(app.client.patch_character_class(id, class_id, &patch_req));
            }
            // Add starting equipment (option A = standard package)
            if app.builder.equipment_option == Some(0) {
                let mut items_to_add: Vec<(String, i32)> = Vec::new();

                // From class
                if let Some(class) = app.classes.iter().find(|c| c.id == class_id) {
                    let mut class_items =
                        App::parse_starting_equipment_items(&class.starting_equipment);
                    items_to_add.append(&mut class_items);
                }

                // From background
                if let Some(bg_id) = app.builder.bg_id
                    && let Some(bg) = app.backgrounds.iter().find(|b| b.id == bg_id)
                    && let Some(eq) = &bg.starting_equipment
                {
                    // Background format is an array of choice objects
                    let wrapped = serde_json::json!({ "defaultData": eq });
                    let mut bg_items = App::parse_starting_equipment_items(&wrapped);
                    items_to_add.append(&mut bg_items);
                }

                if !items_to_add.is_empty() {
                    app.add_starting_items(&rt, id, &items_to_add);
                }
            }

            // Add selected spells
            // Note: We use app.builder.known_spells which stores the IDs selected in Step 7.
            // For prepared casters (Paladin, Cleric), these count as their initially prepared spells.
            // For known casters (Bard, Sorcerer), these are their known spells.
            // We set is_prepared=true for convenience.
            for spell_id in &app.builder.known_spells {
                let req = crate::models::character::AddSpellRequest {
                    spell_id: *spell_id,
                    is_prepared: Some(true),
                };
                let _ = rt.block_on(app.client.add_spell(id, &req));
            }

            // If the user selected an XPHB race lineage, sync it to backend
            if let Some(lineage_id) = app.builder.race_lineage_id {
                let req = SelectRaceLineageRequest {
                    race_lineage_id: lineage_id,
                    spellcasting_ability: app.builder.lineage_spellcasting_ability.clone(),
                    chosen_cantrip_name: app.builder.lineage_chosen_cantrip.clone(),
                };
                if let Err(e) = rt.block_on(app.client.select_race_lineage(id, &req)) {
                    tracing::error!(
                        "Failed to set race lineage {lineage_id} for character {id}: {e}"
                    );
                }
            }

            // Sync Keen Senses skill proficiency if chosen
            if let Some(ref skill) = app.builder.keen_senses_choice {
                let req = crate::models::character::AddProficiencyRequest {
                    category: "skill".to_string(),
                    name: skill.clone(),
                    proficiency_type: "proficiency".to_string(),
                };
                let _ = rt.block_on(app.client.add_proficiency(id, &req));
            }

            // === SYNC SKILL PROFICIENCIES TO BACKEND ===
            // Send skills to the character_proficiencies table (no longer via the notes tag).
            app.sync_skill_proficiencies_to_backend(character.id);

            app.builder = BuilderState::default();
            app.fetch_characters();
            app.load_character_sheet(id);
        }
        Err(e) => {
            let (status_code, error_text) = match &e {
                crate::client::ApiError::Api { status, message } => (*status, message.clone()),
                crate::client::ApiError::Request(err) => (
                    err.status().map(|s| s.as_u16()).unwrap_or(0),
                    err.to_string(),
                ),
                crate::client::ApiError::Parse(err) => (0, err.clone()),
            };
            tracing::error!("Sync Failed: {status_code} - {error_text}");
            app.status_msg = format!("Failed to create character: {e}");
        }
    }
}
