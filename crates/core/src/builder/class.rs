//! The Class step: which classes, levels and class features the player picks,
//! and the choices that each level asks for.

use crate::Core;
use crate::models::DecisionStatus;

#[derive(Debug, Clone)]
pub enum ProgressionRow {
    /// A static named feature (Source A: class feature, Source B: subclass feature).
    FeatureHeader {
        level: i32,
        name: String,
        description: String,
        /// "class" | "subclass" – used for color tinting
        source: String,
    },
    /// An interactive decision slot (Source C: manifest decision points + subclass slot).
    DecisionSlot {
        level: i32,
        /// "asi" | "weapon_mastery" | "subclass" | other
        choice_type: String,
        status: DecisionStatus,
        required_count: i32,
        current_count: i32,
        descriptions: Vec<String>,
        /// Manifest grant key (`feature_grants.grant_key`) for backend-driven slots.
        grant_key: Option<String>,
        /// Human label of the slot (manifest decision point name, or choice type).
        label: String,
    },
}

impl ProgressionRow {
    pub fn level(&self) -> i32 {
        match self {
            ProgressionRow::FeatureHeader { level, .. } => *level,
            ProgressionRow::DecisionSlot { level, .. } => *level,
        }
    }
}

/// Skills the player is already proficient in, from every source the builder
/// records: class slots, species, feats and the background's fixed grants.
pub fn proficient_skill_names(core: &Core) -> Vec<String> {
    proficient_skill_names_for(core, None, true)
}

/// Like [`proficient_skill_names`], but `skip_key` (a grant key) does not count
/// as proficiency, so that a choice does not block its own picks. With
/// `with_background` false, the background's skills are left out, for feats
/// whose conflicts the Background step already handles.
pub fn proficient_skill_names_for(
    core: &Core,
    skip_key: Option<&str>,
    with_background: bool,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in &core.builder.skill_choices {
        if !s.is_empty() {
            out.push(s.clone());
        }
    }
    if let Some(ref s) = core.builder.race_skill_choice {
        out.push(s.clone());
    }
    if let Some(ref s) = core.builder.keen_senses_choice {
        out.push(s.clone());
    }
    out.extend(core.builder.feat_skill_choices.iter().cloned());
    if with_background {
        out.extend(core.builder.background_skill_replacements.iter().cloned());
    }
    for (gk, picks) in &core.builder.grant_choices {
        if Some(gk.as_str()) == skip_key {
            continue;
        }
        if gk.ends_with(":skill")
            || gk.ends_with(":skilltool")
            || gk.as_str() == crate::builder::species_options::SKILL_KEY
        {
            out.extend(picks.iter().cloned());
        }
    }
    // Skills saved on the character count as proficient while editing.
    if let crate::builder::state::BuilderMode::Edit { baseline, .. } = &core.builder.mode {
        out.extend(
            baseline
                .proficiencies
                .iter()
                .filter(|p| p.category == "skill")
                .map(|p| p.name.clone()),
        );
    }
    // Background fixed skills (e.g. {"arcana": true}) count as proficient.
    if let Some(bg) = with_background
        .then(|| {
            core.builder
                .bg_id
                .and_then(|id| core.backgrounds.iter().find(|b| b.id == id))
        })
        .flatten()
    {
        out.extend(crate::builder::background::format_mechanic_list(
            &bg.skill_proficiencies,
        ));
    }
    // Canonicalise to the 18 standard skills; drop anything else.
    out.into_iter()
        .filter_map(|s| crate::builder::submission::canonical_skill(&s).map(|c| c.to_string()))
        .collect()
}

pub const STANDARD_LANGUAGES: [&str; 18] = [
    "Abyssal",
    "Celestial",
    "Common Sign Language",
    "Deep Speech",
    "Draconic",
    "Druidic",
    "Dwarvish",
    "Elvish",
    "Giant",
    "Gnomish",
    "Goblin",
    "Halfling",
    "Infernal",
    "Orc",
    "Primordial",
    "Sylvan",
    "Thieves' Cant",
    "Undercommon",
];

pub const SCHOLAR_SKILLS: [&str; 6] = [
    "Arcana",
    "History",
    "Investigation",
    "Medicine",
    "Nature",
    "Religion",
];

/// Weapons that carry a Mastery property (used when the compendium is empty).
pub const MASTERY_WEAPON_FALLBACK: [&str; 28] = [
    "Battleaxe",
    "Club",
    "Dagger",
    "Dart",
    "Flail",
    "Glaive",
    "Greataxe",
    "Greatsword",
    "Halberd",
    "Handaxe",
    "Hand Crossbow",
    "Heavy Crossbow",
    "Javelin",
    "Light Crossbow",
    "Light Hammer",
    "Longbow",
    "Longsword",
    "Mace",
    "Maul",
    "Morningstar",
    "Pike",
    "Quarterstaff",
    "Rapier",
    "Scimitar",
    "Shortbow",
    "Shortsword",
    "Sickle",
    "Spear",
];

/// Whether a manifest decision point belongs to the class shown in the tree.
/// Points without a `class_name` (none today) are kept for every class.
pub fn dp_belongs_to_class(
    dp: &crate::models::DecisionPoint,
    class: &crate::models::Class,
) -> bool {
    dp.class_name
        .as_deref()
        .map(|n| n.eq_ignore_ascii_case(&class.name))
        .unwrap_or(true)
}

/// Level the class has reached: its multiclass entry when present, otherwise
/// the builder's overall level (single-class builds).
pub fn class_current_level(core: &Core, class: &crate::models::Class) -> i32 {
    core.builder
        .multiclass_entries
        .iter()
        .find(|e| e.class_id == class.id)
        .map(|e| e.level)
        .unwrap_or(core.builder.level)
}

/// String entries of a decision point's `options` array, if it has one.
pub fn dp_string_options(dp: &crate::models::DecisionPoint) -> Option<Vec<String>> {
    let arr = dp.options.as_ref()?.as_array()?;
    let out: Vec<String> = arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Live status of a grant-backed slot from the local picks, falling back to
/// the backend's view of the decision point when nothing is picked locally.
pub fn grant_slot_status(
    core: &Core,
    dp: &crate::models::DecisionPoint,
    gk: &str,
) -> (DecisionStatus, Vec<String>, i32) {
    let required = dp.required_count.max(0) as usize;
    if let Some(picks) = core.builder.grant_choices.get(gk).filter(|p| !p.is_empty()) {
        let status = if picks.len() >= required {
            DecisionStatus::Complete
        } else {
            DecisionStatus::Partial
        };
        return (status, picks.clone(), picks.len() as i32);
    }
    let descs: Vec<String> = dp
        .current_choices
        .iter()
        .map(|c| c.description.clone())
        .collect();
    let status = match dp.status {
        DecisionStatus::Complete => DecisionStatus::Complete,
        DecisionStatus::Partial => DecisionStatus::Partial,
        _ => DecisionStatus::Pending,
    };
    let count = descs.len() as i32;
    (status, descs, count)
}

/// Grant keys (other than `gk`) whose key ends with `suffix`, flattened.
pub fn other_grant_picks(core: &Core, gk: &str, suffix: &str) -> Vec<String> {
    core.builder
        .grant_choices
        .iter()
        .filter(|(k, _)| k.as_str() != gk && k.ends_with(suffix))
        .flat_map(|(_, v)| v.iter().cloned())
        .collect()
}

pub fn language_options(core: &Core, gk: &str) -> Vec<String> {
    let taken: Vec<String> = core
        .builder
        .chosen_languages
        .iter()
        .cloned()
        .chain(other_grant_picks(core, gk, ":language"))
        .collect();
    STANDARD_LANGUAGES
        .iter()
        .filter(|l| !taken.iter().any(|t| t.eq_ignore_ascii_case(l)))
        .map(|l| l.to_string())
        .collect()
}

pub fn weapon_mastery_options(core: &Core, gk: &str) -> Vec<String> {
    let mut names: Vec<String> = core
        .filtered_mastery_weapons("")
        .iter()
        .map(|i| i.name.clone())
        .collect();
    if names.is_empty() {
        names = MASTERY_WEAPON_FALLBACK
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    names.sort();
    names.dedup();
    let taken = other_grant_picks(core, gk, ":weapon_mastery");
    names
        .into_iter()
        .filter(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n)))
        .collect()
}

