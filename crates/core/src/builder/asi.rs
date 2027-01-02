//! Ability Score Improvements, and the feats that can take their place.

use crate::Core;

/// Ability scores shown as the reference for an ASI. Edit mode uses the saved
/// character's scores; Create mode uses the builder values (never the sheet's
/// `active_character`, which may belong to another character). Create mode also
/// counts the increases of the background's and the species' feats.
pub fn asi_reference_scores(core: &Core) -> [i32; 6] {
    let mut scores = core.base_scores();
    if !matches!(
        core.builder.mode,
        crate::builder::state::BuilderMode::Edit { .. }
    ) {
        let origin = core.origin_feat_bumps();
        for (score, bump) in scores.iter_mut().zip(origin) {
            *score += bump;
        }
    }
    scores
}

pub fn get_valid_asi_feats<'a>(
    feats: &'a [crate::models::Feat],
    lvl: i32,
    search: &str,
) -> Vec<&'a crate::models::Feat> {
    let search = search.to_lowercase();
    let mut valid_feats: std::collections::HashMap<String, &'a crate::models::Feat> =
        std::collections::HashMap::new();

    for f in feats.iter() {
        // Step 1: Minimum level constraint (can only be taken if max requirement <= character level)
        if f.min_level() > lvl {
            continue;
        }

        // The generic increase is the +2 or +1/+1 choice itself, not a feat.
        if f.name.eq_ignore_ascii_case("Ability Score Improvement") {
            continue;
        }

        // Step 2: Pencarian
        if !search.is_empty() && !f.name.to_lowercase().contains(&search) {
            continue;
        }

        // Step 3: De-duplicate by Feat Name
        // Prioritize the "xphb" source (2024 rules) or the latest edition.
        let lower_name = f.name.to_lowercase();
        let current_source = f.source_slug_str().to_lowercase();

        if let Some(existing) = valid_feats.get(&lower_name) {
            let existing_source = existing.source_slug_str().to_lowercase();
            // Override/replace the old entry if the new one is XPHB.
            if current_source == "xphb" && existing_source != "xphb" {
                valid_feats.insert(lower_name, f);
            }
        } else {
            valid_feats.insert(lower_name, f);
        }
    }

    let mut filtered: Vec<&'a crate::models::Feat> = valid_feats.into_values().collect();
    filtered.sort_by(|a, b| a.name.cmp(&b.name));
    filtered
}

/// Class that owns the ASI/feat slot currently being filled.
///
/// Single place to change when multiclass lands: it will switch to the
/// active multiclass entry. For now it is the primary class.
pub fn asi_target_class_id(core: &Core) -> Option<i32> {
    core.builder.active_class_id()
}

/// Insert or replace the structured choice for `(class_id, level)`.
pub fn upsert_structured_asi(core: &mut Core, choice: crate::builder::state::BuilderAsiChoice) {
    let list = &mut core.builder.structured_asi_choices;
    match list
        .iter_mut()
        .find(|c| c.class_id == choice.class_id && c.level == choice.level)
    {
        Some(existing) => *existing = choice,
        None => list.push(choice),
    }
}

pub const STAT_NAMES: [&str; 6] = [
    "Strength",
    "Dexterity",
    "Constitution",
    "Intelligence",
    "Wisdom",
    "Charisma",
];

pub const STAT_SHORT: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

/// Fill the open slot with +2 to one ability, or +1 to two.
pub fn choose_stats(core: &mut Core, slot0: usize, slot1: usize) {
    // Build bumps: same stat twice → +2; different → +1/+1
    let mut bumps = [0i32; 6];
    bumps[slot0] += 1;
    bumps[slot1] += 1;

    let label = if slot0 == slot1 {
        format!("+2 {}", STAT_NAMES[slot0])
    } else {
        format!("+1 {} / +1 {}", STAT_NAMES[slot0], STAT_NAMES[slot1])
    };

    let lvl = core.builder.progression_slot_level.unwrap_or(4);

    // Save choice to local builder state
    core.builder.asi_choices.insert(lvl, label.clone());
    if let Some(class_id) = asi_target_class_id(core) {
        upsert_structured_asi(
            core,
            crate::builder::state::BuilderAsiChoice {
                class_id,
                level: lvl,
                bumps,
                feat_id: None,
                label: label.clone(),
            },
        );
    }

    // Update local progression manifest if present
    if let Some(ref mut manifest) = core.builder.progression_manifest
        && let Some(dp) = manifest
            .decision_points
            .iter_mut()
            .find(|dp| dp.level == lvl && crate::builder::class::is_asi_like(&dp.choice_type))
    {
        dp.status = crate::models::DecisionStatus::Complete;
        dp.current_choices = vec![crate::models::DecisionPointChoice {
            id: "asi".to_string(),
            description: label.clone(),
        }];
    }

    core.prune_feat_choices();
    // The save plan (`build_submission_plan` / `build_edit_plan`) posts the choice.
    core.status_msg = format!("ASI '{}' chosen.", label);
}

