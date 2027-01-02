//! Picks from a list that a feature grants, such as skills, languages, tools
//! and weapon masteries.

use crate::Core;
use crate::builder::background::BG_SKILL_REPLACEMENT_KEY;
use crate::models::grant_picker::GrantPicker;

/// Take over what the player picked in a finished [`GrantPicker`].
pub fn commit_grant_picker(core: &mut Core, picker: GrantPicker) {
    match picker.grant_key.as_deref() {
        Some(BG_SKILL_REPLACEMENT_KEY) => {
            core.builder.background_skill_replacements = picker.selected;
        }
        Some(gk) => {
            let plain = picker
                .selected
                .iter()
                .map(|s| super::class::plain_grant_name(s).to_string())
                .collect();
            core.builder.grant_choices.insert(gk.to_string(), plain);
            core.mirror_tool_pick(gk);
            if gk == crate::builder::species_options::FEAT_KEY {
                core.sync_species_feat();
            }
            // Swapping one pick can break the prerequisite of another.
            core.prune_class_options();
            core.prune_feat_choices();
        }
        None => {}
    }
    // Keep the legacy fields in step so existing readers (expertise modal,
    // weapon mastery summary, submission) see grant-driven picks too.
    core.builder.expertise_choice = core
        .builder
        .grant_choices
        .iter()
        .find(|(k, _)| k.ends_with(":expertise") && !k.starts_with("feat:"))
        .and_then(|(_, v)| v.first().cloned());
    core.builder.weapon_mastery_choices = core
        .builder
        .grant_choices
        .iter()
        .filter(|(k, _)| k.ends_with(":weapon_mastery"))
        .flat_map(|(_, v)| v.iter().cloned())
        .collect();
    core.save_draft();
}

/// Take a weapon for the open Weapon Mastery slot.
pub fn choose_weapon_mastery(core: &mut Core, wname: String) {
    if !core.builder.weapon_mastery_choices.contains(&wname) {
        core.builder.weapon_mastery_choices.push(wname.clone());
    }
    let lvl = core.builder.progression_slot_level.unwrap_or(1);
    if let Some(ref mut manifest) = core.builder.progression_manifest
        && let Some(dp) = manifest
            .decision_points
            .iter_mut()
            .find(|dp| dp.level == lvl && dp.choice_type == "weapon_mastery")
    {
        dp.status = crate::models::DecisionStatus::Complete;
        if !dp.current_choices.iter().any(|c| c.description == wname) {
            dp.current_choices.push(crate::models::DecisionPointChoice {
                id: wname.clone(),
                description: wname.clone(),
            });
        }
    }
    core.status_msg = format!("Weapon Mastery '{}' selected.", wname);
    core.refresh_progression_manifest();
}