pub fn skill_options(core: &Core, dp: &crate::models::DecisionPoint, gk: &str) -> Vec<String> {
    let own: Vec<String> = core
        .builder
        .grant_choices
        .get(gk)
        .cloned()
        .unwrap_or_default();
    let proficient = proficient_skill_names(core);
    let base: Vec<String> = dp_string_options(dp)
        .unwrap_or_else(|| ALL_STANDARD_SKILLS.iter().map(|s| s.to_string()).collect());
    let is_free = |s: &str| {
        own.iter().any(|o| o.eq_ignore_ascii_case(s))
            || !proficient.iter().any(|p| p.eq_ignore_ascii_case(s))
    };
    let mut out: Vec<String> = base.iter().filter(|s| is_free(s)).cloned().collect();
    // 2024 duplicate rule: when fewer remain than required, offer any unchosen skill.
    if out.len() < dp.required_count.max(0) as usize {
        for s in ALL_STANDARD_SKILLS {
            if is_free(s) && !out.iter().any(|o| o.eq_ignore_ascii_case(s)) {
                out.push(s.to_string());
            }
        }
    }
    out
}

pub const ALL_STANDARD_SKILLS: [&str; 18] = [
    "Acrobatics",
    "Animal Handling",
    "Arcana",
    "Athletics",
    "Deception",
    "History",
    "Insight",
    "Intimidation",
    "Investigation",
    "Medicine",
    "Nature",
    "Perception",
    "Performance",
    "Persuasion",
    "Religion",
    "Sleight of Hand",
    "Stealth",
    "Survival",
];

/// Suffix shown on expertise options the character is not proficient in yet.
/// It is display-only: the stored pick is the plain skill name.
pub const NOT_PROFICIENT_SUFFIX: &str = " (not proficient yet)";

/// Plain skill name of a picker option (strips the display-only suffix).
pub fn plain_grant_name(option: &str) -> &str {
    option.strip_suffix(NOT_PROFICIENT_SUFFIX).unwrap_or(option)
}