/// Fill the open slot with a feat.
/// After a feat is chosen at an ASI, open the first of its choices still to
/// make. Returns false when the feat asks for nothing.
pub fn open_asi_feat_picker(core: &mut Core) -> bool {
    let lvl = core.builder.progression_slot_level.unwrap_or(4);
    let Some(class_id) = asi_target_class_id(core) else {
        return false;
    };
    let source = crate::builder::feat_choices::FeatSource::Asi {
        class_id,
        level: lvl,
    };
    if !core.open_next_feat_picker(source) {
        return false;
    }
    // Shown instead of "Feat chosen." while the picker is open.
    let name = core
        .feat_for_source(source)
        .map(|f| f.name.clone())
        .unwrap_or_default();
    core.status_msg = format!("Choose what {name} gives you.");
    true
}

pub fn choose_feat(core: &mut Core, feat: &crate::models::Feat) {
    let lvl = core.builder.progression_slot_level.unwrap_or(4);

    // A different feat in this slot takes over its choices: the old picks go.
    if let Some(class_id) = asi_target_class_id(core) {
        let previous = core
            .builder
            .structured_asi_choices
            .iter()
            .find(|c| c.class_id == class_id && c.level == lvl)
            .and_then(|c| c.feat_id);
        if previous != Some(feat.id) {
            let prefix = format!("feat:{class_id}:{lvl}:");
            core.builder
                .grant_choices
                .retain(|k, _| !k.starts_with(&prefix));
        }
    }

    // Save choice to local builder state
    core.builder.asi_choices.insert(lvl, feat.name.clone());
    if let Some(class_id) = asi_target_class_id(core) {
        upsert_structured_asi(
            core,
            crate::builder::state::BuilderAsiChoice {
                class_id,
                level: lvl,
                bumps: [0; 6],
                feat_id: Some(feat.id),
                label: feat.name.clone(),
            },
        );
    }

    // Update local progression manifest if present
    if let Some(ref mut manifest) = core.builder.progression_manifest
        && let Some(dp) = manifest
            .decision_points
            .iter_mut()
            .find(|dp| dp.level == lvl && crate::builder::class::is_asi_like(&dp.choice_type))
    {
        dp.status = crate::models::DecisionStatus::Complete;
        dp.current_choices = vec![crate::models::DecisionPointChoice {
            id: feat.id.to_string(),
            description: feat.name.clone(),
        }];
    }

    core.prune_feat_choices();
    // The save plan (`build_submission_plan` / `build_edit_plan`) posts the choice.
    core.status_msg = format!("Feat '{}' chosen.", feat.name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_valid_asi_feats_level_filtering() {
        let feats = vec![
            make_test_feat(1, "Alert", Some("xphb"), None), // min_level = 1
            make_test_feat(
                2,
                "Actor",
                Some("xphb"),
                Some(serde_json::json!([{"level": 4}])),
            ), // min_level = 4
            make_test_feat(
                3,
                "Boon of Combat Prowess",
                Some("xphb"),
                Some(serde_json::json!([{"level": {"level": 19}}])),
            ), // min_level = 19
        ];

        let filtered_lvl4 = get_valid_asi_feats(&feats, 4, "");
        assert_eq!(filtered_lvl4.len(), 2);
        assert!(filtered_lvl4.iter().any(|f| f.name == "Alert"));
        assert!(filtered_lvl4.iter().any(|f| f.name == "Actor"));
        assert!(
            !filtered_lvl4
                .iter()
                .any(|f| f.name == "Boon of Combat Prowess")
        );

        let filtered_lvl19 = get_valid_asi_feats(&feats, 19, "");
        assert_eq!(filtered_lvl19.len(), 3);
    }

    #[test]
    fn test_get_valid_asi_feats_deduplication_prefers_xphb() {
        let feats = vec![
            make_test_feat(1, "Alert", Some("phb"), None),
            make_test_feat(2, "Alert", Some("xphb"), None),
            make_test_feat(3, "Actor", Some("phb"), None),
        ];

        let filtered = get_valid_asi_feats(&feats, 4, "");
        assert_eq!(filtered.len(), 2);

        let alert = filtered.iter().find(|f| f.name == "Alert").unwrap();
        assert_eq!(alert.id, 2);
        assert_eq!(alert.source_slug.as_deref(), Some("xphb"));
    }

    #[test]
    fn test_get_valid_asi_feats_search_filter() {
        let feats = vec![
            make_test_feat(1, "Alert", Some("xphb"), None),
            make_test_feat(2, "Actor", Some("xphb"), None),
            make_test_feat(3, "Tough", Some("xphb"), None),
        ];

        let filtered = get_valid_asi_feats(&feats, 4, "act");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "Actor");
    }

    fn make_test_feat(
        id: i32,
        name: &str,
        source_slug: Option<&str>,
        prereq: Option<serde_json::Value>,
    ) -> crate::models::Feat {
        crate::models::Feat {
            id,
            name: name.to_string(),
            source_id: 1,
            source_slug: source_slug.map(|s| s.to_string()),
            prerequisite: prereq,
            ability: None,
            entries: serde_json::json!([]),
            has_uses: false,
        }
    }
}