/// Expertise options for one `:expertise` slot. The allowed list is the
/// backend's string options, else the six Scholar skills for Wizard Scholar,
/// else every standard skill. Skills already expertised under another grant
/// key are removed. Non-proficient skills stay selectable with a suffix.
pub fn expertise_options(core: &Core, dp: &crate::models::DecisionPoint, gk: &str) -> Vec<String> {
    let base: Vec<String> = if let Some(allowed) = dp_string_options(dp) {
        allowed.iter().map(|s| title_case(s)).collect()
    } else if gk.contains("wizard:scholar") {
        SCHOLAR_SKILLS.iter().map(|s| s.to_string()).collect()
    } else {
        ALL_STANDARD_SKILLS.iter().map(|s| s.to_string()).collect()
    };
    let mut taken = other_grant_picks(core, gk, ":expertise");
    taken.extend(core.builder.expertise_choice.iter().cloned());
    let proficient = proficient_skill_names(core);
    let mut out: Vec<String> = base
        .into_iter()
        .filter(|s| {
            !taken
                .iter()
                .any(|t| plain_grant_name(t).eq_ignore_ascii_case(s))
        })
        .map(|s| {
            if proficient.iter().any(|p| p.eq_ignore_ascii_case(&s)) {
                s
            } else {
                format!("{s}{NOT_PROFICIENT_SUFFIX}")
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// First expertise pick (from any `:expertise` grant or the legacy single
/// expertise) that is not proficient from any builder source, if any.
pub fn expertise_proficiency_gap(core: &Core) -> Option<String> {
    let proficient = proficient_skill_names(core);
    let picks = core
        .builder
        .grant_choices
        .iter()
        // Feat expertise may name a skill the feat itself grants (Boon of
        // Skill), which this check does not see; feat picks are checked there.
        .filter(|(k, _)| k.ends_with(":expertise") && !k.starts_with("feat:"))
        .flat_map(|(_, v)| v.iter().cloned())
        .chain(core.builder.expertise_choice.iter().cloned());
    picks
        .map(|s| plain_grant_name(&s).to_string())
        .find(|s| !proficient.iter().any(|p| p.eq_ignore_ascii_case(s)))
}

/// Opens the generic grant picker for a manifest grant slot. Sets a status
/// message and leaves the picker closed when there is nothing to choose.
pub fn open_grant_picker(core: &mut Core, gk: &str, choice_type: &str, label: &str) {
    let dp = core
        .builder
        .progression_manifest
        .as_ref()
        .and_then(|m| {
            m.decision_points
                .iter()
                .find(|d| d.grant_key.as_deref() == Some(gk))
        })
        .cloned();
    let Some(dp) = dp else {
        core.status_msg = "This choice is no longer in the progression manifest.".to_string();
        return;
    };
    let options = match choice_type {
        "weapon_mastery" => weapon_mastery_options(core, gk),
        "language" => language_options(core, gk),
        "skill" | "skill_proficiency" => skill_options(core, &dp, gk),
        "expertise" => expertise_options(core, &dp, gk),
        "tool" => dp_string_options(&dp).unwrap_or_default(),
        _ => Vec::new(),
    };
    if options.is_empty() {
        core.status_msg = if choice_type == "expertise" {
            "No expertise available: pick a qualifying skill proficiency first (Scholar: Arcana, History, Investigation, Medicine, Nature or Religion).".to_string()
        } else {
            "No options left for this choice.".to_string()
        };
        return;
    }
    let mut picker = crate::models::grant_picker::GrantPicker::from_decision_point(&dp, options);
    if !label.is_empty() {
        picker.title = label.to_string();
    }
    picker.selected = core
        .builder
        .grant_choices
        .get(gk)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|plain| {
            picker
                .options
                .iter()
                .find(|o| plain_grant_name(o).eq_ignore_ascii_case(&plain))
                .cloned()
                .unwrap_or(plain)
        })
        .collect();
    core.builder.active_grant_picker = Some(picker.with_cursor_on_selection());
}

/// With the XPHB filter on, a class is hidden only when a 2024 (XPHB) class
/// with the same name exists and this one is not XPHB. Classes with no XPHB
/// twin (homebrew, third-party) stay visible.
pub fn hidden_by_xphb_filter(
    classes: &[crate::models::Class],
    class: &crate::models::Class,
) -> bool {
    if class.source_slug.eq_ignore_ascii_case("XPHB") {
        return false;
    }
    classes.iter().any(|other| {
        other.source_slug.eq_ignore_ascii_case("XPHB")
            && other.name.eq_ignore_ascii_case(&class.name)
    })
}

pub fn subclass_unlock_level(core: &Core) -> i32 {
    core.class_detail
        .as_ref()
        .and_then(|d| d.subclasses.first())
        .map(|s| s.subclass.unlock_level)
        .unwrap_or(3)
}

/// Whether `class_id` is the primary (first) class. Without entries, the
/// confirmed `builder.class_id` is the primary class.
pub fn is_primary_class(core: &Core, class_id: i32) -> bool {
    match core.builder.multiclass_entries.first() {
        Some(first) => first.class_id == class_id,
        None => core.builder.class_id == Some(class_id),
    }
}

/// Subclass chosen for `class_id` (its entry, or the single-class value).
pub fn subclass_id_for_class(core: &Core, class_id: i32) -> Option<i32> {
    match core
        .builder
        .multiclass_entries
        .iter()
        .find(|e| e.class_id == class_id)
    {
        Some(entry) => entry.subclass_id,
        None => core.builder.subclass_id,
    }
}

/// Level and subclass unlock level of the active class.
pub fn active_unlock_level(core: &Core) -> i32 {
    match core.builder.active_class_entry() {
        Some(entry) => entry.subclass_unlock_level,
        None => subclass_unlock_level(core),
    }
}

/// Load the class detail for `class_id` unless it is already the loaded one.
pub fn ensure_class_detail(core: &mut Core, class_id: i32) {
    if core.class_detail.as_ref().map(|d| d.class.id) == Some(class_id) {
        return;
    }
    let Some((name, source)) = core
        .classes
        .iter()
        .find(|c| c.id == class_id)
        .map(|c| (c.name.clone(), c.source_slug.clone()))
    else {
        return;
    };
    if let Ok(detail) = core.class_detail_of(class_id, &name, &source) {
        core.class_detail = Some(detail);
    }
}

/// Build a multiclass entry for `class` at `level`, reading its subclass unlock
/// level from the loaded class detail (3 when unknown).
pub fn new_class_entry(
    core: &Core,
    class: &crate::models::Class,
    level: i32,
) -> crate::builder::state::BuilderClassEntry {
    let unlock = core
        .class_detail
        .as_ref()
        .filter(|d| d.class.id == class.id)
        .and_then(|d| d.subclasses.first())
        .map(|s| s.subclass.unlock_level)
        .unwrap_or(3);
    crate::builder::state::BuilderClassEntry {
        class_id: class.id,
        class_name: class.name.clone(),
        source_slug: class.source_slug.clone(),
        level,
        subclass_id: None,
        subclass_short_name: None,
        subclass_unlock_level: unlock,
    }
}

/// Confirm `class` as the primary class: creates entry 0, or refreshes it when
/// the same class is confirmed again. A different primary class replaces a lone
/// entry (clearing class-specific choices) but is refused while other classes exist.
pub fn confirm_primary_entry(core: &mut Core, class: &crate::models::Class) -> Result<(), String> {
    let first_id = core.builder.multiclass_entries.first().map(|e| e.class_id);
    match first_id {
        Some(id) if id == class.id => {}
        Some(_) if core.builder.multiclass_entries.len() > 1 => {
            return Err(
                "Remove the additional classes (Delete) before changing the primary class."
                    .to_string(),
            );
        }
        Some(_) => {
            core.builder.structured_asi_choices.clear();
            // Origin choices do not depend on the class.
            core.builder.grant_choices.retain(|k, _| {
                k.starts_with("species:")
                    || k.starts_with("feat:background:")
                    || k.starts_with("feat:species:")
                    || k == crate::builder::equipment::BG_TOOL_KEY
            });
            core.builder.skill_choices.clear();
            core.builder.subclass_id = None;
            core.builder.multiclass_entries.clear();
            let entry = new_class_entry(core, class, core.builder.level);
            core.builder.multiclass_entries.push(entry);
        }
        None => {
            let entry = new_class_entry(core, class, core.builder.level);
            core.builder.multiclass_entries.push(entry);
        }
    }
    core.builder.active_multiclass_index = 0;
    core.builder.sync_primary_fields_from_entries();
    Ok(())
}

/// Subclass of the active class (the single-class value when no entries).
pub fn active_subclass_id(core: &Core) -> Option<i32> {
    match core.builder.active_class_entry() {
        Some(entry) => entry.subclass_id,
        None => core.builder.subclass_id,
    }
}

/// Confirm `class` as the primary class and persist it. Loads its detail, makes
/// it entry 0, sets the single-class fields and saves the draft. Keeps the
/// stored subclass only when it belongs to this class. Moves no focus and opens
/// no modal; callers decide that.
pub fn confirm_primary_class(core: &mut Core, class: &crate::models::Class) -> Result<(), String> {
    let class_id = class.id;
    let caster = class.caster_progression.clone();
    ensure_class_detail(core, class_id);
    let kept_subclass = core.builder.subclass_id.filter(|sid| {
        core.class_detail
            .as_ref()
            .filter(|d| d.class.id == class_id)
            .is_some_and(|d| d.subclasses.iter().any(|s| s.subclass.id == *sid))
    });
    confirm_primary_entry(core, class)?;
    if let Some(entry) = core.builder.multiclass_entries.first_mut() {
        entry.subclass_id = kept_subclass;
    }
    core.builder.sync_primary_fields_from_entries();
    core.builder.class_id = Some(class_id);
    core.builder.spellcasting_type = caster
        .filter(|p| !p.is_empty() && p != "none")
        .unwrap_or_else(|| "none".to_string());

    if core.save_draft() {
        core.refresh_progression_manifest();
    }
    Ok(())
}

/// Baseline level of `class_id` when editing an existing character.
/// Classes the character had when the builder was opened (empty in Create).
pub fn edit_baseline_classes(core: &Core) -> Vec<crate::builder::state::BuilderClassEntry> {
    match &core.builder.mode {
        crate::builder::state::BuilderMode::Edit { baseline, .. } => baseline.classes.clone(),
        crate::builder::state::BuilderMode::Create => Vec::new(),
    }
}

pub fn edit_baseline_level(core: &Core, class_id: i32) -> Option<i32> {
    match &core.builder.mode {
        crate::builder::state::BuilderMode::Edit { baseline, .. } => {
            crate::builder::submission::baseline_class_level(baseline, class_id)
        }
        crate::builder::state::BuilderMode::Create => None,
    }
}

/// Whether the manifest already reports a subclass decision at a level, so the
/// synthetic subclass row would duplicate it.
pub fn needs_synthetic_subclass_row(manifest_types_at_level: &[&str]) -> bool {
    !manifest_types_at_level.contains(&"subclass")
}

/// Edit mode: a slot at a level the character already had at creation has no
/// stored pick the view can show, so it reads as set (not as a pending choice).
pub fn apply_past_fallback(
    covered_by_baseline: bool,
    status: DecisionStatus,
    descs: Vec<String>,
    cur: i32,
) -> (DecisionStatus, Vec<String>, i32) {
    if covered_by_baseline && status != DecisionStatus::Complete && descs.is_empty() {
        (
            DecisionStatus::Complete,
            vec!["(set at creation)".to_string()],
            1,
        )
    } else {
        (status, descs, cur)
    }
}

/// Skills that a class feature of `class` at `level` may give Expertise in:
/// the allowed list ∩ already proficient.
pub fn expertise_eligible(core: &Core, class: &crate::models::Class, level: i32) -> Vec<String> {
    let Some(grant) = crate::models::expertise::grant_for(&class.name, level) else {
        return Vec::new();
    };
    crate::models::expertise::eligible_skills(grant, &proficient_skill_names(core))
}

/// The classes that match a search and the XPHB filter.
pub fn filtered_classes<'a>(core: &'a Core, query: &str) -> Vec<&'a crate::models::Class> {
    let query = query.to_lowercase();
    let slugs_available = core.classes.iter().any(|c| !c.source_slug.is_empty());
    let xphb_only = slugs_available && core.builder.xphb_filter_on;
    core.classes
        .iter()
        .filter(|c| {
            let slug_ok = !xphb_only || !hidden_by_xphb_filter(&core.classes, c);
            let name_ok = query.is_empty() || c.name.to_lowercase().contains(&query);
            slug_ok && name_ok
        })
        .collect()
}

/// Whether the active class asks for a subclass at its level and has none yet.
pub fn needs_subclass(core: &Core) -> bool {
    core.builder.active_class_level() >= active_unlock_level(core)
        && active_subclass_id(core).is_none()
        && has_subclasses(core)
}

/// Whether the loaded class has subclasses to choose from.
pub fn has_subclasses(core: &Core) -> bool {
    core.class_detail
        .as_ref()
        .is_some_and(|d| !d.subclasses.is_empty())
}

/// Choose a subclass for the active class.
pub fn choose_subclass(core: &mut Core, sc: &crate::models::compendium::Subclass) {
    let idx = core.builder.active_multiclass_index;
    if let Some(entry) = core.builder.multiclass_entries.get_mut(idx) {
        entry.subclass_id = Some(sc.id);
        entry.subclass_short_name = Some(sc.short_name.clone());
    }
    if core.builder.multiclass_entries.is_empty() || idx == 0 {
        core.builder.subclass_id = Some(sc.id);
    }
    core.status_msg = format!("Subclass '{}' selected.", sc.name);
    core.refresh_progression_manifest();
}

/// Raise or lower the active multiclass entry by one level. Returns whether the
/// level changed.
pub fn adjust_active_level(core: &mut Core, delta: i32) -> bool {
    let idx = core.builder.active_multiclass_index;
    let Some(class_id) = core.builder.active_class_entry().map(|e| e.class_id) else {
        return false;
    };
    if !core.builder.adjust_multiclass_level(class_id, delta) {
        core.status_msg = if delta > 0 {
            "Total character level cannot exceed 20.".to_string()
        } else {
            String::new()
        };
        return false;
    }
    let new_level = core.builder.multiclass_entries[idx].level;
    {
        let entry = &mut core.builder.multiclass_entries[idx];
        if new_level < entry.subclass_unlock_level {
            entry.subclass_id = None;
            entry.subclass_short_name = None;
        }
    }
    core.builder
        .structured_asi_choices
        .retain(|c| c.class_id != class_id || c.level <= new_level);
    core.builder.sync_primary_fields_from_entries();
    core.prune_class_options();
    core.prune_feat_choices();
    ensure_class_detail(core, class_id);
    if core.builder.class_id.is_some() {
        let _ = core.save_draft();
        core.refresh_progression_manifest();
    }
    true
}

/// Add `class` as an extra multiclass entry at level 1 (respects the level cap
/// and the 2014/2024 rule through `add_multiclass_entry`). Returns whether it
/// was added.
pub fn add_class_as_multiclass(core: &mut Core, class: &crate::models::Class) -> bool {
    ensure_class_detail(core, class.id);
    let entry = new_class_entry(core, class, 1);
    let name = entry.class_name.clone();
    match core.builder.add_multiclass_entry(entry) {
        Err(msg) => {
            core.status_msg = msg.to_string();
            false
        }
        Ok(()) => {
            core.builder.active_multiclass_index = core.builder.multiclass_entries.len() - 1;
            core.status_msg = format!("Added {name} at level 1. Use +/- to raise it.");
            if core.builder.class_id.is_some() {
                let _ = core.save_draft();
            }
            core.refresh_progression_manifest();
            true
        }
    }
}

/// Make entry `idx` the active class.
pub fn switch_active_class(core: &mut Core, idx: usize) {
    core.builder.active_multiclass_index = idx;
    if let Some(id) = core.builder.active_class_id() {
        ensure_class_detail(core, id);
    }
}

/// Remove the active secondary class (index > 0) and its class-specific choices.
/// Returns whether it was removed.
pub fn remove_active_secondary(core: &mut Core) -> bool {
    let idx = core.builder.active_multiclass_index;
    if idx == 0 {
        core.status_msg = "The primary class cannot be removed here.".to_string();
        return false;
    }
    let Some(entry) = core.builder.multiclass_entries.get(idx).cloned() else {
        return false;
    };
    core.builder.remove_multiclass_entry(entry.class_id);
    let class_slug = entry.class_name.to_ascii_lowercase();
    core.builder
        .structured_asi_choices
        .retain(|c| c.class_id != entry.class_id);
    core.builder.grant_choices.retain(|key, _| {
        !key.to_ascii_lowercase()
            .split(':')
            .any(|seg| seg == class_slug)
    });
    let class_feat_prefix = format!("feat:{}:", entry.class_id);
    core.builder
        .grant_choices
        .retain(|key, _| !key.starts_with(&class_feat_prefix));
    core.prune_feat_choices();
    core.builder.active_multiclass_index = 0;
    core.builder.sync_primary_fields_from_entries();
    if let Some(first) = core.builder.multiclass_entries.first().map(|e| e.class_id) {
        ensure_class_detail(core, first);
    }
    core.status_msg = format!("Removed {}.", entry.class_name);
    if core.builder.class_id.is_some() {
        let _ = core.save_draft();
        core.refresh_progression_manifest();
    }
    true
}

/// Remove the active secondary class. A class saved on the character is only
/// marked here; the DELETE runs on save. Returns whether it was removed.
pub fn try_remove_active_secondary(core: &mut Core) -> bool {
    let idx = core.builder.active_multiclass_index;
    if idx == 0 {
        core.status_msg = "The primary class cannot be removed here.".to_string();
        return false;
    }
    let Some(entry) = core.builder.multiclass_entries.get(idx).cloned() else {
        return false;
    };
    let saved = edit_baseline_level(core, entry.class_id).is_some();
    let removed = remove_active_secondary(core);
    if saved {
        core.status_msg = format!("{} will be removed on save.", entry.class_name);
    }
    removed
}

/// Name of the first class whose choices are incomplete, or `None` when every
/// entry (or the single highlighted class) is fulfilled.
///
/// `candidate` is the class the player is looking at. It counts while no class
/// is confirmed yet.
pub fn unfulfilled_choice_class(
    core: &Core,
    candidate: Option<&crate::models::Class>,
) -> Option<String> {
    let targets: Vec<(crate::models::Class, i32, i32, Option<i32>, bool)> =
        if core.builder.multiclass_entries.is_empty() {
            let class = candidate?.clone();
            vec![(
                class,
                core.builder.level,
                subclass_unlock_level(core),
                core.builder.subclass_id,
                true,
            )]
        } else {
            core.builder
                .multiclass_entries
                .iter()
                .enumerate()
                .filter_map(|(idx, e)| {
                    let class = core.classes.iter().find(|c| c.id == e.class_id)?.clone();
                    Some((
                        class,
                        e.level,
                        e.subclass_unlock_level,
                        e.subclass_id,
                        idx == 0,
                    ))
                })
                .collect()
        };

    for (class, level, unlock, subclass, primary) in targets {
        // Edit mode: a level the baseline already had was validated at creation.
        let baseline_level = edit_baseline_level(core, class.id);
        let baseline_covers_unlock = baseline_level.is_some_and(|b| b >= unlock);
        if level >= unlock && subclass.is_none() && !baseline_covers_unlock {
            return Some(class.name);
        }
        let rows = build_progression_rows(core, &class);
        for r in &rows {
            if r.level() > level {
                continue;
            }
            if crate::builder::submission::past_baseline_level(baseline_level, r.level()) {
                continue;
            }
            if let ProgressionRow::DecisionSlot {
                status,
                choice_type,
                ..
            } = r
            {
                let is_skill = choice_type.starts_with("skill_proficiency:");
                if is_skill && !primary {
                    continue;
                }
                if (is_skill
                    || *status == DecisionStatus::Pending
                    || *status == DecisionStatus::Partial)
                    && *status != DecisionStatus::Complete
                    && *status != DecisionStatus::Locked
                {
                    return Some(class.name.clone());
                }
            }
        }
    }
    None
}

// ── Core build function: merged chronological roadmap (Sources A + B + C) ────
//
// ALGORITHM (called once per render frame – kept allocation-light):
//
//  For each level 1..=20:
//    1. Collect manifest decision_points at this level  (Source C – MASTER TRUTH).
//    2. Collect static class features at this level     (Source A).
//    3. Collect subclass features at this level         (Source B).
//
//    4. For every manifest decision_point:
//         a. Emit a DecisionSlot row.
//         b. Record its choice_type so we can suppress the duplicate static row.
//
//    5. For every static class feature:
//         – SKIP if the feature's name is a known ASI/WM label AND the manifest
//           already produced a slot of that type at this level.
//           We use a name-set lookup (not interpret()) to avoid false negatives
//           from the interpreter's or-choice pre-emption bug.
//         – Otherwise emit a FeatureHeader row.
//
//    6. Emit subclass feature FeatureHeader rows (no suppression needed).
//    7. Emit subclass decision slot at the class's unlock level.
//
//  SYNTHETIC FALLBACK (manifest == None):
//    When the manifest has not been fetched yet we cannot know the real slot
//    statuses.  Instead of showing nothing, we scan Source A for features
//    whose names match well-known ASI/WM labels and emit Pending DecisionSlots
//    so the tree is never empty at levels 4/8/12/16/19.
//    The same name-based suppression still runs so we never double-render.
//
//  ORDER: rows are appended in level order within the outer 1..=20 loop →
//  the final Vec is already chronological.

// ── Feature name classifiers ──────────────────────────────────────────────────
// Used only for dedup-suppression of static class features when a manifest
// slot already covers the same level+type. Never used to *create* slots.

pub const ASI_FEATURE_NAMES: &[&str] = &["ability score improvement", "ability score increase"];

pub const WM_FEATURE_NAMES: &[&str] = &["weapon mastery", "weapon masteries"];

/// Slots that take an ability increase or a feat: the regular ASI and the
/// Epic Boon at level 19 (which gives +1 up to 30).
pub fn is_asi_like(choice_type: &str) -> bool {
    matches!(choice_type, "asi" | "epic_boon")
}

pub fn feature_choice_type(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if ASI_FEATURE_NAMES.iter().any(|n| lower.contains(n)) {
        return Some("asi");
    }
    if WM_FEATURE_NAMES.iter().any(|n| lower.contains(n)) {
        return Some("weapon_mastery");
    }
    // The "<Class> Subclass" header is the static label of the subclass choice.
    if lower.ends_with(" subclass") {
        return Some("subclass");
    }
    None
}

// ── Canonical ASI level fallback ──────────────────────────────────────────────
// Standard 5e 2024 ASI levels per class.  Used ONLY when the manifest has not
// been fetched yet AND the class features array does not already contain all
// the expected entries.
//
// Matching strips source-book suffixes like "[XPHB]", "[PHB]", etc. before
// comparing, so "Wizard [XPHB]" is normalised to "wizard" before the match.
pub fn strip_source_tag(name: &str) -> String {
    // Remove anything inside brackets at the end: "Wizard [XPHB]" → "wizard"
    let without_bracket = if let Some(idx) = name.rfind('[') {
        name[..idx].trim()
    } else {
        name.trim()
    };
    without_bracket.to_lowercase()
}

pub fn canonical_asi_levels(class_name: &str) -> &'static [i32] {
    let normalized = strip_source_tag(class_name);
    // Use contains() so partial matches like "eldritch knight" still hit "fighter"
    // when needed, but keep it specific enough to avoid false positives.
    if normalized.contains("fighter") {
        &[4, 6, 8, 12, 14, 16, 19]
    } else if normalized.contains("rogue") {
        &[4, 8, 10, 12, 16, 19]
    } else {
        &[4, 8, 12, 16, 19] // all other classes (Wizard, Paladin, Tamer, etc.)
    }
}

pub const ALL_SKILLS: [&str; 18] = [
    "Acrobatics",
    "Animal Handling",
    "Arcana",
    "Athletics",
    "Deception",
    "History",
    "Insight",
    "Intimidation",
    "Investigation",
    "Medicine",
    "Nature",
    "Perception",
    "Performance",
    "Persuasion",
    "Religion",
    "Sleight of Hand",
    "Stealth",
    "Survival",
];

// ── Skill-choice parser ───────────────────────────────────────────────────────
// Returns (count_to_choose, allowed_skill_names) from the class skill_choices JSON.
// Supports both 2014 (PHB) and 2024 (XPHB) schema variations.

pub fn parse_skill_choices(class: &crate::models::Class) -> (usize, Vec<String>) {
    let arr = match class.skill_choices.as_array() {
        Some(a) if !a.is_empty() => a,
        _ => return (0, Vec::new()),
    };
    let entry = &arr[0]; // classes have one skill-choice block

    // 1. Extract count (support the 2014 & 2024 formats)
    let choose_count = if let Some(n) = entry.get("choose").and_then(|v| v.as_u64()) {
        n as usize
    } else if let Some(choose_obj) = entry.get("choose").and_then(|v| v.as_object()) {
        choose_obj
            .get("count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize
    } else if let Some(n) = entry.get("count").and_then(|v| v.as_u64()) {
        n as usize
    } else {
        0
    };

    // 2. Extract the `from` array (can be at the entry root or inside a `choose` object)
    let from_array = entry.get("from").and_then(|v| v.as_array()).or_else(|| {
        entry
            .get("choose")
            .and_then(|v| v.as_object())
            .and_then(|obj| obj.get("from"))
            .and_then(|v| v.as_array())
    });

    let from: Vec<String> = from_array
        .map(|arr| {
            let mut list = Vec::new();
            for v in arr {
                let name_str = v
                    .as_str()
                    .or_else(|| v.get("name").and_then(|n| n.as_str()));
                if let Some(s) = name_str {
                    if s.eq_ignore_ascii_case("any") {
                        for &sk in &ALL_SKILLS {
                            if !list
                                .iter()
                                .any(|existing: &String| existing.eq_ignore_ascii_case(sk))
                            {
                                list.push(sk.to_string());
                            }
                        }
                    } else {
                        let formatted = title_case(s);
                        if !list.contains(&formatted) {
                            list.push(formatted);
                        }
                    }
                }
            }
            list
        })
        .unwrap_or_default();

    (choose_count, from)
}

// ── Core build function ───────────────────────────────────────────────────────
//
// PRIORITY ORDER for decision slots:
//   1. Manifest (authoritative, real server state)
//   2. Class features array (if it happens to contain ASI/WM entries)
//   3. Canonical fallback table (guarantees slots even with bad data)
//
// Static FeatureHeader rows are suppressed whenever a DecisionSlot of the
// same choice_type is being emitted for the same level, so there is never
// a dead label sitting above an interactive slot.
//
// Result is chronologically ordered because we iterate 1..=20 and append
// within each level.

/// Row of a Fighting Style, Invocation or Metamagic slot.
pub fn option_slot_row(
    core: &Core,
    class: &crate::models::Class,
    level: i32,
    slot: crate::builder::class_options::OptionSlot,
) -> ProgressionRow {
    let picks = core
        .builder
        .grant_choices
        .get(&slot.key)
        .cloned()
        .unwrap_or_default();
    let status = if level > class_current_level(core, class) {
        DecisionStatus::Locked
    } else if picks.len() >= slot.count {
        DecisionStatus::Complete
    } else if picks.is_empty() {
        DecisionStatus::Pending
    } else {
        DecisionStatus::Partial
    };
    ProgressionRow::DecisionSlot {
        level,
        choice_type: slot.kind.slug().to_string(),
        status,
        required_count: slot.count as i32,
        current_count: picks.len() as i32,
        descriptions: picks,
        grant_key: Some(slot.key),
        label: slot.kind.label().to_string(),
    }
}

pub fn build_progression_rows(core: &Core, class: &crate::models::Class) -> Vec<ProgressionRow> {
    let detail_loaded = core.class_detail.as_ref().map(|d| d.class.id) == Some(class.id);

    // ── Source A: static class features ──────────────────────────────────────
    let class_features: Vec<crate::models::compendium::ClassFeature> = if detail_loaded {
        core.class_detail
            .as_ref()
            .map(|d| d.features.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // ── Source B: subclass features ──────────────────────────────────────────
    let subclass_features: Vec<crate::models::compendium::SubclassFeature> = if detail_loaded {
        subclass_id_for_class(core, class.id)
            .and_then(|sc_id| {
                core.class_detail.as_ref().and_then(|d| {
                    d.subclasses
                        .iter()
                        .find(|s| s.subclass.id == sc_id)
                        .map(|s| s.features.clone())
                })
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // ── Source C: manifest (master truth) ────────────────────────────────────
    let manifest = core.builder.progression_manifest.as_ref();

    // Pre-group manifest decision_points by level for O(1) per-level access.
    let mut manifest_by_level: std::collections::HashMap<i32, Vec<&crate::models::DecisionPoint>> =
        std::collections::HashMap::new();
    if let Some(m) = manifest {
        for dp in m
            .decision_points
            .iter()
            .filter(|dp| dp_belongs_to_class(dp, class))
        {
            manifest_by_level.entry(dp.level).or_default().push(dp);
        }
    }

    // ── Synthetic decision slots (manifest not yet fetched) ───────────────────
    // Built once, outside the loop.  Priority:
    //   a) Scan class features for ASI/WM names (covers classes that do list them)
    //   b) Fill any still-missing ASI levels from the canonical table
    // Result: Vec<(level, choice_type)> deduplicated by (level, type).
    let synthetic_slots: Vec<(i32, &'static str)> = if manifest.is_none() {
        let mut slots: Vec<(i32, &'static str)> = Vec::new();

        // a) From class features
        for f in class_features.iter().filter(|f| !f.is_subclass_gate) {
            if let Some(ct) = feature_choice_type(&f.name)
                && !slots.iter().any(|(l, t)| *l == f.level && *t == ct)
            {
                slots.push((f.level, ct));
            }
        }

        // b) Canonical ASI levels – fill gaps not covered by class features
        for &lvl in canonical_asi_levels(&class.name) {
            if !slots.iter().any(|(l, t)| *l == lvl && *t == "asi") {
                slots.push((lvl, "asi"));
            }
        }

        slots
    } else {
        Vec::new()
    };

    // ── Per-level slot coverage sets ──────────────────────────────────────────
    // Which choice_types does the current slot source cover at each level?
    // Used to suppress duplicate static FeatureHeader rows.
    // Built as a closure to keep the loop body clean.
    let covered_at = |lvl: i32| -> std::collections::HashSet<&str> {
        if manifest.is_some() {
            manifest_by_level
                .get(&lvl)
                .map(|dps| dps.iter().map(|dp| dp.choice_type.as_str()).collect())
                .unwrap_or_default()
        } else {
            synthetic_slots
                .iter()
                .filter(|(l, _)| *l == lvl)
                .map(|(_, ct)| *ct)
                .collect()
        }
    };

    let unlock_lvl = match core
        .builder
        .multiclass_entries
        .iter()
        .find(|e| e.class_id == class.id)
    {
        Some(entry) => entry.subclass_unlock_level,
        None => subclass_unlock_level(core),
    };
    let mut rows: Vec<ProgressionRow> = Vec::new();

    for lvl in 1i32..=20 {
        let covered = covered_at(lvl);

        // ── Source A: static features, dedup-suppressed ───────────────────────
        for f in class_features
            .iter()
            .filter(|f| f.level == lvl && !f.is_subclass_gate)
        {
            // If a manifest/synthetic slot already covers this choice_type at
            // this level, skip the dead static label – the slot row below is
            // the canonical interactive replacement.
            if let Some(ct) = feature_choice_type(&f.name)
                && covered.contains(ct)
            {
                continue;
            }
            // The "<Class> Subclass" label duplicates a manifest subclass decision
            // at the same level (the decision row carries the same title).
            if f.name.ends_with(" Subclass")
                && manifest_by_level.get(&lvl).is_some_and(|dps| {
                    dps.iter().any(|dp| {
                        dp.choice_type.contains("subclass") || dp.name.ends_with("Subclass")
                    })
                })
            {
                continue;
            }
            let desc = f
                .entries
                .as_ref()
                .map(|e| crate::models::compendium::json_array_to_text(e))
                .unwrap_or_default();
            rows.push(ProgressionRow::FeatureHeader {
                level: lvl,
                name: f.name.clone(),
                description: desc,
                source: "class".to_string(),
            });
            if let Some(slot) = core.feature_option_slot(class, lvl, &f.name) {
                rows.push(option_slot_row(core, class, lvl, slot));
            }

            // A class feature can grant Expertise (e.g. Wizard Scholar at 2).
            // The slot sits directly under its feature so the tree shows what
            // the feature actually asks for.
            if let Some(grant) = crate::models::expertise::grant_for(&class.name, lvl)
                && grant.feature_name.eq_ignore_ascii_case(&f.name)
                && manifest.is_none()
            {
                let chosen = core.builder.expertise_choice.clone();
                let (status, descs, cur) = match chosen {
                    Some(ref s) => (DecisionStatus::Complete, vec![s.clone()], 1),
                    None => (DecisionStatus::Pending, vec![], 0),
                };
                rows.push(ProgressionRow::DecisionSlot {
                    level: lvl,
                    choice_type: "expertise".to_string(),
                    status,
                    required_count: grant.choose as i32,
                    current_count: cur,
                    descriptions: descs,
                    grant_key: None,
                    label: "Expertise".to_string(),
                });
            }
        }

        // ── Eldritch Invocations: counted by the class table ──────────────────
        if let Some(slot) = core.invocation_slot(class, lvl) {
            rows.push(option_slot_row(core, class, lvl, slot));
        }

        // ── Source B: subclass features ───────────────────────────────────────
        for sf in subclass_features.iter().filter(|sf| sf.level == lvl) {
            let desc = {
                let mut combined = sf.entries.clone().unwrap_or_default();
                if let Some(hdr) = &sf.header {
                    combined.insert(0, hdr.clone());
                }
                crate::models::compendium::json_array_to_text(&combined)
            };
            rows.push(ProgressionRow::FeatureHeader {
                level: lvl,
                name: sf.name.clone(),
                description: desc,
                source: "subclass".to_string(),
            });
            if let Some(slot) = core.feature_option_slot(class, lvl, &sf.name) {
                rows.push(option_slot_row(core, class, lvl, slot));
            }
        }

        // ── Skill proficiency slots at Level 1 ───────────────────────────────
        // Injected for every class that has skill_choices. The count and
        // allowed list come from the class JSON; choices already made are in
        // core.builder.skill_choices. Slots beyond what the character has
        // chosen show as Pending; filled ones show as Complete.
        if lvl == 1 && is_primary_class(core, class.id) {
            let (choose, _from) = parse_skill_choices(class);
            for slot in 0..choose {
                // An empty text is a slot the player skipped, not a choice.
                let chosen = core
                    .builder
                    .skill_choices
                    .get(slot)
                    .filter(|s| !s.trim().is_empty())
                    .cloned();
                let (status, descs, cur) = match chosen {
                    Some(skill) => (DecisionStatus::Complete, vec![skill], 1),
                    None => (DecisionStatus::Pending, vec![], 0),
                };
                let (status, descs, cur) = apply_past_fallback(
                    edit_baseline_level(core, class.id).is_some(),
                    status,
                    descs,
                    cur,
                );
                rows.push(ProgressionRow::DecisionSlot {
                    level: 1,
                    choice_type: format!("skill_proficiency:{}", slot),
                    status,
                    required_count: 1,
                    current_count: cur,
                    descriptions: descs,
                    grant_key: None,
                    label: "Skill proficiency".to_string(),
                });
            }
        }

        // ── Subclass decision slot ────────────────────────────────────────────
        let manifest_types_here: Vec<&str> = manifest_by_level
            .get(&lvl)
            .map(|dps| dps.iter().map(|dp| dp.choice_type.as_str()).collect())
            .unwrap_or_default();
        if lvl == unlock_lvl && needs_synthetic_subclass_row(&manifest_types_here) {
            let sc_id = subclass_id_for_class(core, class.id);
            let sc_name = sc_id.and_then(|id| {
                core.class_detail
                    .as_ref()
                    .and_then(|d| d.subclasses.iter().find(|s| s.subclass.id == id))
                    .map(|s| s.subclass.name.clone())
            });
            let (status, descs, cur) = match sc_id {
                Some(_) => (
                    DecisionStatus::Complete,
                    vec![sc_name.unwrap_or_else(|| "Subclass chosen".to_string())],
                    1,
                ),
                None => (DecisionStatus::Pending, vec![], 0),
            };
            rows.push(ProgressionRow::DecisionSlot {
                level: lvl,
                choice_type: "subclass".to_string(),
                status,
                required_count: 1,
                current_count: cur,
                descriptions: descs,
                grant_key: None,
                label: "Subclass".to_string(),
            });
        }

        // ── Source C (authoritative): manifest decision_points ────────────────
        if let Some(dps) = manifest_by_level.get(&lvl) {
            let cls_level = class_current_level(core, class);
            for dp in dps.iter() {
                let (status, descs, cur_count) = if dp.level > cls_level {
                    (DecisionStatus::Locked, Vec::new(), 0)
                } else if let Some(gk) = dp.grant_key.as_deref()
                    && dp.choice_type != "asi"
                    && dp.choice_type != "epic_boon"
                {
                    grant_slot_status(core, dp, gk)
                } else {
                    let (status, descs) = if is_asi_like(&dp.choice_type)
                        && (dp.status == DecisionStatus::Pending || dp.current_choices.is_empty())
                    {
                        if let Some(choice) = core.builder.asi_choices.get(&lvl) {
                            (DecisionStatus::Complete, vec![choice.clone()])
                        } else {
                            (
                                dp.status,
                                dp.current_choices
                                    .iter()
                                    .map(|c| c.description.clone())
                                    .collect(),
                            )
                        }
                    } else if dp.choice_type == "weapon_mastery"
                        && (dp.status == DecisionStatus::Pending || dp.current_choices.is_empty())
                    {
                        if !core.builder.weapon_mastery_choices.is_empty() {
                            (
                                DecisionStatus::Complete,
                                core.builder.weapon_mastery_choices.clone(),
                            )
                        } else {
                            (
                                dp.status,
                                dp.current_choices
                                    .iter()
                                    .map(|c| c.description.clone())
                                    .collect(),
                            )
                        }
                    } else {
                        (
                            dp.status,
                            dp.current_choices
                                .iter()
                                .map(|c| c.description.clone())
                                .collect(),
                        )
                    };
                    let cur_count = if status == DecisionStatus::Complete
                        && descs.len() > dp.current_choices.len()
                    {
                        descs.len() as i32
                    } else {
                        dp.current_choices.len() as i32
                    };
                    (status, descs, cur_count)
                };
                let (status, descs, cur_count) = apply_past_fallback(
                    crate::builder::submission::past_baseline_level(
                        edit_baseline_level(core, class.id),
                        dp.level,
                    ),
                    status,
                    descs,
                    cur_count,
                );

                rows.push(ProgressionRow::DecisionSlot {
                    level: lvl,
                    choice_type: dp.choice_type.clone(),
                    status,
                    required_count: dp.required_count,
                    current_count: cur_count,
                    descriptions: descs,
                    grant_key: dp.grant_key.clone(),
                    label: if dp.name.is_empty() {
                        dp.choice_type.clone()
                    } else {
                        dp.name.clone()
                    },
                });
            }
        } else if manifest.is_none() {
            // ── Synthetic fallback ────────────────────────────────────────────
            for (_, ct) in synthetic_slots.iter().filter(|(l, _)| *l == lvl) {
                let (status, descs, cur) = match *ct {
                    "asi" => {
                        if let Some(choice) = core.builder.asi_choices.get(&lvl) {
                            (DecisionStatus::Complete, vec![choice.clone()], 1)
                        } else {
                            (DecisionStatus::Pending, vec![], 0)
                        }
                    }
                    "weapon_mastery" => {
                        if !core.builder.weapon_mastery_choices.is_empty() {
                            (
                                DecisionStatus::Complete,
                                core.builder.weapon_mastery_choices.clone(),
                                core.builder.weapon_mastery_choices.len() as i32,
                            )
                        } else {
                            (DecisionStatus::Pending, vec![], 0)
                        }
                    }
                    _ => (DecisionStatus::Pending, vec![], 0),
                };
                rows.push(ProgressionRow::DecisionSlot {
                    level: lvl,
                    choice_type: ct.to_string(),
                    status,
                    required_count: 1,
                    current_count: cur,
                    descriptions: descs,
                    grant_key: None,
                    label: ct.to_string(),
                });
            }
        }
    }

    // ── Source D: picks that a feat taken at an ASI level asks for ───────────
    // They sit right after the ASI row of their level, so Tab waits for them.
    let mut with_feats = Vec::with_capacity(rows.len());
    for row in rows {
        let asi_level = match &row {
            ProgressionRow::DecisionSlot {
                level, choice_type, ..
            } if is_asi_like(choice_type) => Some(*level),
            _ => None,
        };
        with_feats.push(row);
        if let Some(level) = asi_level {
            for choice in core.feat_choices(crate::builder::feat_choices::FeatSource::Asi {
                class_id: class.id,
                level,
            }) {
                let cur = choice.picks.len() as i32;
                let status = if level > class_current_level(core, class) {
                    DecisionStatus::Locked
                } else if choice.is_complete() {
                    DecisionStatus::Complete
                } else if choice.picks.is_empty() {
                    DecisionStatus::Pending
                } else {
                    DecisionStatus::Partial
                };
                let label = choice.counted_label();
                with_feats.push(ProgressionRow::DecisionSlot {
                    level,
                    choice_type: "feat_choice".to_string(),
                    status,
                    required_count: choice.count as i32,
                    current_count: cur,
                    descriptions: choice.picks,
                    grant_key: Some(choice.key),
                    label,
                });
            }
        }
    }
    with_feats
}

/// Convert an ASCII identifier like "intelligence" → "Intelligence".
pub fn title_case(s: &str) -> String {
    for &known in &ALL_SKILLS {
        if known.eq_ignore_ascii_case(s) {
            return known.to_string();
        }
    }
    s.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                None => String::new(),
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn format_level_header_text(b: &crate::builder::state::BuilderState) -> String {
    let total = b.total_builder_level();
    let base = if b.multiclass_entries.is_empty() {
        format!("{total}")
    } else {
        let breakdown = b
            .multiclass_entries
            .iter()
            .map(|e| format!("{} {}", e.class_name, e.level))
            .collect::<Vec<_>>()
            .join(" / ");
        format!("{total} ({breakdown})")
    };
    if b.exceeds_standard_level_cap() {
        format!("{base} (!>20)")
    } else {
        base
    }
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn test_parse_skill_choices_returns_count_and_options() {
        let class: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 1,
            "name": "Rogue",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [{"choose": 2, "from": ["acrobatics", "history", "insight"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices(&class);
        assert_eq!(count, 2);
        assert_eq!(options, vec!["Acrobatics", "History", "Insight"]); // title_case diterapkan
    }

    #[test]
    fn test_parse_skill_choices_legacy_2014() {
        let class: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 1,
            "name": "Rogue",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [{"choose": 2, "from": ["arcana", "history"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices(&class);
        assert_eq!(count, 2);
        assert_eq!(options, vec!["Arcana", "History"]);
    }

    #[test]
    fn test_parse_skill_choices_xphb_2024() {
        let class: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 4,
            "name": "Wizard",
            "source_slug": "xphb",
            "hit_die": 6,
            "skill_choices": [{
                "choose": {
                    "count": 2,
                    "from": ["arcana", "history", "insight", "investigation"]
                }
            }],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices(&class);
        assert_eq!(count, 2);
        assert_eq!(
            options,
            vec!["Arcana", "History", "Insight", "Investigation"]
        );
    }

    #[test]
    fn test_parse_skill_choices_empty() {
        let class: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 2,
            "name": "Test",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices(&class);
        assert_eq!(count, 0);
        assert!(options.is_empty());
    }

    #[test]
    fn test_parse_skill_choices_from_object_items() {
        let class: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 3,
            "name": "Fighter",
            "source_slug": "phb",
            "hit_die": 10,
            "skill_choices": [{"choose": 1, "from": [{"name": "athletics"}, "perception"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices(&class);
        assert_eq!(count, 1);
        assert_eq!(options, vec!["Athletics", "Perception"]);
    }

    #[test]
    fn test_parse_skill_choices_any_expands_to_all_skills() {
        let class: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 5,
            "name": "Bard",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [{"choose": 3, "from": ["any"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices(&class);
        assert_eq!(count, 3);
        assert_eq!(options.len(), 18);
        assert!(options.contains(&"Arcana".to_string()));
        assert!(options.contains(&"Stealth".to_string()));
    }
}

#[cfg(test)]
mod edit_view_tests {
    use super::*;
    use crate::models::character::DecisionStatus;

    #[test]
    fn synthetic_subclass_row_is_skipped_when_manifest_has_one() {
        assert!(!needs_synthetic_subclass_row(&["subclass", "asi"]));
        assert!(needs_synthetic_subclass_row(&["asi"]));
        assert!(needs_synthetic_subclass_row(&[]));
    }

    #[test]
    fn past_edit_slot_without_a_pick_is_set_at_creation_and_complete() {
        let (status, descs, cur) =
            apply_past_fallback(true, DecisionStatus::Pending, Vec::new(), 0);
        assert_eq!(status, DecisionStatus::Complete);
        assert_eq!(descs, vec!["(set at creation)".to_string()]);
        assert_eq!(cur, 1);
        // Not covered by the baseline (or Create mode): untouched.
        let (status, descs, _) = apply_past_fallback(false, DecisionStatus::Pending, Vec::new(), 0);
        assert_eq!(status, DecisionStatus::Pending);
        assert!(descs.is_empty());
    }
}

#[cfg(test)]
mod subclass_header_tests {
    use super::*;

    #[test]
    fn subclass_title_header_maps_to_the_subclass_choice() {
        assert_eq!(feature_choice_type("Wizard Subclass"), Some("subclass"));
        assert_eq!(feature_choice_type("Subclass Feature"), None);
    }
}

#[cfg(test)]
mod feat_row_tests {
    use super::*;
    use crate::builder::state::BuilderAsiChoice;
    use crate::models::character::DecisionStatus;
    use serde_json::json;

    /// A Wizard at level 4 with a Skilled feat at its ASI. The subclass is
    /// unlocked later (level 5), so it does not block the check.
    fn wizard_with_skilled(manifest: bool) -> Core {
        crate::test_env::ensure();
        let rt: &'static tokio::runtime::Runtime =
            Box::leak(Box::new(tokio::runtime::Runtime::new().expect("runtime")));
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.classes = vec![
            serde_json::from_value(json!({
                "id": 7, "name": "Wizard", "source_slug": "XPHB", "hit_die": 6,
                "skill_choices": [{"choose": 2, "from": ["arcana", "history", "investigation"]}],
                "starting_equipment": {}
            }))
            .expect("wizard"),
        ];
        core.all_feats = vec![
            serde_json::from_value(json!({
                "id": 1, "name": "Skilled", "source_id": 1, "source_slug": "XPHB",
                "prerequisite": null, "ability": null, "entries": [], "has_uses": false
            }))
            .expect("feat"),
        ];
        core.builder.multiclass_entries = vec![crate::builder::state::BuilderClassEntry {
            class_id: 7,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level: 4,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 5,
        }];
        core.builder.sync_primary_fields_from_entries();
        core.builder.level = 4;
        core.builder.skill_choices = vec!["History".into(), "Arcana".into()];
        core.builder.structured_asi_choices.push(BuilderAsiChoice {
            class_id: 7,
            level: 4,
            bumps: [0; 6],
            feat_id: Some(1),
            label: "Skilled".into(),
        });
        core.builder.asi_choices.insert(4, "Skilled".into());
        if manifest {
            core.builder.progression_manifest = Some(
                serde_json::from_value(json!({
                    "character_id": "00000000-0000-0000-0000-000000000000",
                    "total_level": 4,
                    "class_name": "Wizard",
                    "class_source": "XPHB",
                    "decision_points": [{
                        "name": "Ability Score Improvement", "level": 4,
                        "choice_type": "asi", "required_count": 1,
                        "current_choices": [], "status": "pending",
                        "grant_key": null, "class_name": "Wizard",
                        "source_slug": "XPHB", "subclass_short_name": null,
                        "options": null
                    }]
                }))
                .expect("manifest"),
            );
        }
        core
    }

    fn wizard_rows(core: &Core) -> Vec<ProgressionRow> {
        let class = core.classes[0].clone();
        build_progression_rows(core, &class)
    }

    /// The row right after the level-4 ASI row must be the feat's choice.
    fn assert_feat_row_follows_asi(core: &Core, slot_type: &str) {
        let rows = wizard_rows(core);
        let at = rows
            .iter()
            .position(|r| {
                matches!(r, ProgressionRow::DecisionSlot { level: 4, choice_type, .. }
                    if choice_type == slot_type)
            })
            .expect("asi row");
        match rows.get(at + 1) {
            Some(ProgressionRow::DecisionSlot {
                level,
                choice_type,
                status,
                ..
            }) => {
                assert_eq!(*level, 4);
                assert_eq!(choice_type, "feat_choice");
                assert_eq!(*status, DecisionStatus::Pending);
            }
            other => panic!("expected the feat row after the asi row, got {other:?}"),
        }
    }

    #[test]
    fn the_feat_row_follows_its_asi_row_without_a_manifest() {
        assert_feat_row_follows_asi(&wizard_with_skilled(false), "asi");
    }

    #[test]
    fn the_feat_row_follows_its_asi_row_with_a_manifest() {
        assert_feat_row_follows_asi(&wizard_with_skilled(true), "asi");
    }

    #[test]
    fn the_class_is_held_until_the_feat_is_finished() {
        let mut core = wizard_with_skilled(false);
        assert_eq!(
            unfulfilled_choice_class(&core, None).as_deref(),
            Some("Wizard")
        );
        core.builder.grant_choices.insert(
            "feat:7:4:skilltool".into(),
            vec!["Stealth".into(), "Insight".into(), "Athletics".into()],
        );
        assert_eq!(unfulfilled_choice_class(&core, None), None);
    }

    #[test]
    fn an_epic_boon_slot_is_an_asi_slot() {
        let mut core = wizard_with_skilled(false);
        core.builder.progression_manifest = Some(
            serde_json::from_value(json!({
                "character_id": "00000000-0000-0000-0000-000000000000",
                "total_level": 4,
                "class_name": "Wizard",
                "class_source": "XPHB",
                "decision_points": [{
                    "name": "Epic Boon", "level": 4,
                    "choice_type": "epic_boon", "required_count": 1,
                    "current_choices": [], "status": "pending",
                    "grant_key": null, "class_name": "Wizard",
                    "source_slug": "XPHB", "subclass_short_name": null,
                    "options": null
                }]
            }))
            .expect("manifest"),
        );
        assert_feat_row_follows_asi(&core, "epic_boon");
        assert!(is_asi_like("epic_boon"));
        assert!(!is_asi_like("weapon_mastery"));
    }
}

#[cfg(test)]
mod expertise_rule_tests {
    use super::*;
    use crate::models::character::DecisionStatus;
    use crate::models::grant_picker::GrantPicker;

    fn expertise_dp(gk: &str) -> crate::models::DecisionPoint {
        crate::models::DecisionPoint {
            name: "Expertise".into(),
            level: 3,
            choice_type: "expertise".into(),
            required_count: 1,
            current_choices: Vec::new(),
            status: DecisionStatus::Pending,
            grant_key: Some(gk.into()),
            class_name: Some("Tactician".into()),
            source_slug: Some("TacticianR20".into()),
            subclass_short_name: None,
            options: None,
        }
    }

    fn app_with_skills(skills: &[&str]) -> Core {
        crate::test_env::ensure();
        let rt: &'static tokio::runtime::Runtime =
            Box::leak(Box::new(tokio::runtime::Runtime::new().expect("runtime")));
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.builder.skill_choices = skills.iter().map(|s| s.to_string()).collect();
        core
    }

    /// A Wizard at level 1 whose class asks for two skills.
    fn skill_class_core(skills: &[&str]) -> Core {
        let mut core = app_with_skills(skills);
        core.classes =
            vec![serde_json::from_value(serde_json::json!({
            "id": 7, "name": "Wizard", "source_slug": "XPHB", "hit_die": 6,
            "skill_choices": [{"choose": 2, "from": ["arcana", "history", "investigation"]}],
            "starting_equipment": {}
        }))
        .expect("wizard fixture")];
        core.builder.multiclass_entries = vec![crate::builder::state::BuilderClassEntry {
            class_id: 7,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level: 1,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        }];
        core.builder.sync_primary_fields_from_entries();
        core
    }

    /// Status and chosen text of skill slot `n`, as the progression shows it.
    fn skill_slot(core: &Core, n: usize) -> (DecisionStatus, i32, Vec<String>) {
        let class = core.classes[0].clone();
        build_progression_rows(core, &class)
            .into_iter()
            .find_map(|row| match row {
                ProgressionRow::DecisionSlot {
                    choice_type,
                    status,
                    current_count,
                    descriptions,
                    ..
                } if choice_type == format!("skill_proficiency:{n}") => {
                    Some((status, current_count, descriptions))
                }
                _ => None,
            })
            .expect("skill slot")
    }

    #[test]
    fn an_empty_skill_slot_is_still_pending() {
        let core = skill_class_core(&["", "Arcana"]);
        let (status, count, descriptions) = skill_slot(&core, 0);
        assert_eq!(status, DecisionStatus::Pending);
        assert_eq!(count, 0);
        assert!(descriptions.is_empty());
        assert_eq!(skill_slot(&core, 1).0, DecisionStatus::Complete);
        assert_eq!(
            unfulfilled_choice_class(&core, None).as_deref(),
            Some("Wizard")
        );
    }

    #[test]
    fn two_filled_skill_slots_are_complete() {
        let core = skill_class_core(&["History", "Arcana"]);
        let (first, _, first_text) = skill_slot(&core, 0);
        let (second, _, second_text) = skill_slot(&core, 1);
        assert_eq!(first, DecisionStatus::Complete);
        assert_eq!(first_text, vec!["History".to_string()]);
        assert_eq!(second, DecisionStatus::Complete);
        assert_eq!(second_text, vec!["Arcana".to_string()]);
    }

    const GK: &str = "class:tacticianr20:tactician:expertise:3:expertise";

    #[test]
    fn non_proficient_option_shows_suffix_but_commit_stores_plain_name() {
        let mut core = app_with_skills(&["Investigation"]);
        let dp = expertise_dp(GK);
        let options = expertise_options(&core, &dp, GK);
        let arcana = options
            .iter()
            .find(|o| plain_grant_name(o) == "Arcana")
            .expect("Arcana offered")
            .clone();
        assert_eq!(arcana, "Arcana (not proficient yet)");
        let investigation = options
            .iter()
            .find(|o| plain_grant_name(o) == "Investigation");
        assert_eq!(
            investigation.map(|s| s.as_str()),
            Some("Investigation"),
            "proficient skill has no suffix"
        );

        let mut picker = GrantPicker::from_decision_point(&dp, options.clone());
        picker.cursor = options.iter().position(|o| *o == arcana).unwrap();
        picker.toggle_current();
        crate::builder::grants::commit_grant_picker(&mut core, picker);
        assert_eq!(
            core.builder.grant_choices.get(GK),
            Some(&vec!["Arcana".to_string()])
        );
    }

    #[test]
    fn expertise_gap_blocks_save_until_skill_is_proficient() {
        let mut core = app_with_skills(&[]);
        core.builder
            .grant_choices
            .insert(GK.into(), vec!["Arcana".into()]);
        assert_eq!(expertise_proficiency_gap(&core).as_deref(), Some("Arcana"));
        core.builder.background_skill_replacements = vec!["Arcana".into()];
        assert_eq!(expertise_proficiency_gap(&core), None);
    }

    #[test]
    fn expertise_gap_reads_legacy_single_expertise_choice() {
        let mut core = app_with_skills(&[]);
        core.builder.expertise_choice = Some("History".into());
        assert_eq!(expertise_proficiency_gap(&core).as_deref(), Some("History"));
    }
}
