use crate::app::App;
use crate::models::{DecisionStatus, app_state::CharacterCreationStep};
use crate::theme;
use crate::ui::builder::widgets::{
    list_highlight_style, render_builder_search_bar, render_detail_container,
    render_list_container, split_builder_layout,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap},
};

// ── Data model ────────────────────────────────────────────────────────────────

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

// ── Manifest refresh ──────────────────────────────────────────────────────────

pub fn refresh_progression_manifest(app: &mut App) {
    app.refresh_progression_manifest();
}

// ── Helper: resolve subclass unlock level ────────────────────────────────────

/// Skills the player is already proficient in, from every source the builder
/// records: class slots, species, feats and the background's fixed grants.
fn proficient_skill_names(app: &App) -> Vec<String> {
    proficient_skill_names_pub(app)
}

/// Public wrapper for [`proficient_skill_names`] so the expertise modal in
/// `ui::builder::mod` can share the exact same canonical source.
pub fn proficient_skill_names_pub(app: &App) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in &app.builder.skill_choices {
        if !s.is_empty() {
            out.push(s.clone());
        }
    }
    if let Some(ref s) = app.builder.race_skill_choice {
        out.push(s.clone());
    }
    if let Some(ref s) = app.builder.keen_senses_choice {
        out.push(s.clone());
    }
    out.extend(app.builder.feat_skill_choices.iter().cloned());
    out.extend(app.builder.background_skill_replacements.iter().cloned());
    for (gk, picks) in &app.builder.grant_choices {
        if gk.ends_with(":skill") || gk.as_str() == crate::app::species_options::SKILL_KEY {
            out.extend(picks.iter().cloned());
        }
    }
    // Skills saved on the character count as proficient while editing.
    if let crate::models::app_state::BuilderMode::Edit { baseline, .. } = &app.builder.mode {
        out.extend(
            baseline
                .proficiencies
                .iter()
                .filter(|p| p.category == "skill")
                .map(|p| p.name.clone()),
        );
    }
    // Background fixed skills (e.g. {"arcana": true}) count as proficient.
    if let Some(bg) = app
        .builder
        .bg_id
        .and_then(|id| app.backgrounds.iter().find(|b| b.id == id))
    {
        out.extend(crate::ui::builder::step_background::format_mechanic_list(
            &bg.skill_proficiencies,
        ));
    }
    // Canonicalise to the 18 standard skills; drop anything else.
    out.into_iter()
        .filter_map(|s| crate::app::submission::canonical_skill(&s).map(|c| c.to_string()))
        .collect()
}

const STANDARD_LANGUAGES: [&str; 18] = [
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

const SCHOLAR_SKILLS: [&str; 6] = [
    "Arcana",
    "History",
    "Investigation",
    "Medicine",
    "Nature",
    "Religion",
];

/// Weapons that carry a Mastery property (used when the compendium is empty).
const MASTERY_WEAPON_FALLBACK: [&str; 28] = [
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
fn dp_belongs_to_class(dp: &crate::models::DecisionPoint, class: &crate::models::Class) -> bool {
    dp.class_name
        .as_deref()
        .map(|n| n.eq_ignore_ascii_case(&class.name))
        .unwrap_or(true)
}

/// Level the class has reached: its multiclass entry when present, otherwise
/// the builder's overall level (single-class builds).
fn class_current_level(app: &App, class: &crate::models::Class) -> i32 {
    app.builder
        .multiclass_entries
        .iter()
        .find(|e| e.class_id == class.id)
        .map(|e| e.level)
        .unwrap_or(app.builder.level)
}

/// String entries of a decision point's `options` array, if it has one.
fn dp_string_options(dp: &crate::models::DecisionPoint) -> Option<Vec<String>> {
    let arr = dp.options.as_ref()?.as_array()?;
    let out: Vec<String> = arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Live status of a grant-backed slot from the local picks, falling back to
/// the backend's view of the decision point when nothing is picked locally.
fn grant_slot_status(
    app: &App,
    dp: &crate::models::DecisionPoint,
    gk: &str,
) -> (DecisionStatus, Vec<String>, i32) {
    let required = dp.required_count.max(0) as usize;
    if let Some(picks) = app.builder.grant_choices.get(gk).filter(|p| !p.is_empty()) {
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
fn other_grant_picks(app: &App, gk: &str, suffix: &str) -> Vec<String> {
    app.builder
        .grant_choices
        .iter()
        .filter(|(k, _)| k.as_str() != gk && k.ends_with(suffix))
        .flat_map(|(_, v)| v.iter().cloned())
        .collect()
}

fn language_options(app: &App, gk: &str) -> Vec<String> {
    let taken: Vec<String> = app
        .builder
        .chosen_languages
        .iter()
        .cloned()
        .chain(other_grant_picks(app, gk, ":language"))
        .collect();
    STANDARD_LANGUAGES
        .iter()
        .filter(|l| !taken.iter().any(|t| t.eq_ignore_ascii_case(l)))
        .map(|l| l.to_string())
        .collect()
}

fn weapon_mastery_options(app: &App, gk: &str) -> Vec<String> {
    let mut names: Vec<String> = app
        .filtered_mastery_weapons()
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
    let taken = other_grant_picks(app, gk, ":weapon_mastery");
    names
        .into_iter()
        .filter(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n)))
        .collect()
}

fn skill_options(app: &App, dp: &crate::models::DecisionPoint, gk: &str) -> Vec<String> {
    let own: Vec<String> = app
        .builder
        .grant_choices
        .get(gk)
        .cloned()
        .unwrap_or_default();
    let proficient = proficient_skill_names_pub(app);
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
fn expertise_options(app: &App, dp: &crate::models::DecisionPoint, gk: &str) -> Vec<String> {
    let base: Vec<String> = if let Some(allowed) = dp_string_options(dp) {
        allowed.iter().map(|s| title_case(s)).collect()
    } else if gk.contains("wizard:scholar") {
        SCHOLAR_SKILLS.iter().map(|s| s.to_string()).collect()
    } else {
        ALL_STANDARD_SKILLS.iter().map(|s| s.to_string()).collect()
    };
    let mut taken = other_grant_picks(app, gk, ":expertise");
    taken.extend(app.builder.expertise_choice.iter().cloned());
    let proficient = proficient_skill_names_pub(app);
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
pub fn expertise_proficiency_gap(app: &App) -> Option<String> {
    let proficient = proficient_skill_names_pub(app);
    let picks = app
        .builder
        .grant_choices
        .iter()
        .filter(|(k, _)| k.ends_with(":expertise"))
        .flat_map(|(_, v)| v.iter().cloned())
        .chain(app.builder.expertise_choice.iter().cloned());
    picks
        .map(|s| plain_grant_name(&s).to_string())
        .find(|s| !proficient.iter().any(|p| p.eq_ignore_ascii_case(s)))
}

/// Opens the generic grant picker for a manifest grant slot. Sets a status
/// message and leaves the picker closed when there is nothing to choose.
fn open_grant_picker(app: &mut App, gk: &str, choice_type: &str, label: &str) {
    let dp = app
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
        app.status_msg = "This choice is no longer in the progression manifest.".to_string();
        return;
    };
    let options = match choice_type {
        "weapon_mastery" => weapon_mastery_options(app, gk),
        "language" => language_options(app, gk),
        "skill" | "skill_proficiency" => skill_options(app, &dp, gk),
        "expertise" => expertise_options(app, &dp, gk),
        "tool" => dp_string_options(&dp).unwrap_or_default(),
        _ => Vec::new(),
    };
    if options.is_empty() {
        app.status_msg = if choice_type == "expertise" {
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
    picker.selected = app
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
    app.builder.active_grant_picker = Some(picker.with_cursor_on_selection());
}

/// Eligible expertise picks: allowed list ∩ already proficient.
///
/// The class is resolved the same way the progression tree resolves it: the
/// row currently highlighted in the filtered class list (falling back to
/// `builder.class_id`). Resolving from `class_id` alone made the expertise
/// slot report "No expertise available" whenever the tree showed the slot
/// (highlight + loaded detail) but the class row had not been confirmed
/// with Enter/Tab yet — the intermittent A2 bug.
fn expertise_eligible(app: &App) -> Vec<String> {
    let class = viewed_class(app);
    let Some(class) = class else {
        return Vec::new();
    };
    let level = class_current_level(app, &class);
    let Some(grant) = crate::models::expertise::grant_for(&class.name, level) else {
        return Vec::new();
    };
    crate::models::expertise::eligible_skills(grant, &proficient_skill_names(app))
}

/// The classes shown in the left list, after the XPHB filter and the search
/// query. Every lookup, navigation and confirm site must go through this so
/// list indices always agree with what the user sees.
pub fn filtered_classes(app: &App) -> Vec<&crate::models::Class> {
    let query = app.builder.class_search.value().to_lowercase();
    let slugs_available = app.classes.iter().any(|c| !c.source_slug.is_empty());
    let xphb_only = slugs_available && app.builder.xphb_filter_on;
    app.classes
        .iter()
        .filter(|c| {
            let slug_ok = !xphb_only || !hidden_by_xphb_filter(&app.classes, c);
            let name_ok = query.is_empty() || c.name.to_lowercase().contains(&query);
            slug_ok && name_ok
        })
        .collect()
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

/// The class the progression tree is currently rendering: the highlighted
/// row of the filtered class list, falling back to `builder.class_id`.
pub fn highlighted_or_selected_class(app: &App) -> Option<crate::models::Class> {
    let filtered = filtered_classes(app);
    app.builder
        .list_state
        .selected()
        .and_then(|i| filtered.get(i).map(|c| (*c).clone()))
        .or_else(|| {
            app.builder
                .class_id
                .and_then(|id| app.classes.iter().find(|c| c.id == id).cloned())
        })
}

fn subclass_unlock_level(app: &App) -> i32 {
    app.class_detail
        .as_ref()
        .and_then(|d| d.subclasses.first())
        .map(|s| s.subclass.unlock_level)
        .unwrap_or(3)
}

/// The class shown in the right pane. Once any class is confirmed (and not
/// while choosing an additional class) this is the active multiclass entry;
/// otherwise it is the highlighted row of the left list.
pub fn viewed_class(app: &App) -> Option<crate::models::Class> {
    if !app.builder.adding_multiclass
        && let Some(entry) = app.builder.active_class_entry()
        && let Some(class) = app.classes.iter().find(|c| c.id == entry.class_id)
    {
        return Some(class.clone());
    }
    highlighted_or_selected_class(app)
}

/// Whether `class_id` is the primary (first) class. Without entries, the
/// confirmed `builder.class_id` is the primary class.
fn is_primary_class(app: &App, class_id: i32) -> bool {
    match app.builder.multiclass_entries.first() {
        Some(first) => first.class_id == class_id,
        None => app.builder.class_id == Some(class_id),
    }
}

/// Subclass chosen for `class_id` (its entry, or the single-class value).
fn subclass_id_for_class(app: &App, class_id: i32) -> Option<i32> {
    match app
        .builder
        .multiclass_entries
        .iter()
        .find(|e| e.class_id == class_id)
    {
        Some(entry) => entry.subclass_id,
        None => app.builder.subclass_id,
    }
}

/// Level and subclass unlock level of the active class.
fn active_unlock_level(app: &App) -> i32 {
    match app.builder.active_class_entry() {
        Some(entry) => entry.subclass_unlock_level,
        None => subclass_unlock_level(app),
    }
}

/// Load the class detail for `class_id` unless it is already the loaded one.
pub fn ensure_class_detail(app: &mut App, class_id: i32) {
    if app.class_detail.as_ref().map(|d| d.class.id) == Some(class_id) {
        return;
    }
    let Some((name, source)) = app
        .classes
        .iter()
        .find(|c| c.id == class_id)
        .map(|c| (c.name.clone(), c.source_slug.clone()))
    else {
        return;
    };
    let rt = app.rt.clone();
    let client = app.client.clone();
    if let Ok(detail) = rt.block_on(client.get_class_detail(&name, &source)) {
        app.class_detail = Some(detail);
    }
}

/// Build a multiclass entry for `class` at `level`, reading its subclass unlock
/// level from the loaded class detail (3 when unknown).
fn new_class_entry(
    app: &App,
    class: &crate::models::Class,
    level: i32,
) -> crate::models::app_state::BuilderClassEntry {
    let unlock = app
        .class_detail
        .as_ref()
        .filter(|d| d.class.id == class.id)
        .and_then(|d| d.subclasses.first())
        .map(|s| s.subclass.unlock_level)
        .unwrap_or(3);
    crate::models::app_state::BuilderClassEntry {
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
fn confirm_primary_entry(app: &mut App, class: &crate::models::Class) -> Result<(), String> {
    let first_id = app.builder.multiclass_entries.first().map(|e| e.class_id);
    match first_id {
        Some(id) if id == class.id => {}
        Some(_) if app.builder.multiclass_entries.len() > 1 => {
            return Err(
                "Remove the additional classes (Delete) before changing the primary class."
                    .to_string(),
            );
        }
        Some(_) => {
            app.builder.structured_asi_choices.clear();
            // Origin choices do not depend on the class.
            app.builder.grant_choices.retain(|k, _| {
                k.starts_with("species:") || k == crate::app::equipment::BG_TOOL_KEY
            });
            app.builder.skill_choices.clear();
            app.builder.subclass_id = None;
            app.builder.multiclass_entries.clear();
            let entry = new_class_entry(app, class, app.builder.level);
            app.builder.multiclass_entries.push(entry);
        }
        None => {
            let entry = new_class_entry(app, class, app.builder.level);
            app.builder.multiclass_entries.push(entry);
        }
    }
    app.builder.active_multiclass_index = 0;
    app.builder.sync_primary_fields_from_entries();
    Ok(())
}

/// Raise or lower the active multiclass entry by one level.
fn adjust_active_level(app: &mut App, delta: i32) {
    let idx = app.builder.active_multiclass_index;
    let Some(class_id) = app.builder.active_class_entry().map(|e| e.class_id) else {
        return;
    };
    if !app.builder.adjust_multiclass_level(class_id, delta) {
        app.status_msg = if delta > 0 {
            "Total character level cannot exceed 20.".to_string()
        } else {
            String::new()
        };
        return;
    }
    let new_level = app.builder.multiclass_entries[idx].level;
    {
        let entry = &mut app.builder.multiclass_entries[idx];
        if new_level < entry.subclass_unlock_level {
            entry.subclass_id = None;
            entry.subclass_short_name = None;
        }
    }
    app.builder
        .structured_asi_choices
        .retain(|c| c.class_id != class_id || c.level <= new_level);
    app.builder.sync_primary_fields_from_entries();
    app.prune_class_options();
    ensure_class_detail(app, class_id);
    if app.builder.class_id.is_some() {
        let _ = app.save_draft();
        refresh_progression_manifest(app);
    }
    let unlock = active_unlock_level(app);
    if delta > 0 && new_level >= unlock && active_subclass_id(app).is_none() {
        let has_sc = app
            .class_detail
            .as_ref()
            .map(|d| !d.subclasses.is_empty())
            .unwrap_or(false);
        if has_sc {
            app.builder.show_subclass_modal = true;
            app.builder.subclass_list_state.select(Some(0));
        }
    }
}

/// Subclass of the active class (the single-class value when no entries).
fn active_subclass_id(app: &App) -> Option<i32> {
    match app.builder.active_class_entry() {
        Some(entry) => entry.subclass_id,
        None => app.builder.subclass_id,
    }
}

/// Confirm `class` as the primary class and persist it. Loads its detail, makes
/// it entry 0, sets the single-class fields and saves the draft. Keeps the
/// stored subclass only when it belongs to this class. Moves no focus and opens
/// no modal; callers decide that.
fn confirm_primary_class(app: &mut App, class: &crate::models::Class) -> Result<(), String> {
    let class_id = class.id;
    let caster = class.caster_progression.clone();
    ensure_class_detail(app, class_id);
    let kept_subclass = app.builder.subclass_id.filter(|sid| {
        app.class_detail
            .as_ref()
            .filter(|d| d.class.id == class_id)
            .is_some_and(|d| d.subclasses.iter().any(|s| s.subclass.id == *sid))
    });
    confirm_primary_entry(app, class)?;
    if let Some(entry) = app.builder.multiclass_entries.first_mut() {
        entry.subclass_id = kept_subclass;
    }
    app.builder.sync_primary_fields_from_entries();
    app.builder.class_id = Some(class_id);
    app.builder.spellcasting_type = caster
        .filter(|p| !p.is_empty() && p != "none")
        .unwrap_or_else(|| "none".to_string());

    if app.save_draft() {
        refresh_progression_manifest(app);
    }
    Ok(())
}

/// With no class confirmed yet, confirm the highlighted class as primary so the
/// right-pane actions (level, subclass, progression slots) act on a real class.
/// Returns false only when there is no confirmed class and nothing highlighted.
fn ensure_primary_confirmed(app: &mut App) -> bool {
    if !app.builder.multiclass_entries.is_empty() || app.builder.is_edit_mode() {
        return true;
    }
    let Some(class) = highlighted_or_selected_class(app) else {
        return false;
    };
    match confirm_primary_class(app, &class) {
        Ok(()) => true,
        Err(msg) => {
            app.status_msg = msg;
            false
        }
    }
}

/// Make `class` the only (primary) class, the old Enter-on-list behaviour.
fn replace_primary_with(app: &mut App, class: &crate::models::Class) {
    if let Err(msg) = confirm_primary_class(app, class) {
        app.status_msg = msg;
        return;
    }

    let unlock = active_unlock_level(app);
    if app.builder.active_class_level() >= unlock && active_subclass_id(app).is_none() {
        let has_sc = app
            .class_detail
            .as_ref()
            .map(|d| !d.subclasses.is_empty())
            .unwrap_or(false);
        if has_sc {
            app.builder.show_subclass_modal = true;
            app.builder.subclass_list_state.select(Some(0));
            return;
        }
    }

    app.builder.focus_index = 1;
}

/// Add the highlighted class as an extra multiclass entry at level 1.
fn add_highlighted_multiclass(app: &mut App) {
    let Some(class) = highlighted_or_selected_class(app) else {
        return;
    };
    add_class_as_multiclass(app, &class);
}

/// Add `class` as an extra multiclass entry at level 1 (respects the level cap
/// and the 2014/2024 rule through `add_multiclass_entry`).
fn add_class_as_multiclass(app: &mut App, class: &crate::models::Class) {
    ensure_class_detail(app, class.id);
    let entry = new_class_entry(app, class, 1);
    let name = entry.class_name.clone();
    match app.builder.add_multiclass_entry(entry) {
        Err(msg) => {
            app.status_msg = msg.to_string();
        }
        Ok(()) => {
            app.builder.adding_multiclass = false;
            app.builder.active_multiclass_index = app.builder.multiclass_entries.len() - 1;
            app.builder.focus_index = 1;
            app.builder.feature_cursor = 0;
            app.status_msg = format!("Added {name} at level 1. Use +/- to raise it.");
            if app.builder.class_id.is_some() {
                let _ = app.save_draft();
            }
            refresh_progression_manifest(app);
        }
    }
}

/// Make entry `idx` the class shown in the right pane.
fn switch_active_class(app: &mut App, idx: usize) {
    app.builder.active_multiclass_index = idx;
    app.builder.feature_cursor = 0;
    if let Some(id) = app.builder.active_class_id() {
        ensure_class_detail(app, id);
    }
}

/// Remove the active secondary class. A class saved on the character is only
/// marked here; the DELETE runs on save.
fn try_remove_active_secondary(app: &mut App) {
    let idx = app.builder.active_multiclass_index;
    if idx == 0 {
        app.status_msg = "The primary class cannot be removed here.".to_string();
        return;
    }
    let Some(entry) = app.builder.multiclass_entries.get(idx).cloned() else {
        return;
    };
    let saved = edit_baseline_level(app, entry.class_id).is_some();
    remove_active_secondary(app);
    if saved {
        app.status_msg = format!("{} will be removed on save.", entry.class_name);
    }
}

/// Remove the active secondary class (index > 0) and its class-specific choices.
fn remove_active_secondary(app: &mut App) {
    let idx = app.builder.active_multiclass_index;
    if idx == 0 {
        app.status_msg = "The primary class cannot be removed here.".to_string();
        return;
    }
    let Some(entry) = app.builder.multiclass_entries.get(idx).cloned() else {
        return;
    };
    app.builder.remove_multiclass_entry(entry.class_id);
    let class_slug = entry.class_name.to_ascii_lowercase();
    app.builder
        .structured_asi_choices
        .retain(|c| c.class_id != entry.class_id);
    app.builder.grant_choices.retain(|key, _| {
        !key.to_ascii_lowercase()
            .split(':')
            .any(|seg| seg == class_slug)
    });
    app.builder.active_multiclass_index = 0;
    app.builder.sync_primary_fields_from_entries();
    app.builder.feature_cursor = 0;
    if let Some(first) = app.builder.multiclass_entries.first().map(|e| e.class_id) {
        ensure_class_detail(app, first);
    }
    app.status_msg = format!("Removed {}.", entry.class_name);
    if app.builder.class_id.is_some() {
        let _ = app.save_draft();
        refresh_progression_manifest(app);
    }
}

/// Baseline level of `class_id` when editing an existing character.
/// Classes the character had when the builder was opened (empty in Create).
fn edit_baseline_classes(app: &App) -> Vec<crate::models::app_state::BuilderClassEntry> {
    match &app.builder.mode {
        crate::models::app_state::BuilderMode::Edit { baseline, .. } => baseline.classes.clone(),
        crate::models::app_state::BuilderMode::Create => Vec::new(),
    }
}

fn edit_baseline_level(app: &App, class_id: i32) -> Option<i32> {
    match &app.builder.mode {
        crate::models::app_state::BuilderMode::Edit { baseline, .. } => {
            crate::app::submission::baseline_class_level(baseline, class_id)
        }
        crate::models::app_state::BuilderMode::Create => None,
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

/// Name of the first class whose choices are incomplete, or `None` when every
/// entry (or the single highlighted class) is fulfilled.
pub fn unfulfilled_choice_class(app: &App) -> Option<String> {
    let targets: Vec<(crate::models::Class, i32, i32, Option<i32>, bool)> =
        if app.builder.multiclass_entries.is_empty() {
            let class = highlighted_or_selected_class(app)?;
            vec![(
                class,
                app.builder.level,
                subclass_unlock_level(app),
                app.builder.subclass_id,
                true,
            )]
        } else {
            app.builder
                .multiclass_entries
                .iter()
                .enumerate()
                .filter_map(|(idx, e)| {
                    let class = app.classes.iter().find(|c| c.id == e.class_id)?.clone();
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
        let baseline_level = edit_baseline_level(app, class.id);
        let baseline_covers_unlock = baseline_level.is_some_and(|b| b >= unlock);
        if level >= unlock && subclass.is_none() && !baseline_covers_unlock {
            return Some(class.name);
        }
        let rows = build_progression_rows(app, &class);
        for r in &rows {
            if r.level() > level {
                continue;
            }
            if crate::app::submission::past_baseline_level(baseline_level, r.level()) {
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

const ASI_FEATURE_NAMES: &[&str] = &["ability score improvement", "ability score increase"];

const WM_FEATURE_NAMES: &[&str] = &["weapon mastery", "weapon masteries"];

fn feature_choice_type(name: &str) -> Option<&'static str> {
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
fn strip_source_tag(name: &str) -> String {
    // Remove anything inside brackets at the end: "Wizard [XPHB]" → "wizard"
    let without_bracket = if let Some(idx) = name.rfind('[') {
        name[..idx].trim()
    } else {
        name.trim()
    };
    without_bracket.to_lowercase()
}

fn canonical_asi_levels(class_name: &str) -> &'static [i32] {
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
pub fn parse_skill_choices_pub(class: &crate::models::Class) -> (usize, Vec<String>) {
    parse_skill_choices(class)
}

fn parse_skill_choices(class: &crate::models::Class) -> (usize, Vec<String>) {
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
fn option_slot_row(
    app: &App,
    class: &crate::models::Class,
    level: i32,
    slot: crate::app::class_options::OptionSlot,
) -> ProgressionRow {
    let picks = app
        .builder
        .grant_choices
        .get(&slot.key)
        .cloned()
        .unwrap_or_default();
    let status = if level > class_current_level(app, class) {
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

pub fn build_progression_rows(app: &App, class: &crate::models::Class) -> Vec<ProgressionRow> {
    let detail_loaded = app.class_detail.as_ref().map(|d| d.class.id) == Some(class.id);

    // ── Source A: static class features ──────────────────────────────────────
    let class_features: Vec<crate::models::compendium::ClassFeature> = if detail_loaded {
        app.class_detail
            .as_ref()
            .map(|d| d.features.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // ── Source B: subclass features ──────────────────────────────────────────
    let subclass_features: Vec<crate::models::compendium::SubclassFeature> = if detail_loaded {
        subclass_id_for_class(app, class.id)
            .and_then(|sc_id| {
                app.class_detail.as_ref().and_then(|d| {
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
    let manifest = app.builder.progression_manifest.as_ref();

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

    let unlock_lvl = match app
        .builder
        .multiclass_entries
        .iter()
        .find(|e| e.class_id == class.id)
    {
        Some(entry) => entry.subclass_unlock_level,
        None => subclass_unlock_level(app),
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
            if let Some(slot) = app.feature_option_slot(class, lvl, &f.name) {
                rows.push(option_slot_row(app, class, lvl, slot));
            }

            // A class feature can grant Expertise (e.g. Wizard Scholar at 2).
            // The slot sits directly under its feature so the tree shows what
            // the feature actually asks for.
            if let Some(grant) = crate::models::expertise::grant_for(&class.name, lvl)
                && grant.feature_name.eq_ignore_ascii_case(&f.name)
                && manifest.is_none()
            {
                let eligible = expertise_eligible(app);
                let chosen = app.builder.expertise_choice.clone();
                let (status, descs, cur) = match chosen {
                    Some(ref s) => (DecisionStatus::Complete, vec![s.clone()], 1),
                    None if eligible.is_empty() => (DecisionStatus::Pending, vec![], 0),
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
        if let Some(slot) = app.invocation_slot(class, lvl) {
            rows.push(option_slot_row(app, class, lvl, slot));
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
            if let Some(slot) = app.feature_option_slot(class, lvl, &sf.name) {
                rows.push(option_slot_row(app, class, lvl, slot));
            }
        }

        // ── Skill proficiency slots at Level 1 ───────────────────────────────
        // Injected for every class that has skill_choices. The count and
        // allowed list come from the class JSON; choices already made are in
        // app.builder.skill_choices. Slots beyond what the character has
        // chosen show as Pending; filled ones show as Complete.
        if lvl == 1 && is_primary_class(app, class.id) {
            let (choose, _from) = parse_skill_choices(class);
            for slot in 0..choose {
                let chosen = app.builder.skill_choices.get(slot).cloned();
                let (status, descs, cur) = match chosen {
                    Some(skill) => (DecisionStatus::Complete, vec![skill], 1),
                    None => (DecisionStatus::Pending, vec![], 0),
                };
                let (status, descs, cur) = apply_past_fallback(
                    edit_baseline_level(app, class.id).is_some(),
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
            let sc_id = subclass_id_for_class(app, class.id);
            let sc_name = sc_id.and_then(|id| {
                app.class_detail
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
            let cls_level = class_current_level(app, class);
            for dp in dps.iter() {
                let (status, descs, cur_count) = if dp.level > cls_level {
                    (DecisionStatus::Locked, Vec::new(), 0)
                } else if let Some(gk) = dp.grant_key.as_deref()
                    && dp.choice_type != "asi"
                    && dp.choice_type != "epic_boon"
                {
                    grant_slot_status(app, dp, gk)
                } else {
                    let (status, descs) = if dp.choice_type == "asi"
                        && (dp.status == DecisionStatus::Pending || dp.current_choices.is_empty())
                    {
                        if let Some(choice) = app.builder.asi_choices.get(&lvl) {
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
                        if !app.builder.weapon_mastery_choices.is_empty() {
                            (
                                DecisionStatus::Complete,
                                app.builder.weapon_mastery_choices.clone(),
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
                    crate::app::submission::past_baseline_level(
                        edit_baseline_level(app, class.id),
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
                        if let Some(choice) = app.builder.asi_choices.get(&lvl) {
                            (DecisionStatus::Complete, vec![choice.clone()], 1)
                        } else {
                            (DecisionStatus::Pending, vec![], 0)
                        }
                    }
                    "weapon_mastery" => {
                        if !app.builder.weapon_mastery_choices.is_empty() {
                            (
                                DecisionStatus::Complete,
                                app.builder.weapon_mastery_choices.clone(),
                                app.builder.weapon_mastery_choices.len() as i32,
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

    rows
}

// ── Top-level render ──────────────────────────────────────────────────────────

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    // Auto-fetch manifest when we have a server-side character/draft to query.
    // We intentionally do NOT block on a network call here if nothing is saved
    // yet – the synthetic fallback slots in build_progression_rows() will fill
    // the tree until the manifest arrives.
    if app.builder.progression_manifest.is_none()
        && (app.builder.draft_id.is_some() || app.builder.is_edit_mode())
    {
        refresh_progression_manifest(app);
    }

    let layout = split_builder_layout(area, 30);

    let focus_left = app.builder.focus_index == 0;
    let focus_right = app.builder.focus_index == 1;

    // Search bar
    render_builder_search_bar(
        frame,
        layout.left_search,
        app.builder.class_search.value(),
        focus_left,
        "Search",
        "Search classes…",
    );

    // Build filtered class list (case-insensitive substring match on name).
    // Phase 2b: pressing `x` toggles an XPHB-only filter. The filter is only
    // active when at least one class carries a source_slug; if the backend
    // did not send slugs, the toggle is inert and the list behaves exactly
    // as before (no badge, no filter).
    let visible_classes = filtered_classes(app);

    let items: Vec<ListItem> = if visible_classes.is_empty() {
        vec![ListItem::new(Span::styled(
            "  No classes found",
            theme::muted_text(),
        ))]
    } else {
        visible_classes
            .iter()
            .map(|c| {
                let is_selected = Some(c.id) == app.builder.class_id;
                let style = if is_selected {
                    theme::section_title()
                } else {
                    theme::normal_text()
                };
                ListItem::new(Line::from(vec![
                    Span::styled(c.name.clone(), style),
                    // Batch 9b: show the source badge only when the backend
                    // returned a source_slug for this class; otherwise no
                    // badge is rendered at all.
                    Span::styled(
                        if c.source_slug.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", c.source_slug)
                        },
                        theme::muted_text(),
                    ),
                ]))
            })
            .collect()
    };

    let list_title = if app.builder.adding_multiclass {
        "Add a class — Enter add · Esc cancel"
    } else {
        "Select Class [←/h]"
    };
    let list = List::new(items)
        .block(render_list_container(list_title, focus_left))
        .highlight_style(list_highlight_style());

    // Clamp list_state to filtered length
    let filtered_len = visible_classes.len();
    if filtered_len == 0 {
        app.builder.list_state.select(None);
    } else if app
        .builder
        .list_state
        .selected()
        .is_none_or(|i| i >= filtered_len)
    {
        app.builder.list_state.select(Some(0));
    }

    frame.render_stateful_widget(list, layout.left_list, &mut app.builder.list_state);

    // ── Right Pane: Traits panel + level header + progression tree ────────────
    // Resolve which class is currently highlighted, accounting for search filter.
    let selected_class: Option<crate::models::Class> = viewed_class(app);
    let has_entries = !app.builder.multiclass_entries.is_empty();
    // The classes panel grows with its rows (saved-level warnings, removed
    // classes) and with wrapping at the pane width.
    let header_height = if has_entries {
        let inner_width = layout.right_pane.width.saturating_sub(2).max(1) as usize;
        let rows: usize = class_panel_lines(app)
            .iter()
            .map(|row| row.chars().count().max(1).div_ceil(inner_width))
            .sum();
        rows as u16 + 2
    } else {
        3
    };
    let right = Layout::vertical([
        Constraint::Length(7),             // Core Traits Panel
        Constraint::Length(header_height), // Level / classes header
        Constraint::Min(0),                // Progression Tree
    ])
    .split(layout.right_pane);

    // Render core traits panel using the currently highlighted class
    if let Some(ref class) = selected_class {
        render_core_traits_panel(app, frame, right[0], class);
    } else {
        frame.render_widget(
            render_detail_container("Class Traits", None, false),
            right[0],
        );
    }

    // Level / subclass indicator bar
    let subclass_indicator = if let Some(id) = active_subclass_id(app) {
        let sc_name = app
            .class_detail
            .as_ref()
            .and_then(|d| d.subclasses.iter().find(|s| s.subclass.id == id))
            .map(|s| s.subclass.name.clone())
            .unwrap_or_default();
        format!(" | Subclass: {}", sc_name)
    } else if app.builder.active_class_level() >= active_unlock_level(app) {
        " | [Subclass required — press S or Enter on slot]".to_string()
    } else {
        String::new()
    };
    let subclass_indicator = if app.builder.multiclass_entries.is_empty() {
        subclass_indicator
    } else {
        let viewing = app
            .builder
            .active_class_entry()
            .map(|e| e.class_name.clone())
            .unwrap_or_default();
        format!(
            " | Viewing {viewing} (lvl {}){subclass_indicator} | + Add Class [a] | Switch [[/]]",
            app.builder.active_class_level()
        )
    };

    let level_text = format_level_header_text(&app.builder);
    let level_style = if app.builder.exceeds_standard_level_cap() {
        theme::error_text().add_modifier(Modifier::BOLD)
    } else {
        theme::warning_text().add_modifier(Modifier::BOLD)
    };

    if has_entries {
        let title_style = if app.builder.exceeds_standard_level_cap() {
            theme::error_text().add_modifier(Modifier::BOLD)
        } else {
            theme::section_title()
        };
        let rows = class_panel_lines(app);
        let row_count = rows.len();
        let lines: Vec<Line> = rows
            .into_iter()
            .enumerate()
            .map(|(i, text)| {
                let style = if i == app.builder.active_multiclass_index {
                    theme::section_title()
                } else if i + 1 == row_count {
                    theme::muted_text()
                } else {
                    theme::normal_text()
                };
                class_panel_row(text, style)
            })
            .collect();
        let panel = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
            Block::default()
                .borders(Borders::ALL)
                .title(Span::styled(
                    format!(" Classes — Level: {} ", level_text),
                    title_style,
                ))
                .border_style(theme::muted_text()),
        );
        frame.render_widget(panel, right[1]);
    } else {
        let level_header = Paragraph::new(Line::from(vec![
            Span::styled("Level: ", theme::muted_text()),
            Span::styled(level_text, level_style),
            Span::styled("  (-/+ to change)", theme::muted_text()),
            Span::styled(subclass_indicator, theme::section_title()),
        ]))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(theme::muted_text()),
        );
        frame.render_widget(level_header, right[1]);
    }

    // Progression tree
    if let Some(ref class) = selected_class {
        render_progression_tree(app, frame, right[2], class, focus_right);
    }

    if let Some(class_id) = app.builder.class_choice_prompt {
        render_class_choice_popup(app, frame, area, class_id);
    }
}

/// One Classes panel row. `✗` rows are errors; a `⚠` warning tail on a row is
/// split off and shown in warning style.
fn class_panel_row(text: String, base: ratatui::style::Style) -> Line<'static> {
    if text.trim_start().starts_with('✗') {
        return Line::from(Span::styled(text, theme::error_text()));
    }
    match text.find('⚠') {
        Some(pos) => {
            let tail = text[pos..].to_string();
            let head = text[..pos].to_string();
            Line::from(vec![
                Span::styled(head, base),
                Span::styled(tail, theme::warning_text()),
            ])
        }
        None => Line::from(Span::styled(text, base)),
    }
}

/// Rows of the Classes panel: one per multiclass entry, then the add row (or
/// the level-20 note). Pure so tests can check the text.
pub fn class_panel_lines(app: &App) -> Vec<String> {
    let active = app.builder.active_multiclass_index;
    let mut lines: Vec<String> = app
        .builder
        .multiclass_entries
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let marker = if i == active { "▶ " } else { "  " };
            let name = if entry.source_slug.is_empty() {
                entry.class_name.clone()
            } else {
                format!("{} [{}]", entry.class_name, entry.source_slug)
            };
            let subclass = match entry.subclass_id {
                Some(sc_id) => app
                    .class_detail
                    .as_ref()
                    .filter(|d| d.class.id == entry.class_id)
                    .and_then(|d| d.subclasses.iter().find(|s| s.subclass.id == sc_id))
                    .map(|s| s.subclass.name.clone())
                    .or_else(|| entry.subclass_short_name.clone())
                    .unwrap_or_else(|| "subclass chosen".to_string()),
                None if entry.level < entry.subclass_unlock_level => {
                    format!("subclass at Lv {}", entry.subclass_unlock_level)
                }
                None => "choose subclass (s)".to_string(),
            };
            let mut line = format!("{marker}{name}  Lv {}  {subclass}", entry.level);
            if let Some(saved) = edit_baseline_level(app, entry.class_id) {
                line.push_str(&format!("  (saved Lv {saved})"));
                if entry.level < saved {
                    let from = entry.level + 1;
                    let span = if from == saved {
                        format!("Lv {saved}")
                    } else {
                        format!("Lv {from}–{saved}")
                    };
                    line.push_str(&format!("  ⚠ {span} choices will be removed on save"));
                }
            }
            line
        })
        .collect();
    for base in edit_baseline_classes(app) {
        if app
            .builder
            .multiclass_entries
            .iter()
            .any(|e| e.class_id == base.class_id)
        {
            continue;
        }
        let name = if base.class_name.is_empty() {
            format!("class {}", base.class_id)
        } else {
            base.class_name.clone()
        };
        lines.push(format!(
            "  ✗ {name} (saved Lv {}) will be removed on save",
            base.level
        ));
    }
    lines.push(if app.builder.can_increase_level() {
        "  + Add a class [a]".to_string()
    } else {
        "  Level 20 reached".to_string()
    });
    lines
}

/// Small centered chooser shown when Enter picks a new class while one class
/// is already chosen: add it as a second class, or replace the primary.
fn render_class_choice_popup(app: &App, frame: &mut Frame, area: Rect, class_id: i32) {
    let Some(new_name) = app
        .classes
        .iter()
        .find(|c| c.id == class_id)
        .map(|c| c.name.clone())
    else {
        return;
    };
    let primary = app
        .builder
        .multiclass_entries
        .first()
        .map(|e| e.class_name.clone())
        .unwrap_or_default();
    let options = [
        format!("Add {new_name} as a second class (multiclass)"),
        format!("Replace {primary} with {new_name}"),
    ];
    let width = (area.width * 3 / 5).clamp(30, area.width.max(30));
    let height = 6u16.min(area.height);
    let popup = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width.min(area.width),
        height,
    );
    frame.render_widget(Clear, popup);
    let lines: Vec<Line> = options
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let (marker, style) = if i == app.builder.class_choice_cursor {
                (">> ", theme::section_title())
            } else {
                ("   ", theme::normal_text())
            };
            Line::from(Span::styled(format!("{marker}{text}"), style))
        })
        .collect();
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {new_name} "))
        .border_style(theme::warning_text().add_modifier(Modifier::BOLD));
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

/// Footer help for the Class step, depending on what has focus.
pub fn class_step_help(app: &App) -> String {
    if app.builder.class_choice_prompt.is_some() {
        "↑↓ choose   Enter confirm   Esc cancel".to_string()
    } else if app.builder.adding_multiclass {
        "Type to search   ↑↓ move   Enter add class   Esc cancel".to_string()
    } else if app.builder.focus_index == 0 {
        "Type to search   ↑↓ move   Enter choose class   x XPHB filter   → progression   Tab next step"
            .to_string()
    } else if !app.builder.multiclass_entries.is_empty() {
        "+/- level of ▶ class   1-9 or [ ] switch class   a add class   d remove class   s subclass   J/K move   Enter choose   Tab next step"
            .to_string()
    } else {
        "←→ switch pane   ↑↓/JK navigate   +/- level   Enter select slot   Ctrl+K detail   Tab proceed"
            .to_string()
    }
}

// ── Core Traits Panel ─────────────────────────────────────────────────────────

fn render_core_traits_panel(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    class: &crate::models::Class,
) {
    let detail_loaded = app.class_detail.as_ref().map(|d| d.class.id) == Some(class.id);

    // ── Derived data ──────────────────────────────────────────────────────────
    let die = class.hit_die;
    // D&D 2024: HP at Level 1 = max hit die + Con modifier
    let hp_lvl1 = format!("{} + Con modifier", die);
    // HP at Higher Levels: roll (or take average) + Con modifier
    // Average = floor(die/2) + 1  (e.g. d8 → 5, d10 → 6, d12 → 7)
    let hp_avg = (die / 2) + 1;
    let hp_higher = format!("1d{} (or {}) + Con modifier", die, hp_avg);

    let saves = class
        .proficiency_saves
        .as_deref()
        .map(|v| {
            v.iter()
                .map(|s| title_case(s))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_else(|| "—".to_string());

    let armor = class
        .armor_proficiencies
        .as_deref()
        .map(|v| v.join(", "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "—".to_string());

    let weapons = class
        .weapon_proficiencies
        .as_deref()
        .map(|v| v.join(", "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "—".to_string());

    // Tool proficiencies (markup stripped, free text kept).
    let tools_vec =
        crate::models::compendium::parse_class_tool_proficiencies(&class.tool_proficiencies);
    let tools = if tools_vec.is_empty() {
        "—".to_string()
    } else {
        tools_vec.join(", ")
    };

    let primary = class
        .spellcasting_ability
        .as_deref()
        .map(title_case)
        .unwrap_or_else(|| "—".to_string());

    // ── Skills summary: "Choose 2 from: Arcana, History, …" ─────────────────
    // Parse the raw from-list so we can display "Choose X from: A, B, C…"
    // even before class details load (basic class data has skill_choices).
    let skills_summary: String = {
        let (choose, from) = parse_skill_choices(class);
        if choose == 0 {
            if detail_loaded {
                "None".to_string()
            } else {
                "Loading…".to_string()
            }
        } else if from.is_empty() {
            format!("Choose {}", choose)
        } else {
            format!("Choose {} from: {}", choose, from.join(", "))
        }
    };

    // ── Equipment hint ────────────────────────────────────────────────────────
    let equip_hint = if detail_loaded {
        "Choose (A) Bundle  or  (B) Gold".to_string()
    } else {
        "Loading…".to_string()
    };

    // ── Outer block ──────────────────────────────────────────────────────────
    let outer_block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} — Class Traits ", class.name))
        .border_style(theme::muted_text());
    let inner = outer_block.inner(area);
    frame.render_widget(outer_block, area);

    // ── Two columns ──────────────────────────────────────────────────────────
    // Left: HP + Saves + Spellcasting + Skills
    // Right: Armor + Weapons + Equipment
    let cols =
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).split(inner);

    // Maximum usable width per column (subtract label prefix chars)
    let lw = cols[0].width.saturating_sub(13) as usize;
    let rw = cols[1].width.saturating_sub(11) as usize;

    // ── Left column ───────────────────────────────────────────────────────────
    // Line 1: HP at Level 1
    // Line 2: HP at Higher Levels
    // Line 3: Saving Throws
    // Line 4: Spellcasting ability (or blank if none)
    // Line 5: Skills summary (truncated to fit)
    let left_text = vec![
        Line::from(vec![
            Span::styled("HP  Lvl 1: ", theme::muted_text()),
            Span::styled(hp_lvl1, theme::warning_text().add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::styled("HP Higher: ", theme::muted_text()),
            Span::styled(hp_higher, theme::warning_text()),
        ]),
        Line::from(vec![
            Span::styled("Saves:     ", theme::muted_text()),
            Span::styled(saves, theme::section_title()),
        ]),
        Line::from(vec![
            Span::styled("Spellcast: ", theme::muted_text()),
            Span::styled(
                if primary == "—" {
                    "—".to_string()
                } else {
                    primary
                },
                Style::default().fg(theme::SUBCLASS_TINT),
            ),
        ]),
        Line::from(vec![
            Span::styled("Skills:    ", theme::muted_text()),
            Span::styled(truncate_str(&skills_summary, lw), theme::normal_text()),
        ]),
    ];

    // ── Right column ──────────────────────────────────────────────────────────
    // Line 1: Armor training
    // Line 2: Weapon training
    // Line 3: blank spacer
    // Line 4: blank spacer
    // Line 5: Equipment hint
    let right_text = vec![
        Line::from(vec![
            Span::styled("Armor:    ", theme::muted_text()),
            Span::styled(truncate_str(&armor, rw), theme::normal_text()),
        ]),
        Line::from(vec![
            Span::styled("Weapons:  ", theme::muted_text()),
            Span::styled(truncate_str(&weapons, rw), theme::normal_text()),
        ]),
        Line::from(vec![
            Span::styled("Tools:    ", theme::muted_text()),
            Span::styled(truncate_str(&tools, rw), theme::normal_text()),
        ]),
        Line::from(Span::raw("")),
        Line::from(vec![
            Span::styled("Equipment: ", theme::muted_text()),
            Span::styled(truncate_str(&equip_hint, rw), theme::muted_text()),
        ]),
    ];

    frame.render_widget(Paragraph::new(left_text), cols[0]);
    frame.render_widget(Paragraph::new(right_text), cols[1]);
}

// ── Progression Tree ──────────────────────────────────────────────────────────

fn progression_title(app: &App, class: &crate::models::Class) -> String {
    format!(
        " {} Lv {} — Progression [→/l focus | J/K navigate | Enter select | Ctrl+K detail] ",
        class.name,
        class_current_level(app, class)
    )
}

fn render_progression_tree(
    app: &mut App,
    frame: &mut Frame,
    area: Rect,
    class: &crate::models::Class,
    is_focused: bool,
) {
    let rows = build_progression_rows(app, class);

    if rows.is_empty() {
        let loading = Paragraph::new(Span::styled(
            "Loading class details & progression…",
            theme::muted_text(),
        ))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(progression_title(app, class))
                .border_style(theme::muted_text()),
        );
        frame.render_widget(loading, area);
        return;
    }

    // Clamp cursor
    if app.builder.feature_cursor >= rows.len() {
        app.builder.feature_cursor = rows.len().saturating_sub(1);
    }

    let blink = app.builder.progression_blink_tick.is_multiple_of(2);
    let cur_level = class_current_level(app, class);

    let tree_items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let is_cursor = i == app.builder.feature_cursor;
            let level = row.level();
            let is_locked = level > cur_level;
            let is_current = level == cur_level;

            match row {
                ProgressionRow::FeatureHeader { name, source, .. } => {
                    let level_str = format!("Lvl {:>2} │ ", level);
                    let (lvl_style, name_style) = if is_locked {
                        (theme::muted_text(), theme::muted_text())
                    } else if is_current {
                        (
                            theme::warning_text().add_modifier(Modifier::BOLD),
                            Style::default()
                                .fg(theme::NORMAL_TEXT_COLOR)
                                .add_modifier(Modifier::BOLD),
                        )
                    } else {
                        let lvl_fg = if source == "subclass" {
                            theme::SUBCLASS_TINT
                        } else {
                            theme::FOCUS_COLOR
                        };
                        (Style::default().fg(lvl_fg), theme::normal_text())
                    };

                    // Bake the cursor indicator directly into the item so
                    // highlight_symbol on the List widget isn't needed.
                    let cursor_str = if is_cursor && is_focused {
                        ">> "
                    } else {
                        "   "
                    };
                    let cursor_style = if is_cursor && is_focused {
                        theme::warning_text().add_modifier(Modifier::BOLD)
                    } else {
                        theme::muted_text()
                    };

                    let badge = if source == "subclass" && !is_locked {
                        Span::styled(
                            " [SC]",
                            Style::default()
                                .fg(theme::SUBCLASS_TINT)
                                .add_modifier(Modifier::DIM),
                        )
                    } else {
                        Span::raw("")
                    };

                    let line = Line::from(vec![
                        Span::styled(cursor_str, cursor_style),
                        Span::styled(level_str, lvl_style),
                        Span::styled(name.clone(), name_style),
                        badge,
                    ]);

                    let row_style = if is_cursor && is_focused {
                        Style::default().bg(theme::UNFOCUSED_COLOR)
                    } else {
                        Style::default()
                    };
                    ListItem::new(line).style(row_style)
                }

                ProgressionRow::DecisionSlot {
                    choice_type,
                    status,
                    required_count,
                    current_count,
                    descriptions,
                    ..
                } => {
                    // skill_proficiency:N → slot number for display
                    let slot_num: Option<usize> = choice_type
                        .strip_prefix("skill_proficiency:")
                        .and_then(|n| n.parse().ok());

                    let label_type = if slot_num.is_some() {
                        "SKILL PROFICIENCY"
                    } else {
                        match choice_type.as_str() {
                            "asi" => "ASI / FEAT",
                            "expertise" => "EXPERTISE",
                            "weapon_mastery" => "WEAPON MASTERY",
                            "subclass" => "SUBCLASS",
                            "fighting_style" => "FIGHTING STYLE",
                            "invocation" => "INVOCATION",
                            "metamagic" => "METAMAGIC",
                            other => other,
                        }
                    };

                    let level_str = format!("Lvl {:>2} │ ", level);
                    let title_name = if let Some(n) = slot_num {
                        format!("Skill Proficiency — Slot {}", n + 1)
                    } else {
                        match choice_type.as_str() {
                            "asi" => "Ability Score Improvement".to_string(),
                            "expertise" => "Expertise — Slot 1/1".to_string(),
                            "weapon_mastery" => "Weapon Mastery".to_string(),
                            "invocation" => match required_count {
                                1 => "Eldritch Invocation".to_string(),
                                n => format!("{n} Eldritch Invocations"),
                            },
                            "metamagic" => match required_count {
                                1 => "Metamagic option".to_string(),
                                n => format!("{n} Metamagic options"),
                            },
                            "fighting_style" => "Fighting Style".to_string(),
                            "subclass" => app
                                .class_detail
                                .as_ref()
                                .and_then(|d| d.class.subclass_title.clone())
                                .unwrap_or_else(|| "Subclass".to_string()),
                            other => title_case(other),
                        }
                    };

                    let (title_lvl_style, title_name_style) = if is_locked {
                        (theme::muted_text(), theme::muted_text())
                    } else if is_current {
                        (
                            theme::warning_text().add_modifier(Modifier::BOLD),
                            Style::default()
                                .fg(theme::NORMAL_TEXT_COLOR)
                                .add_modifier(Modifier::BOLD),
                        )
                    } else {
                        (theme::section_title(), theme::normal_text())
                    };

                    // Same baked cursor indicator on the title line
                    let cursor_str = if is_cursor && is_focused {
                        ">> "
                    } else {
                        "   "
                    };
                    let cursor_style = if is_cursor && is_focused {
                        theme::warning_text().add_modifier(Modifier::BOLD)
                    } else {
                        theme::muted_text()
                    };

                    let title_line = Line::from(vec![
                        Span::styled(cursor_str, cursor_style),
                        Span::styled(level_str, title_lvl_style),
                        Span::styled(title_name, title_name_style),
                    ]);

                    // ── Choice sub-row ────────────────────────────────────────
                    // Indented by the same width as the cursor prefix ("   ")
                    // so the ╰─ sits neatly under the level label.
                    let slot_span = if is_locked {
                        Span::styled("     ╰─ [ LOCKED ]".to_string(), theme::muted_text())
                    } else {
                        match status {
                            DecisionStatus::Locked => Span::styled(
                                "     ╰─ [ 🔒 Locked ]".to_string(),
                                theme::muted_text(),
                            ),
                            DecisionStatus::Pending => {
                                let fg = if blink {
                                    theme::WARNING_COLOR
                                } else {
                                    theme::UNFOCUSED_COLOR
                                };
                                Span::styled(
                                    format!("     ╰─ [ SELECT {} ]", label_type),
                                    Style::default().fg(fg).add_modifier(Modifier::BOLD),
                                )
                            }
                            DecisionStatus::Partial => Span::styled(
                                format!(
                                    "     ╰─ [ SELECT MORE ({}/{}) ]",
                                    current_count, required_count
                                ),
                                theme::section_title(),
                            ),
                            DecisionStatus::Complete => {
                                let desc_str = if descriptions.is_empty() {
                                    "Complete".to_string()
                                } else {
                                    descriptions.join(", ")
                                };
                                Span::styled(
                                    format!("     ╰─ [ {} ]", desc_str),
                                    theme::success_text(),
                                )
                            }
                        }
                    };

                    let slot_line = Line::from(vec![slot_span]);

                    let row_style = if is_cursor && is_focused {
                        Style::default().bg(theme::UNFOCUSED_COLOR)
                    } else {
                        Style::default()
                    };
                    ListItem::new(vec![title_line, slot_line]).style(row_style)
                }
            }
        })
        .collect();

    let border_style = if is_focused {
        theme::warning_text().add_modifier(Modifier::BOLD)
    } else {
        theme::muted_text()
    };

    app.builder
        .feature_list_state
        .select(Some(app.builder.feature_cursor));

    let tree_list = List::new(tree_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(progression_title(app, class))
                .border_style(border_style),
        )
        .highlight_style(Style::default().bg(theme::UNFOCUSED_COLOR));
    // highlight_symbol intentionally omitted — the ">>" cursor marker is baked
    // directly into each ListItem so 2-line DecisionSlot items don't cause
    // visual jumping when navigating.

    frame.render_stateful_widget(tree_list, area, &mut app.builder.feature_list_state);
}

// ── Decision helpers ──────────────────────────────────────────────────────────

pub fn has_unfulfilled_choices(app: &App) -> bool {
    unfulfilled_choice_class(app).is_some()
}

// ── Key handler ───────────────────────────────────────────────────────────────

pub fn handle_key(app: &mut App, key: KeyEvent) {
    // Tick blink counter on every keypress
    app.builder.progression_blink_tick = app.builder.progression_blink_tick.wrapping_add(1);

    // Add-vs-replace popup (Enter on a new class while one class is chosen).
    if let Some(class_id) = app.builder.class_choice_prompt {
        match key.code {
            KeyCode::Up | KeyCode::Down => {
                app.builder.class_choice_cursor = 1 - app.builder.class_choice_cursor.min(1);
            }
            KeyCode::Esc => {
                app.builder.class_choice_prompt = None;
                app.status_msg.clear();
            }
            KeyCode::Enter => {
                app.builder.class_choice_prompt = None;
                let cursor = app.builder.class_choice_cursor;
                if let Some(class) = app.classes.iter().find(|c| c.id == class_id).cloned() {
                    if cursor == 0 {
                        add_class_as_multiclass(app, &class);
                    } else {
                        replace_primary_with(app, &class);
                    }
                }
            }
            _ => {}
        }
        return;
    }

    // Adding a class: keep focus on the left list so typing searches.
    if app.builder.adding_multiclass {
        app.builder.focus_index = 0;
        match key.code {
            KeyCode::Esc => {
                app.builder.adding_multiclass = false;
                app.builder.focus_index = 1;
                app.status_msg.clear();
                if let Some(entry) = app.builder.active_class_entry().cloned() {
                    ensure_class_detail(app, entry.class_id);
                }
                return;
            }
            KeyCode::Enter => {
                add_highlighted_multiclass(app);
                return;
            }
            KeyCode::Tab | KeyCode::Right => return,
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char('-') | KeyCode::Char('_') => {
                return;
            }
            KeyCode::Char('[') | KeyCode::Char(']') | KeyCode::Delete => return,
            _ => {}
        }
    }

    let rows_count = {
        viewed_class(app)
            .map(|c| build_progression_rows(app, &c).len())
            .unwrap_or(0)
    };

    // ── Ctrl+K: feature detail modal ──────────────────────────────────────────
    if key.code == KeyCode::Char('k') && key.modifiers.contains(KeyModifiers::CONTROL) {
        if let Some(class) = viewed_class(app) {
            let rows = build_progression_rows(app, &class);
            if let Some(row) = rows.get(app.builder.feature_cursor) {
                match row {
                    ProgressionRow::FeatureHeader {
                        name,
                        description,
                        level,
                        source,
                    } => {
                        let src_label = if source == "subclass" {
                            " (Subclass Feature)"
                        } else {
                            ""
                        };
                        let title = format!("Level {} Feature{}: {}", level, src_label, name);
                        app.builder.feature_detail_modal = Some((title, description.clone()));
                    }
                    ProgressionRow::DecisionSlot {
                        level,
                        choice_type,
                        descriptions,
                        status,
                        ..
                    } => {
                        let title = format!("Level {} Slot: {}", level, choice_type.to_uppercase());
                        let body = if descriptions.is_empty() {
                            format!(
                                "Status: {:?}\n\nNo choices recorded for this slot yet.\nPress Enter to make a selection.",
                                status
                            )
                        } else {
                            format!(
                                "Status: {:?}\n\nCurrent Selections:\n• {}",
                                status,
                                descriptions.join("\n• ")
                            )
                        };
                        app.builder.feature_detail_modal = Some((title, body));
                    }
                }
            }
        }
        return;
    }

    // ── Normal key dispatch ───────────────────────────────────────────────────
    match key.code {
        KeyCode::Esc if app.builder.is_edit_mode() => {
            // Edit mode has no local draft; leave without touching drafts.
            crate::app::events::builder::leave_edit_builder(app);
        }
        KeyCode::Esc => {
            // Leaving the builder: keep the choices in the local draft so the
            // user can resume later, then return to the list.
            let _ = app.save_draft();
            app.screen = crate::models::app_state::Screen::CharacterList;
            app.builder = crate::models::app_state::BuilderState::default();
        }

        // Pane focus
        // Vim letters only navigate panes from the right pane; in the left
        // pane they fall through to the search box below.
        KeyCode::Left => {
            app.builder.focus_index = 0;
        }
        KeyCode::Char('h') | KeyCode::Char('H') if app.builder.focus_index == 1 => {
            app.builder.focus_index = 0;
        }
        KeyCode::Right => {
            app.builder.focus_index = 1;
            ensure_primary_confirmed(app);
        }
        KeyCode::Char('l') | KeyCode::Char('L') if app.builder.focus_index == 1 => {
            ensure_primary_confirmed(app);
        }

        // Navigation
        KeyCode::Up => {
            if app.builder.focus_index == 0 {
                let filtered_len = filtered_classes(app).len();
                if filtered_len > 0 {
                    let i = match app.builder.list_state.selected() {
                        Some(0) | None => filtered_len - 1,
                        Some(i) => i - 1,
                    };
                    app.builder.list_state.select(Some(i));
                    load_class_detail_for_filtered(app);
                }
            } else {
                app.builder.feature_cursor = app.builder.feature_cursor.saturating_sub(1);
            }
        }
        KeyCode::Down => {
            if app.builder.focus_index == 0 {
                let filtered_len = filtered_classes(app).len();
                if filtered_len > 0 {
                    let i = match app.builder.list_state.selected() {
                        Some(i) if i + 1 < filtered_len => i + 1,
                        _ => 0,
                    };
                    app.builder.list_state.select(Some(i));
                    load_class_detail_for_filtered(app);
                }
            } else if rows_count > 0 {
                app.builder.feature_cursor = (app.builder.feature_cursor + 1).min(rows_count - 1);
            }
        }

        // Vim-style feature navigation (right pane only; left pane letters search)
        KeyCode::Char('k') | KeyCode::Char('K') if app.builder.focus_index == 1 => {
            ensure_primary_confirmed(app);
            app.builder.feature_cursor = app.builder.feature_cursor.saturating_sub(1);
        }
        KeyCode::Char('j') | KeyCode::Char('J') if app.builder.focus_index == 1 => {
            ensure_primary_confirmed(app);
            // Recount: confirming the highlighted class changes the row list.
            let rows_count = viewed_class(app)
                .map(|c| build_progression_rows(app, &c).len())
                .unwrap_or(0);
            if rows_count > 0 {
                app.builder.feature_cursor = (app.builder.feature_cursor + 1).min(rows_count - 1);
            }
        }

        // Level adjustment
        KeyCode::Char('-') | KeyCode::Char('_') => {
            ensure_primary_confirmed(app);
            if let Some(entry) = app.builder.active_class_entry().cloned() {
                if entry.level <= 1 {
                    if app.builder.active_multiclass_index == 0 {
                        app.status_msg = format!("{} is already level 1.", entry.class_name);
                    } else {
                        try_remove_active_secondary(app);
                    }
                    return;
                }
                let lowers_saved = edit_baseline_level(app, entry.class_id)
                    .is_some_and(|saved| entry.level - 1 < saved);
                adjust_active_level(app, -1);
                if lowers_saved {
                    app.status_msg = format!(
                        "{} will drop to level {} on save.",
                        entry.class_name,
                        entry.level - 1
                    );
                }
                return;
            }
            if app.builder.level > 1 {
                app.builder.level -= 1;
                // Clear subclass if we drop below its unlock level
                if app.builder.level < subclass_unlock_level(app) {
                    app.builder.subclass_id = None;
                }
                // Persist the new level so the backend can return the correct
                // manifest (decision_points are filtered by total_level).
                if app.builder.class_id.is_some() {
                    let _ = app.save_draft();
                    refresh_progression_manifest(app);
                }
            }
        }
        KeyCode::Char('+') | KeyCode::Char('=') => {
            ensure_primary_confirmed(app);
            if !app.builder.multiclass_entries.is_empty() {
                adjust_active_level(app, 1);
                return;
            }
            if app.builder.can_increase_level() {
                app.builder.level += 1;
            }
            // Persist the new level so the backend can return the correct
            // manifest (decision_points are filtered by total_level).
            if app.builder.class_id.is_some() {
                let _ = app.save_draft();
                refresh_progression_manifest(app);
            }
            // Prompt for subclass if we just reached the unlock level
            let unlock = subclass_unlock_level(app);
            if app.builder.level >= unlock && app.builder.subclass_id.is_none() {
                let has_sc = app
                    .class_detail
                    .as_ref()
                    .map(|d| !d.subclasses.is_empty())
                    .unwrap_or(false);
                if has_sc {
                    app.builder.show_subclass_modal = true;
                    app.builder.subclass_list_state.select(Some(0));
                }
            }
        }

        // Manual subclass picker shortcut
        KeyCode::Char('s') | KeyCode::Char('S') if app.builder.focus_index == 1 => {
            ensure_primary_confirmed(app);
            let unlock = active_unlock_level(app);
            if app.builder.active_class_level() >= unlock {
                let has_sc = app
                    .class_detail
                    .as_ref()
                    .map(|d| !d.subclasses.is_empty())
                    .unwrap_or(false);
                if has_sc {
                    app.builder.show_subclass_modal = true;
                    app.builder.subclass_list_state.select(Some(0));
                } else {
                    app.status_msg = "No subclasses available for this class.".to_string();
                }
            } else {
                app.status_msg = format!(
                    "Reach level {} to pick a subclass (currently level {}).",
                    unlock,
                    app.builder.active_class_level()
                );
            }
        }

        // Multiclass: add another class (right pane only).
        KeyCode::Char('a') | KeyCode::Char('A') if app.builder.focus_index == 1 => {
            if app.builder.multiclass_entries.is_empty() {
                app.status_msg = "Choose a primary class first (Enter on the left).".to_string();
            } else if !app.builder.can_increase_level() {
                app.status_msg = "Total character level cannot exceed 20.".to_string();
            } else {
                app.builder.adding_multiclass = true;
                app.builder.focus_index = 0;
                app.builder.class_search.clear();
                app.builder.list_state.select(Some(0));
                load_class_detail_for_current(app);
                app.status_msg =
                    "Choose a class to multiclass (Enter to add, Esc to cancel).".to_string();
            }
        }

        // Switch the class shown in the right pane.
        KeyCode::Char('[') | KeyCode::Char(']') if app.builder.focus_index == 1 => {
            let len = app.builder.multiclass_entries.len();
            if len > 1 {
                let cur = app.builder.active_multiclass_index;
                let next = if key.code == KeyCode::Char(']') {
                    (cur + 1) % len
                } else {
                    (cur + len - 1) % len
                };
                switch_active_class(app, next);
            }
        }

        // Digits 1-9: show that class of the multiclass list.
        KeyCode::Char(c @ '1'..='9') if app.builder.focus_index == 1 => {
            let idx = (c as usize) - ('1' as usize);
            if idx < app.builder.multiclass_entries.len() {
                switch_active_class(app, idx);
            } else if !app.builder.multiclass_entries.is_empty() {
                app.status_msg = format!("No class {c} in this character.");
            }
        }

        // Remove the active additional class.
        KeyCode::Delete | KeyCode::Char('d') | KeyCode::Char('D')
            if app.builder.focus_index == 1 =>
        {
            try_remove_active_secondary(app);
        }

        // Tab: proceed to next step
        KeyCode::Tab => {
            if has_unfulfilled_choices(app) {
                let name = unfulfilled_choice_class(app).unwrap_or_default();
                let viewed = viewed_class(app).map(|c| c.name).unwrap_or_default();
                app.status_msg = if name == viewed {
                    "Please complete all choices for your current level.".to_string()
                } else {
                    format!("Complete {name}'s choices for its current level first.")
                };
                return;
            }
            // Proceeding always uses the primary class (entry 0) when classes
            // are confirmed; the left highlight may be on an additional class.
            let maybe_class = match app.builder.multiclass_entries.first() {
                Some(first) => app.classes.iter().find(|c| c.id == first.class_id).cloned(),
                None => {
                    let filtered = filtered_classes(app);
                    app.builder
                        .list_state
                        .selected()
                        .and_then(|i| filtered.get(i).map(|c| (*c).clone()))
                }
            };
            if let Some(class) = maybe_class {
                if let Err(msg) = confirm_primary_entry(app, &class) {
                    app.status_msg = msg;
                    return;
                }
                app.builder.class_id = Some(class.id);
                if !app.save_draft() {
                    return;
                }
                refresh_progression_manifest(app);
                app.builder.step = CharacterCreationStep::Background;
                app.builder.list_state.select(Some(0));
                app.builder.focus_index = 0;
                app.builder.class_search.clear();
                app.status_msg.clear();
            }
        }

        // Enter: confirm class (left pane) or activate slot (right pane)
        KeyCode::Enter => {
            if app.builder.focus_index == 0 {
                // Confirm the highlighted class from the *filtered* list
                let filtered = filtered_classes(app);
                if let Some(filter_idx) = app.builder.list_state.selected()
                    && let Some(class) = filtered.get(filter_idx)
                {
                    let class = (*class).clone();
                    if !app.builder.multiclass_entries.is_empty() {
                        if let Some(idx) = app
                            .builder
                            .multiclass_entries
                            .iter()
                            .position(|e| e.class_id == class.id)
                        {
                            // Already chosen: show it in the right pane.
                            app.builder.focus_index = 1;
                            switch_active_class(app, idx);
                            app.status_msg =
                                format!("Showing {}. Use +/- to change its level.", class.name);
                        } else if app.builder.multiclass_entries.len() == 1
                            && !app.builder.is_edit_mode()
                        {
                            app.builder.class_choice_prompt = Some(class.id);
                            app.builder.class_choice_cursor = 0;
                        } else {
                            add_class_as_multiclass(app, &class);
                        }
                        return;
                    }
                    replace_primary_with(app, &class);
                }
            } else {
                // Activate focused slot in progression tree (viewed class)
                ensure_primary_confirmed(app);
                let maybe_class = viewed_class(app);

                if let Some(class) = maybe_class {
                    let rows = build_progression_rows(app, &class);
                    if let Some(row) = rows.get(app.builder.feature_cursor) {
                        let class_level = class_current_level(app, &class);
                        if row.level() > class_level {
                            app.status_msg = format!(
                                "Level {} is locked (currently level {}). Use '+' to level up.",
                                row.level(),
                                class_level
                            );
                            return;
                        }

                        match row {
                            ProgressionRow::FeatureHeader {
                                name, description, ..
                            } => {
                                app.builder.feature_detail_modal =
                                    Some((name.clone(), description.clone()));
                            }
                            ProgressionRow::DecisionSlot {
                                level,
                                choice_type,
                                grant_key,
                                status,
                                label,
                                required_count,
                                ..
                            } => {
                                if let Some(gk) = grant_key.as_deref()
                                    && crate::app::class_options::OptionKey::parse(gk).is_some()
                                {
                                    app.open_option_picker(gk, *required_count as usize);
                                    return;
                                }
                                // Manifest grant slots (feature_grants) open the generic picker.
                                if let Some(gk) = grant_key.as_deref()
                                    && matches!(
                                        choice_type.as_str(),
                                        "expertise"
                                            | "language"
                                            | "weapon_mastery"
                                            | "skill"
                                            | "skill_proficiency"
                                            | "tool"
                                    )
                                {
                                    if *status == DecisionStatus::Locked {
                                        app.status_msg =
                                            format!("Level {} is locked for this class.", level);
                                    } else {
                                        open_grant_picker(app, gk, choice_type, label);
                                    }
                                    return;
                                }
                                // skill_proficiency:N → open the skill picker modal
                                if let Some(slot_str) =
                                    choice_type.strip_prefix("skill_proficiency:")
                                {
                                    if let Ok(slot_idx) = slot_str.parse::<usize>() {
                                        app.builder.show_skill_choice_modal = true;
                                        app.builder.skill_choice_slot = slot_idx;
                                        app.builder.skill_choice_search.clear();
                                        app.builder.skill_choice_cursor = 0;
                                        app.builder.skill_choice_list_state.select(Some(0));
                                    }
                                    return;
                                }
                                match choice_type.as_str() {
                                    "expertise" => {
                                        if expertise_eligible(app).is_empty() {
                                            app.status_msg = "No expertise available: take a class skill from the Scholar list first (Arcana, History, Investigation, Medicine, Nature, Religion).".to_string();
                                        } else {
                                            app.builder.show_expertise_modal = true;
                                            app.builder.expertise_search.clear();
                                            app.builder.expertise_cursor = 0;
                                        }
                                    }
                                    "asi" | "epic_boon" => {
                                        use crate::models::app_state::AsiModalStage;
                                        app.builder.show_progression_asi_modal = true;
                                        // Epic boons are always a feat: skip the stat/feat chooser.
                                        app.builder.asi_modal_stage = if choice_type == "epic_boon"
                                        {
                                            AsiModalStage::Feat
                                        } else {
                                            AsiModalStage::Mode
                                        };
                                        app.builder.progression_slot_level = Some(*level);
                                    }
                                    "weapon_mastery" => {
                                        app.builder.show_progression_wm_modal = true;
                                        app.builder.progression_slot_level = Some(*level);
                                    }
                                    "subclass" => {
                                        let has_sc = app
                                            .class_detail
                                            .as_ref()
                                            .map(|d| !d.subclasses.is_empty())
                                            .unwrap_or(false);
                                        if has_sc {
                                            app.builder.show_subclass_modal = true;
                                            app.builder.subclass_list_state.select(Some(0));
                                        } else {
                                            app.status_msg =
                                                "No subclasses available for this class."
                                                    .to_string();
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }

        // Phase 2b: `x` toggles the XPHB-only list filter. Only honoured when
        // the LEFT pane is focused, so typing `x` into a text field still
        // inserts the letter. Inert when no source_slug data is present.
        KeyCode::Char('x') | KeyCode::Char('X') if app.builder.focus_index == 0 => {
            let slugs_available = app.classes.iter().any(|c| !c.source_slug.is_empty());
            if slugs_available {
                app.builder.xphb_filter_on = !app.builder.xphb_filter_on;
                app.builder.list_state.select(Some(0));
                app.status_msg = if app.builder.xphb_filter_on {
                    "XPHB-only filter: ON".to_string()
                } else {
                    "XPHB-only filter: OFF".to_string()
                };
            }
        }

        // Search: Backspace removes last char when left pane focused
        KeyCode::Backspace if app.builder.focus_index == 0 => {
            app.builder.class_search.delete_before();
            // Reset to top of filtered list; do NOT load class detail here —
            // wait for the user to move the cursor or press Enter.
            app.builder.list_state.select(Some(0));
        }

        // Search: printable chars type into the search bar when left pane focused.
        // We deliberately do NOT call load_class_detail_for_filtered here —
        // every keystroke would fire a blocking network request causing visible lag.
        // Detail is loaded only when the selection moves (Up/Down) or on Enter.
        KeyCode::Char(c)
            if app.builder.focus_index == 0
                && !key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT) =>
        {
            app.builder.class_search.insert(c);
            app.builder.list_state.select(Some(0));
            // No network call here — intentional.
        }

        _ => {}
    }
}

// ── Private helpers ───────────────────────────────────────────────────────────

/// Load class detail for whichever class is currently highlighted in the
/// *filtered* list.  All navigation handlers call this instead of the old
/// raw-index version so that search filtering never produces a mismatched
/// class_detail.
fn load_class_detail_for_filtered(app: &mut App) {
    load_class_detail_for_current(app);
}

/// Public version of the above — called from other steps when navigating
/// back to the Class step so the correct class detail is loaded immediately.
pub fn load_class_detail_for_current(app: &mut App) {
    // With confirmed multiclass entries the right pane shows the active entry,
    // so its detail (not the browsing highlight) is what must stay loaded.
    if !app.builder.adding_multiclass
        && let Some(id) = app.builder.active_class_entry().map(|e| e.class_id)
    {
        ensure_class_detail(app, id);
        return;
    }
    // Collect target data first to avoid holding a shared borrow on app.classes
    // while we mutably borrow the rest of app below.
    let target: Option<(i32, String, String)> = {
        let filtered = filtered_classes(app);
        app.builder
            .list_state
            .selected()
            .and_then(|i| filtered.get(i))
            .map(|c| (c.id, c.name.clone(), c.source_slug.clone()))
    };

    if let Some((id, name, source)) = target {
        let current_id = app.class_detail.as_ref().map(|d| d.class.id);
        if current_id != Some(id) {
            let rt = app.rt.clone();
            let client = app.client.clone();
            if let Ok(detail) = rt.block_on(client.get_class_detail(&name, &source)) {
                app.class_detail = Some(detail);
            }
        }
    }
}

/// Convert an ASCII identifier like "intelligence" → "Intelligence".
fn title_case(s: &str) -> String {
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

/// Truncate a string to `max_chars`, appending "…" if it was cut.
fn truncate_str(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        s.to_string()
    } else {
        let cut: String = chars[..max_chars.saturating_sub(1)].iter().collect();
        format!("{}…", cut)
    }
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

pub fn format_level_header_text(b: &crate::models::app_state::BuilderState) -> String {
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
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_skill_choices_returns_count_and_options() {
        let class: crate::models::Class = serde_json::from_value(json!({
            "id": 1,
            "name": "Rogue",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [{"choose": 2, "from": ["acrobatics", "history", "insight"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices_pub(&class);
        assert_eq!(count, 2);
        assert_eq!(options, vec!["Acrobatics", "History", "Insight"]); // title_case diterapkan
    }

    #[test]
    fn test_parse_skill_choices_legacy_2014() {
        let class: crate::models::Class = serde_json::from_value(json!({
            "id": 1,
            "name": "Rogue",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [{"choose": 2, "from": ["arcana", "history"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices_pub(&class);
        assert_eq!(count, 2);
        assert_eq!(options, vec!["Arcana", "History"]);
    }

    #[test]
    fn test_parse_skill_choices_xphb_2024() {
        let class: crate::models::Class = serde_json::from_value(json!({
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
        let (count, options) = parse_skill_choices_pub(&class);
        assert_eq!(count, 2);
        assert_eq!(
            options,
            vec!["Arcana", "History", "Insight", "Investigation"]
        );
    }

    #[test]
    fn test_parse_skill_choices_empty() {
        let class: crate::models::Class = serde_json::from_value(json!({
            "id": 2,
            "name": "Test",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices_pub(&class);
        assert_eq!(count, 0);
        assert!(options.is_empty());
    }

    #[test]
    fn test_parse_skill_choices_from_object_items() {
        let class: crate::models::Class = serde_json::from_value(json!({
            "id": 3,
            "name": "Fighter",
            "source_slug": "phb",
            "hit_die": 10,
            "skill_choices": [{"choose": 1, "from": [{"name": "athletics"}, "perception"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices_pub(&class);
        assert_eq!(count, 1);
        assert_eq!(options, vec!["Athletics", "Perception"]);
    }

    #[test]
    fn test_parse_skill_choices_any_expands_to_all_skills() {
        let class: crate::models::Class = serde_json::from_value(json!({
            "id": 5,
            "name": "Bard",
            "source_slug": "phb",
            "hit_die": 8,
            "skill_choices": [{"choose": 3, "from": ["any"]}],
            "starting_equipment": null
        }))
        .unwrap();
        let (count, options) = parse_skill_choices_pub(&class);
        assert_eq!(count, 3);
        assert_eq!(options.len(), 18);
        assert!(options.contains(&"Arcana".to_string()));
        assert!(options.contains(&"Stealth".to_string()));
    }

    // ── Batch 9b: source-slug badge + filter behaviour ────────────────────

    #[test]
    fn slug_filter_is_inert_when_no_class_has_slug() {
        // All classes with empty source_slug -> the filter must not narrow.
        let slugs_available = false;
        let slug_filter = Some("XPHB".to_string());
        let active = if slugs_available { slug_filter } else { None };
        assert!(active.is_none(), "no slugs in response -> no filter");
    }

    #[test]
    fn slug_filter_activates_when_slugs_present() {
        let slugs_available = true;
        let slug_filter = Some("XPHB".to_string());
        let active = if slugs_available { slug_filter } else { None };
        assert_eq!(active.as_deref(), Some("XPHB"));
    }

    fn xphb_filter_app() -> App {
        crate::test_env::ensure();
        let rt: &'static tokio::runtime::Runtime =
            Box::leak(Box::new(tokio::runtime::Runtime::new().expect("runtime")));
        App::new(crate::client::ApiClient::new(), rt.handle().clone())
    }

    /// Fixture classes as (id, name, slug) for the XPHB filter tests.
    fn xphb_fixture() -> Vec<crate::models::Class> {
        [
            (1, "Wizard", "PHB"),
            (2, "Wizard", "XPHB"),
            (3, "Fighter", "XPHB"),
            (4, "Bard", "PHB"),
            (5, "Tactician", "TacticianR20"),
        ]
        .iter()
        .map(|(id, name, slug)| {
            serde_json::from_value(serde_json::json!({
                "id": id, "name": name, "source_slug": slug, "hit_die": 6,
                "skill_choices": [], "starting_equipment": {}
            }))
            .expect("class fixture")
        })
        .collect()
    }

    #[test]
    fn xphb_filter_on_keeps_homebrew_tactician_and_hides_phb_wizard() {
        let mut app = xphb_filter_app();
        app.classes = xphb_fixture();
        app.builder.xphb_filter_on = true;
        let names: Vec<(&str, &str)> = filtered_classes(&app)
            .iter()
            .map(|c| (c.name.as_str(), c.source_slug.as_str()))
            .collect();
        assert!(names.contains(&("Tactician", "TacticianR20")));
        assert!(
            !names.contains(&("Wizard", "PHB")),
            "PHB Wizard has an XPHB twin"
        );
        assert!(names.contains(&("Wizard", "XPHB")));
    }

    #[test]
    fn xphb_toggle_hides_only_classes_with_an_xphb_twin() {
        // Wizard PHB has an XPHB twin (hidden); Bard PHB has none (kept).
        let classes = xphb_fixture();
        let kept: Vec<&str> = classes
            .iter()
            .filter(|c| !hidden_by_xphb_filter(&classes, c))
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(kept, vec!["Wizard", "Fighter", "Bard", "Tactician"]);
        assert!(hidden_by_xphb_filter(&classes, &classes[0]));
        assert!(!hidden_by_xphb_filter(&classes, &classes[1]));
    }

    #[test]
    fn xphb_toggle_off_shows_everything() {
        let mut app = xphb_filter_app();
        app.classes = xphb_fixture();
        app.builder.xphb_filter_on = false;
        assert_eq!(filtered_classes(&app).len(), 5);
    }

    #[test]
    fn xphb_toggle_inert_when_slugs_absent() {
        // Backend did not return slugs → even with the toggle on, nothing is
        // filtered out (behaviour unchanged).
        let classes = [("Wizard", ""), ("Bard", "")];
        let slugs_available = classes.iter().any(|(_, s)| !s.is_empty());
        let xphb_only = slugs_available && true;
        let kept: Vec<&str> = classes
            .iter()
            .filter(|(_, slug)| !xphb_only || slug.eq_ignore_ascii_case("XPHB"))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept.len(), 2, "filter must be inert without slugs");
    }
}

#[cfg(test)]
mod expertise_tests {
    use super::*;
    use crate::app::App;
    use crate::client::ApiClient;
    use crate::models::compendium::{ClassDetailResponse, ClassFeature};

    fn wizard_app() -> App {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        // Minimal real-shaped payload; only the fields this test reads.
        let class: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 7,
            "name": "Wizard",
            "source_slug": "XPHB",
            "hit_die": 6,
            "skill_choices": [],
            "starting_equipment": {}
        }))
        .expect("class fixture");
        app.builder.class_id = Some(7);
        app.builder.level = 2;
        app.classes = vec![class.clone()];
        app.class_detail = Some(ClassDetailResponse {
            class,
            features: vec![ClassFeature {
                id: 1,
                name: "Scholar".into(),
                source_slug: "XPHB".into(),
                class_name: "Wizard".into(),
                level: 2,
                entries: Some(vec![serde_json::json!(
                    "Choose one of the following skills in which you have proficiency: Arcana, History, Investigation, Medicine, Nature, or Religion."
                )]),
                is_subclass_gate: false,
            }],
            subclasses: Vec::new(),
        });
        app
    }

    #[test]
    fn scholar_gets_an_expertise_slot_under_its_feature() {
        let mut app = wizard_app();
        app.builder.skill_choices = vec!["Arcana".into()];
        let class = app.classes[0].clone();
        let rows = build_progression_rows(&app, &class);

        // The Scholar feature header is present...
        let scholar_idx = rows
            .iter()
            .position(
                |r| matches!(r, ProgressionRow::FeatureHeader { name, .. } if name == "Scholar"),
            )
            .expect("Scholar feature header");
        // ...and an expertise slot follows it at the same level.
        let slot = rows
            .iter()
            .skip(scholar_idx + 1)
            .find_map(|r| match r {
                ProgressionRow::DecisionSlot {
                    choice_type,
                    level,
                    status,
                    ..
                } if choice_type == "expertise" => Some((*level, *status)),
                _ => None,
            })
            .expect("expertise slot under Scholar");
        assert_eq!(slot.0, 2);
        assert_eq!(slot.1, DecisionStatus::Pending, "no choice yet");
    }

    /// Two class skills (Arcana + History), Wizard [XPHB], level 3, both
    /// proficient: the slot must offer both as eligible (not empty).
    #[test]
    fn scholar_offers_both_class_skills_at_level_3() {
        let mut app = wizard_app();
        app.builder.level = 3;
        app.builder.skill_choices = vec!["Arcana".into(), "History".into()];
        let eligible = expertise_eligible(&app);
        assert!(
            eligible.contains(&"arcana".to_string()),
            "arcana eligible: {eligible:?}"
        );
        assert!(
            eligible.contains(&"history".to_string()),
            "history eligible: {eligible:?}"
        );
    }

    /// Case-insensitive skill names in the class slots must still be offered.
    #[test]
    fn scholar_offers_skills_with_mixed_case_input() {
        let mut app = wizard_app();
        app.builder.level = 3;
        // Mixed case AND a raw snake_case background key shape.
        app.builder.skill_choices = vec!["ARCANA".into(), "History".into()];
        let bg = crate::models::compendium::Background {
            id: 98,
            name: "BG Mixed".into(),
            source_id: 1,
            source_slug: "XPHB".into(),
            skill_proficiencies: Some(vec![serde_json::json!({"religion": true})]),
            tool_proficiencies: None,
            language_count: None,
            language_proficiencies: None,
            starting_equipment: None,
            entries: None,
            grants_bonus_feat: false,
            granted_feat_id: None,
            ability_bonuses: None,
            image_url: None,
            fluff_text: None,
        };
        app.builder.bg_id = Some(98);
        app.backgrounds = vec![bg];
        let eligible = expertise_eligible(&app);
        assert!(eligible.contains(&"arcana".to_string()));
        assert!(eligible.contains(&"history".to_string()));
        assert!(
            eligible.contains(&"religion".to_string()),
            "bg snake_case key must canonicalise: {eligible:?}"
        );
    }

    /// Skill chosen before leveling up must remain eligible after level drop/rise.
    #[test]
    fn scholar_eligible_after_level_toggle() {
        let mut app = wizard_app();
        app.builder.level = 1;
        app.builder.skill_choices = vec!["Arcana".into(), "History".into()];
        // Level up to 3 then back to 2: slot must still offer both.
        app.builder.level = 3;
        app.builder.level = 2;
        let eligible = expertise_eligible(&app);
        assert!(eligible.contains(&"arcana".to_string()));
        assert!(eligible.contains(&"history".to_string()));
    }

    /// Wizard [PHB] (same class name, different source) must behave identically.
    #[test]
    fn scholar_works_for_phb_wizard_too() {
        let mut app = wizard_app();
        // Flip the source slug to PHB; the class name is unchanged.
        app.classes[0].source_slug = "PHB".into();
        app.class_detail.as_mut().unwrap().class.source_slug = "PHB".into();
        app.builder.level = 3;
        app.builder.skill_choices = vec!["Arcana".into(), "History".into()];
        let eligible = expertise_eligible(&app);
        assert!(eligible.contains(&"arcana".to_string()));
        assert!(eligible.contains(&"history".to_string()));
    }

    /// Background fixed skills (e.g. {"arcana": true}) count as proficient.
    #[test]
    fn scholar_offers_background_fixed_skill() {
        let mut app = wizard_app();
        app.builder.level = 3;
        app.builder.skill_choices = vec!["History".into()];
        // Background with a fixed arcana grant.
        let bg = crate::models::compendium::Background {
            id: 99,
            name: "Test BG".into(),
            source_id: 1,
            source_slug: "XPHB".into(),
            skill_proficiencies: Some(vec![serde_json::json!({"arcana": true})]),
            tool_proficiencies: None,
            language_count: None,
            language_proficiencies: None,
            starting_equipment: None,
            entries: None,
            grants_bonus_feat: false,
            granted_feat_id: None,
            ability_bonuses: None,
            image_url: None,
            fluff_text: None,
        };
        app.builder.bg_id = Some(99);
        app.backgrounds = vec![bg];
        let eligible = expertise_eligible(&app);
        assert!(
            eligible.contains(&"arcana".to_string()),
            "background arcana eligible: {eligible:?}"
        );
        assert!(eligible.contains(&"history".to_string()));
    }

    /// Empty proficient set -> empty eligible set (no slot, no modal).
    #[test]
    fn scholar_empty_when_nothing_proficient() {
        let mut app = wizard_app();
        app.builder.level = 3;
        app.builder.skill_choices = vec![];
        let eligible = expertise_eligible(&app);
        assert!(eligible.is_empty());
    }

    // ── Root cause A2: the selected class and the loaded class detail ──────
    // The tree resolves its class from the *highlighted list row*, but
    // `expertise_eligible` resolves the grant from `builder.class_id`.
    // When those two disagree (the user highlighted the PHB row while
    // class_id is the XPHB id, or vice versa), the eligibility check answers
    // for a different class than the tree renders -> "No expertise available"
    // even though the player picked Arcana/History.

    /// Two wizard rows (PHB + XPHB) as the backend serves them, with the
    /// XPHB detail loaded but the list highlight still on the PHB row.
    fn two_wizards_app() -> App {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        let phb: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 27, "name": "Wizard", "source_slug": "PHB", "hit_die": 6,
            "skill_choices": [], "starting_equipment": {}
        }))
        .unwrap();
        let xphb: crate::models::Class = serde_json::from_value(serde_json::json!({
            "id": 28, "name": "Wizard", "source_slug": "XPHB", "hit_die": 6,
            "skill_choices": [], "starting_equipment": {}
        }))
        .unwrap();
        app.builder.class_id = Some(28); // XPHB is the *chosen* class
        app.builder.level = 3;
        app.classes = vec![phb.clone(), xphb.clone()];
        // Detail currently loaded is the PHB one (stale highlight).
        app.class_detail = Some(ClassDetailResponse {
            class: phb,
            features: vec![],
            subclasses: Vec::new(),
        });
        app.builder.class_search.set_value("wizard");
        app.builder.list_state.select(Some(0)); // highlight = PHB row
        app.builder.skill_choices = vec!["Arcana".into(), "History".into()];
        app
    }

    /// The eligible set must be computed for the class the TREE renders
    /// (the highlighted row), not for a possibly different `class_id`.
    #[test]
    fn expertise_eligible_follows_the_highlighted_class() {
        let app = two_wizards_app();
        // The highlighted row (PHB) is a Wizard -> the Scholar grant applies
        // and the picked skills must be offered.
        let eligible = expertise_eligible(&app);
        assert!(
            eligible.contains(&"arcana".to_string()) && eligible.contains(&"history".to_string()),
            "eligible must follow the highlighted class: {eligible:?}"
        );
    }

    /// Same state, but the highlight is the XPHB row -> still eligible.
    #[test]
    fn expertise_eligible_survives_highlight_change() {
        let mut app = two_wizards_app();
        app.builder.list_state.select(Some(1)); // highlight = XPHB row
        let eligible = expertise_eligible(&app);
        assert!(
            eligible.contains(&"arcana".to_string()) && eligible.contains(&"history".to_string()),
            "eligible must survive a highlight change: {eligible:?}"
        );
    }

    /// The message must not appear while the player really is proficient.
    /// The Enter handler on the expertise slot uses `expertise_eligible`;
    /// with a mismatched class it used to be empty -> wrong message.
    #[test]
    fn expertise_slot_never_reports_unavailable_when_skills_are_picked() {
        let app = two_wizards_app();
        assert!(
            !expertise_eligible(&app).is_empty(),
            "must not report 'No expertise available' when Arcana/History are picked"
        );
    }

    #[test]
    fn edit_mode_saved_skill_counts_as_proficient_for_expertise() {
        use crate::app::submission::EditBaseline;
        use crate::models::app_state::BuilderMode;
        use crate::models::character::{Character, CharacterProficiency};
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(crate::client::ApiClient::new(), rt.handle().clone());
        app.builder.mode = BuilderMode::Edit {
            character_id: uuid::Uuid::nil(),
            baseline: Box::new(EditBaseline {
                character_id: uuid::Uuid::nil(),
                character: Character::default(),
                name: String::new(),
                class_id: None,
                level: 1,
                subclass_id: None,
                classes: Vec::new(),
                proficiencies: vec![CharacterProficiency {
                    id: 1,
                    character_id: uuid::Uuid::nil(),
                    category: "skill".into(),
                    name: "Investigation".into(),
                    proficiency_type: "proficiency".into(),
                    source: Some("class".into()),
                }],
                completed_points: Vec::new(),
                weapon_mastery_choices: Vec::new(),
                known_spells: Vec::new(),
            }),
        };
        app.builder
            .grant_choices
            .insert("28:2:expertise".into(), vec!["Investigation".into()]);
        assert_eq!(expertise_proficiency_gap(&app), None);
    }

    /// ROOT CAUSE (A2): the tree renders the Scholar/Expertise slot from the
    /// *highlighted list row* + the loaded class detail, but `expertise_eligible`
    /// resolved the class from `builder.class_id` — which is only set when the
    /// player explicitly confirms the class row with Enter/Tab. Merely moving
    /// the cursor (which loads the detail and shows the slot) leaves
    /// `class_id == None`, so the slot answered "No expertise available"
    /// even though Arcana/History were picked.
    #[test]
    fn expertise_eligible_works_before_the_class_row_is_confirmed() {
        let mut app = wizard_app();
        // The player only MOVED the cursor: detail is loaded and the tree
        // shows Scholar + Expertise, but the class was never confirmed.
        app.builder.class_id = None;
        app.builder.level = 3;
        app.builder.skill_choices = vec!["Arcana".into(), "History".into()];
        let class = app.classes[0].clone();
        app.builder.class_search.set_value("wizard");
        app.builder.list_state.select(Some(0));

        // Precondition: the tree really shows the expertise slot.
        let rows = build_progression_rows(&app, &class);
        assert!(
            rows.iter().any(|r| matches!(
                r,
                ProgressionRow::DecisionSlot { choice_type, .. } if choice_type == "expertise"
            )),
            "precondition: the tree shows an expertise slot"
        );

        // And the slot must offer the picked skills.
        let eligible = expertise_eligible(&app);
        assert!(
            eligible.contains(&"arcana".to_string()) && eligible.contains(&"history".to_string()),
            "expertise must be available before the class row is confirmed: {eligible:?}"
        );
    }

    /// With the XPHB-only filter on, selecting the first visible "Wizard" row
    /// must resolve to `Wizard [XPHB]` (id 28), not the hidden `Wizard [PHB]`.
    #[test]
    fn filtered_classes_picks_xphb_wizard_when_filter_on() {
        let mut app = two_wizards_app();
        app.builder.xphb_filter_on = true;
        app.builder.list_state.select(Some(0));
        let ids: Vec<i32> = filtered_classes(&app).iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![28], "only Wizard [XPHB] must be visible");
        let picked = highlighted_or_selected_class(&app).expect("a class is highlighted");
        assert_eq!(picked.id, 28, "highlight index must map to the XPHB row");
    }

    #[test]
    fn level_header_formats_single_multiclass_and_over_cap() {
        let mut b = crate::models::app_state::BuilderState {
            level: 3,
            ..Default::default()
        };
        assert_eq!(format_level_header_text(&b), "3");

        b.add_multiclass_entry(crate::models::app_state::BuilderClassEntry {
            class_id: 1,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level: 5,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        })
        .unwrap();
        b.add_multiclass_entry(crate::models::app_state::BuilderClassEntry {
            class_id: 2,
            class_name: "Tactician".into(),
            source_slug: "TacticianR20".into(),
            level: 3,
            subclass_id: None,
            subclass_short_name: Some("Scholar".into()),
            subclass_unlock_level: 3,
        })
        .unwrap();
        assert_eq!(format_level_header_text(&b), "8 (Wizard 5 / Tactician 3)");

        b.ability_method = crate::models::app_state::AbilityMethod::Manual;
        assert!(b.adjust_multiclass_level(1, 13));
        assert_eq!(
            format_level_header_text(&b),
            "21 (Wizard 18 / Tactician 3) (!>20)"
        );
    }

    #[test]
    fn tab_into_background_focuses_search_box() {
        crate::test_env::ensure();
        // Tab saves the create draft under XDG_DATA_HOME, which
        // `save_draft_is_a_noop_in_edit_mode` redirects and removes; hold the same lock.
        let _lock = crate::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut app = wizard_app();
        app.builder.level = 1;
        app.builder.step = CharacterCreationStep::Class;
        app.builder.list_state.select(Some(0));
        app.builder.focus_index = 1;
        handle_key(&mut app, KeyEvent::from(KeyCode::Tab));
        assert_eq!(app.builder.step, CharacterCreationStep::Background);
        assert_eq!(
            app.builder.focus_index, 0,
            "Background must open with the search box focused so typing goes to search"
        );
    }

    const SCHOLAR_GK: &str = "class:xphb:wizard:scholar:2:expertise";

    fn manifest_dp(
        gk: &str,
        lvl: i32,
        class: &str,
        choice: &str,
        required: i32,
        status: DecisionStatus,
    ) -> crate::models::DecisionPoint {
        crate::models::DecisionPoint {
            name: "Scholar".into(),
            level: lvl,
            choice_type: choice.into(),
            required_count: required,
            current_choices: Vec::new(),
            status,
            grant_key: Some(gk.into()),
            class_name: Some(class.into()),
            source_slug: Some("XPHB".into()),
            subclass_short_name: None,
            options: None,
        }
    }

    fn with_manifest(app: &mut App, dps: Vec<crate::models::DecisionPoint>) {
        app.builder.progression_manifest = Some(crate::models::ProgressionManifest {
            character_id: uuid::Uuid::nil(),
            total_level: app.builder.level,
            class_name: "Wizard".into(),
            class_source: "XPHB".into(),
            decision_points: dps,
        });
    }

    fn scholar_app(level: i32) -> App {
        crate::test_env::ensure();
        let mut app = wizard_app();
        app.builder.level = level;
        app.builder.list_state.select(Some(0));
        app
    }

    fn wizard(app: &App) -> crate::models::Class {
        app.classes[0].clone()
    }

    fn expertise_slots(app: &App) -> Vec<(DecisionStatus, Option<String>)> {
        build_progression_rows(app, &wizard(app))
            .into_iter()
            .filter_map(|r| match r {
                ProgressionRow::DecisionSlot {
                    choice_type,
                    status,
                    grant_key,
                    ..
                } if choice_type == "expertise" => Some((status, grant_key)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn manifest_wizard_l2_shows_one_expertise_row() {
        let mut app = scholar_app(2);
        with_manifest(
            &mut app,
            vec![manifest_dp(
                SCHOLAR_GK,
                2,
                "Wizard",
                "expertise",
                1,
                DecisionStatus::Pending,
            )],
        );
        let slots = expertise_slots(&app);
        assert_eq!(slots.len(), 1, "exactly one Expertise row, got {slots:?}");
        assert_eq!(slots[0].1.as_deref(), Some(SCHOLAR_GK));
    }

    #[test]
    fn grant_slot_status_follows_picks_and_level() {
        let mut app = scholar_app(2);
        with_manifest(
            &mut app,
            vec![manifest_dp(
                SCHOLAR_GK,
                2,
                "Wizard",
                "expertise",
                2,
                DecisionStatus::Pending,
            )],
        );
        // Required 2: one pick is Partial, two picks are Complete.
        app.builder
            .grant_choices
            .insert(SCHOLAR_GK.into(), vec!["Arcana".into()]);
        assert_eq!(expertise_slots(&app)[0].0, DecisionStatus::Partial);
        app.builder
            .grant_choices
            .insert(SCHOLAR_GK.into(), vec!["Arcana".into(), "History".into()]);
        assert_eq!(expertise_slots(&app)[0].0, DecisionStatus::Complete);

        // A point above the class level is Locked, whatever the picks say.
        let mut app = scholar_app(1);
        with_manifest(
            &mut app,
            vec![manifest_dp(
                SCHOLAR_GK,
                2,
                "Wizard",
                "expertise",
                1,
                DecisionStatus::Pending,
            )],
        );
        assert_eq!(expertise_slots(&app)[0].0, DecisionStatus::Locked);
    }

    #[test]
    fn unlocked_grant_slots_gate_tab_and_locked_ones_do_not() {
        let mut app = scholar_app(2);
        with_manifest(
            &mut app,
            vec![manifest_dp(
                SCHOLAR_GK,
                2,
                "Wizard",
                "expertise",
                1,
                DecisionStatus::Pending,
            )],
        );
        assert!(
            has_unfulfilled_choices(&app),
            "pending unlocked slot blocks Tab"
        );
        app.builder
            .grant_choices
            .insert(SCHOLAR_GK.into(), vec!["Arcana".into()]);
        assert!(
            !has_unfulfilled_choices(&app),
            "complete slot does not block"
        );

        let mut app = scholar_app(2);
        with_manifest(
            &mut app,
            vec![manifest_dp(
                "class:xphb:wizard:scholar:9:expertise",
                9,
                "Wizard",
                "expertise",
                1,
                DecisionStatus::Pending,
            )],
        );
        assert!(
            !has_unfulfilled_choices(&app),
            "locked slot never blocks Tab"
        );
    }

    #[test]
    fn enter_on_expertise_slot_opens_picker_with_scholar_skills() {
        let mut app = scholar_app(2);
        app.builder.skill_choices = vec!["Arcana".into(), "Athletics".into()];
        with_manifest(
            &mut app,
            vec![manifest_dp(
                SCHOLAR_GK,
                2,
                "Wizard",
                "expertise",
                1,
                DecisionStatus::Pending,
            )],
        );
        let idx = build_progression_rows(&app, &wizard(&app))
            .iter()
            .position(|r| matches!(r, ProgressionRow::DecisionSlot { choice_type, .. } if choice_type == "expertise"))
            .expect("expertise row");
        app.builder.feature_cursor = idx;
        app.builder.focus_index = 1;
        handle_key(&mut app, KeyEvent::from(KeyCode::Enter));
        let picker = app
            .builder
            .active_grant_picker
            .as_ref()
            .expect("picker opens");
        assert_eq!(picker.grant_key.as_deref(), Some(SCHOLAR_GK));
        assert_eq!(
            picker.options,
            vec![
                "Arcana".to_string(),
                "History (not proficient yet)".to_string(),
                "Investigation (not proficient yet)".to_string(),
                "Medicine (not proficient yet)".to_string(),
                "Nature (not proficient yet)".to_string(),
                "Religion (not proficient yet)".to_string(),
            ]
        );
    }

    #[test]
    fn other_class_manifest_points_are_filtered_out() {
        let mut app = scholar_app(2);
        with_manifest(
            &mut app,
            vec![
                manifest_dp(
                    "class:tacticianr20:tactician:polyglot:1:language",
                    1,
                    "Tactician",
                    "language",
                    2,
                    DecisionStatus::Pending,
                ),
                manifest_dp(
                    SCHOLAR_GK,
                    2,
                    "Wizard",
                    "expertise",
                    1,
                    DecisionStatus::Pending,
                ),
            ],
        );
        let rows = build_progression_rows(&app, &wizard(&app));
        assert!(rows.iter().all(|r| !matches!(
            r,
            ProgressionRow::DecisionSlot { grant_key: Some(g), .. } if g.starts_with("class:tacticianr20")
        )));
        assert_eq!(expertise_slots(&app).len(), 1);
    }
}

#[cfg(test)]
mod multiclass_tests {
    use super::*;
    use crate::client::ApiClient;
    use crate::models::app_state::BuilderClassEntry;
    use crate::models::compendium::{ClassDetailResponse, SubclassWithFeatures};
    use serde_json::json;

    fn class(id: i32, name: &str, slug: &str) -> crate::models::Class {
        serde_json::from_value(json!({
            "id": id,
            "name": name,
            "source_slug": slug,
            "hit_die": 6,
            "skill_choices": [],
            "starting_equipment": {}
        }))
        .expect("class fixture")
    }

    fn tactician_scholar_detail() -> ClassDetailResponse {
        let scholar: SubclassWithFeatures = serde_json::from_value(json!({
            "subclass": {
                "id": 113,
                "name": "Scholar",
                "short_name": "Scholar",
                "source_slug": "TacticianR20",
                "class_name": "Tactician",
                "class_source": "TacticianR20",
                "unlock_level": 3
            },
            "features": []
        }))
        .expect("subclass fixture");
        ClassDetailResponse {
            class: class(9, "Tactician", "TacticianR20"),
            features: Vec::new(),
            subclasses: vec![scholar],
        }
    }

    /// Wizard (primary) and Tactician are both listed; the wizard detail is loaded.
    fn multiclass_app() -> App {
        crate::test_env::ensure();
        // Leaked so the runtime handle stays valid for detail loads inside the test.
        let rt: &'static tokio::runtime::Runtime =
            Box::leak(Box::new(tokio::runtime::Runtime::new().expect("runtime")));
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        app.classes = vec![
            class(7, "Wizard", "XPHB"),
            class(9, "Tactician", "TacticianR20"),
        ];
        app.class_detail = Some(ClassDetailResponse {
            class: class(7, "Wizard", "XPHB"),
            features: Vec::new(),
            subclasses: Vec::new(),
        });
        app.builder.step = CharacterCreationStep::Class;
        app.builder.list_state.select(Some(0));
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        handle_key(app, KeyEvent::from(code));
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, KeyCode::Char(c));
        }
    }

    /// Wizard highlighted in the left list, nothing confirmed yet, with a
    /// real-shaped skill block (choose 2) so skill slots are generated.
    fn unconfirmed_wizard_app() -> App {
        let mut app = multiclass_app();
        app.classes[0] = serde_json::from_value(json!({
            "id": 7,
            "name": "Wizard",
            "source_slug": "XPHB",
            "hit_die": 6,
            "skill_choices": [{"choose": 2, "from": ["arcana", "history", "investigation"]}],
            "starting_equipment": {}
        }))
        .expect("wizard fixture");
        app.class_detail = Some(ClassDetailResponse {
            class: app.classes[0].clone(),
            features: Vec::new(),
            subclasses: Vec::new(),
        });
        app
    }

    #[test]
    fn plus_twice_confirms_highlighted_class_first() {
        let mut app = unconfirmed_wizard_app();
        press(&mut app, KeyCode::Char('+'));
        press(&mut app, KeyCode::Char('+'));
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.multiclass_entries[0].class_id, 7);
        assert_eq!(app.builder.multiclass_entries[0].level, 3);
        assert_eq!(app.builder.class_id, Some(7));
        let class = app.classes[0].clone();
        let rows = build_progression_rows(&app, &class);
        let slots: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                ProgressionRow::DecisionSlot { choice_type, .. }
                    if choice_type.starts_with("skill_proficiency:") =>
                {
                    Some(choice_type.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(slots, vec!["skill_proficiency:0", "skill_proficiency:1"]);
    }

    #[test]
    fn right_arrow_confirms_highlighted_class_when_nothing_confirmed() {
        let mut app = unconfirmed_wizard_app();
        press(&mut app, KeyCode::Right);
        assert_eq!(app.builder.focus_index, 1);
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.multiclass_entries[0].class_id, 7);
        assert_eq!(app.builder.class_id, Some(7));
    }

    #[test]
    fn s_confirms_highlighted_class_when_nothing_confirmed() {
        let mut app = unconfirmed_wizard_app();
        app.builder.focus_index = 1;
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.multiclass_entries[0].class_id, 7);
        assert_eq!(app.builder.class_id, Some(7));
    }

    #[test]
    fn add_switch_and_remove_multiclass_via_keys() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter); // confirm Wizard as primary
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.multiclass_entries[0].class_id, 7);
        assert_eq!(app.builder.focus_index, 1);

        press(&mut app, KeyCode::Char('a'));
        assert!(app.builder.adding_multiclass);
        assert_eq!(app.builder.focus_index, 0);
        type_text(&mut app, "tact");
        assert_eq!(app.builder.class_search.value(), "tact");
        press(&mut app, KeyCode::Enter);

        assert!(!app.builder.adding_multiclass);
        assert_eq!(app.builder.multiclass_entries.len(), 2);
        let added = &app.builder.multiclass_entries[1];
        assert_eq!((added.class_name.as_str(), added.level), ("Tactician", 1));
        assert_eq!(app.builder.active_multiclass_index, 1);
        assert_eq!(app.builder.focus_index, 1);

        press(&mut app, KeyCode::Char(']'));
        assert_eq!(app.builder.active_multiclass_index, 0);
        press(&mut app, KeyCode::Char('['));
        assert_eq!(app.builder.active_multiclass_index, 1);

        press(&mut app, KeyCode::Delete);
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.active_multiclass_index, 0);
        assert_eq!(app.builder.class_id, Some(7));
    }

    #[test]
    fn esc_cancels_adding_without_leaving_builder() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Esc);
        assert!(!app.builder.adding_multiclass);
        assert_eq!(app.builder.focus_index, 1);
        assert_eq!(app.builder.multiclass_entries.len(), 1);
    }

    #[test]
    fn add_is_refused_at_level_cap() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        app.builder.multiclass_entries[0].level = 20;
        app.builder.sync_primary_fields_from_entries();
        press(&mut app, KeyCode::Char('a'));
        assert!(!app.builder.adding_multiclass);
        assert_eq!(app.status_msg, "Total character level cannot exceed 20.");
    }

    #[test]
    fn plus_minus_touch_only_the_active_secondary() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        app.builder.multiclass_entries.push(BuilderClassEntry {
            class_id: 9,
            class_name: "Tactician".into(),
            source_slug: "TacticianR20".into(),
            level: 1,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        });
        app.builder.active_multiclass_index = 1;
        app.class_detail = Some(tactician_scholar_detail());

        press(&mut app, KeyCode::Char('+'));
        press(&mut app, KeyCode::Char('+'));
        assert_eq!(app.builder.multiclass_entries[1].level, 3);
        assert_eq!(
            app.builder.multiclass_entries[0].level, 1,
            "primary untouched"
        );
        assert_eq!(app.builder.level, 1, "legacy primary mirror untouched");
        assert!(
            app.builder.show_subclass_modal,
            "modal opens at unlock level"
        );

        // Confirm the subclass in the modal: written to the active entry only.
        app.builder.show_subclass_modal = true;
        app.builder.subclass_list_state.select(Some(0));
        crate::ui::builder::handle_key(&mut app, KeyEvent::from(KeyCode::Enter));
        assert_eq!(app.builder.multiclass_entries[1].subclass_id, Some(113));
        assert_eq!(
            app.builder.multiclass_entries[1]
                .subclass_short_name
                .as_deref(),
            Some("Scholar")
        );
        assert_eq!(app.builder.multiclass_entries[0].subclass_id, None);
        assert_eq!(app.builder.subclass_id, None);

        // Dropping below the unlock level clears only the secondary's subclass.
        press(&mut app, KeyCode::Char('-'));
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.builder.multiclass_entries[1].level, 1);
        assert_eq!(app.builder.multiclass_entries[1].subclass_id, None);
    }

    #[test]
    fn unfulfilled_choice_reports_pending_secondary_class() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        app.builder.multiclass_entries.push(BuilderClassEntry {
            class_id: 9,
            class_name: "Tactician".into(),
            source_slug: "TacticianR20".into(),
            level: 3,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        });
        app.builder.level = 1;
        app.builder.sync_primary_fields_from_entries();
        assert_eq!(app.builder.multiclass_entries[0].level, 1);
        assert!(has_unfulfilled_choices(&app));
        assert_eq!(unfulfilled_choice_class(&app).as_deref(), Some("Tactician"));

        app.builder.multiclass_entries[1].subclass_id = Some(113);
        assert_eq!(unfulfilled_choice_class(&app), None);
        assert!(!has_unfulfilled_choices(&app));
    }

    #[test]
    fn tab_names_the_class_that_blocks_progress() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        app.builder.multiclass_entries.push(BuilderClassEntry {
            class_id: 9,
            class_name: "Tactician".into(),
            source_slug: "TacticianR20".into(),
            level: 3,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        });
        app.builder.sync_primary_fields_from_entries();
        app.builder.step = CharacterCreationStep::Class;
        app.builder.list_state.select(Some(0));
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.builder.step, CharacterCreationStep::Class);
        assert_eq!(
            app.status_msg,
            "Complete Tactician's choices for its current level first."
        );
    }

    fn tactician_entry(level: i32) -> BuilderClassEntry {
        BuilderClassEntry {
            class_id: 9,
            class_name: "Tactician".into(),
            source_slug: "TacticianR20".into(),
            level,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        }
    }

    /// Wizard 5 (primary) + Tactician 3, Wizard active.
    fn wizard_tactician_app() -> App {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        app.builder.multiclass_entries[0].level = 5;
        app.builder.multiclass_entries.push(tactician_entry(3));
        app.builder.sync_primary_fields_from_entries();
        app.builder.active_multiclass_index = 0;
        app
    }

    /// Edit mode whose baseline saved Wizard at `level` (and nothing else).
    fn edit_app_with_saved_wizard(level: i32) -> App {
        let mut app = multiclass_app();
        let mut entry = BuilderClassEntry {
            class_id: 7,
            class_name: "Wizard".into(),
            source_slug: "XPHB".into(),
            level,
            subclass_id: None,
            subclass_short_name: None,
            subclass_unlock_level: 3,
        };
        entry.level = level;
        app.builder.multiclass_entries = vec![entry.clone()];
        app.builder.sync_primary_fields_from_entries();
        app.builder.mode = crate::models::app_state::BuilderMode::Edit {
            character_id: uuid::Uuid::nil(),
            baseline: Box::new(crate::app::submission::EditBaseline {
                character_id: uuid::Uuid::nil(),
                character: crate::models::character::Character::default(),
                name: "Biru".into(),
                class_id: Some(7),
                level,
                subclass_id: None,
                classes: vec![entry],
                proficiencies: Vec::new(),
                completed_points: Vec::new(),
                weapon_mastery_choices: Vec::new(),
                known_spells: Vec::new(),
            }),
        };
        app.builder.focus_index = 1;
        app
    }

    #[test]
    fn class_panel_lines_show_levels_active_marker_and_add_row() {
        let app = wizard_tactician_app();
        let lines = class_panel_lines(&app);
        assert_eq!(lines.len(), 3, "two classes plus the add row");
        assert!(
            lines[0].starts_with("▶ Wizard [XPHB]  Lv 5"),
            "{}",
            lines[0]
        );
        assert!(
            lines[1].starts_with("  Tactician [TacticianR20]  Lv 3"),
            "{}",
            lines[1]
        );
        assert_eq!(lines[2], "  + Add a class [a]");
        assert_eq!(
            format_level_header_text(&app.builder),
            "8 (Wizard 5 / Tactician 3)"
        );
    }

    #[test]
    fn class_panel_shows_level_20_note_instead_of_add_row() {
        let mut app = wizard_tactician_app();
        app.builder.multiclass_entries[0].level = 17;
        let lines = class_panel_lines(&app);
        assert_eq!(lines.last().map(String::as_str), Some("  Level 20 reached"));
    }

    #[test]
    fn digit_keys_switch_the_shown_class() {
        let mut app = wizard_tactician_app();
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.builder.active_multiclass_index, 1);
        press(&mut app, KeyCode::Char('1'));
        assert_eq!(app.builder.active_multiclass_index, 0);
        press(&mut app, KeyCode::Char('3'));
        assert_eq!(app.builder.active_multiclass_index, 0, "no third class");
    }

    #[test]
    fn d_removes_the_active_secondary() {
        let mut app = wizard_tactician_app();
        press(&mut app, KeyCode::Char('2'));
        press(&mut app, KeyCode::Char('d'));
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.multiclass_entries[0].class_id, 7);
        assert_eq!(app.builder.active_multiclass_index, 0);
    }

    #[test]
    fn minus_at_level_one_removes_secondary_but_not_primary() {
        let mut app = wizard_tactician_app();
        app.builder.multiclass_entries[1].level = 1;
        press(&mut app, KeyCode::Char('2'));
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.builder.multiclass_entries.len(), 1);

        press(&mut app, KeyCode::Char('1'));
        app.builder.multiclass_entries[0].level = 1;
        app.builder.sync_primary_fields_from_entries();
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.builder.multiclass_entries.len(), 1, "primary kept");
        assert_eq!(app.status_msg, "Wizard is already level 1.");
    }

    #[test]
    fn enter_on_already_added_class_switches_without_changing_primary() {
        let mut app = wizard_tactician_app();
        app.builder.focus_index = 0;
        app.builder.class_search.clear();
        app.builder.list_state.select(Some(1)); // Tactician in the list
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.builder.active_multiclass_index, 1);
        assert_eq!(app.builder.focus_index, 1);
        assert_eq!(app.builder.class_id, Some(7), "primary unchanged");
        assert_eq!(app.builder.multiclass_entries.len(), 2);
        assert_eq!(
            app.status_msg,
            "Showing Tactician. Use +/- to change its level."
        );
    }

    #[test]
    fn enter_on_new_class_opens_popup_and_add_option_adds_multiclass() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter); // Wizard primary
        app.builder.focus_index = 0;
        app.builder.list_state.select(Some(1)); // Tactician, not yet added
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.builder.class_choice_prompt, Some(9));
        assert_eq!(
            app.builder.multiclass_entries.len(),
            1,
            "nothing applied yet"
        );

        press(&mut app, KeyCode::Enter); // option 0 = add
        assert_eq!(app.builder.class_choice_prompt, None);
        assert_eq!(app.builder.multiclass_entries.len(), 2);
        assert_eq!(app.builder.multiclass_entries[1].class_id, 9);
        assert_eq!(app.builder.multiclass_entries[1].level, 1);
        assert_eq!(app.builder.class_id, Some(7));
    }

    #[test]
    fn enter_on_new_class_popup_replace_option_changes_primary() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        app.builder.focus_index = 0;
        app.builder.list_state.select(Some(1));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.builder.class_choice_cursor, 1);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.builder.class_choice_prompt, None);
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.multiclass_entries[0].class_id, 9);
        assert_eq!(app.builder.class_id, Some(9));
        assert_eq!(app.builder.focus_index, 1);
    }

    #[test]
    fn enter_on_new_class_popup_esc_closes_without_change() {
        let mut app = multiclass_app();
        press(&mut app, KeyCode::Enter);
        app.builder.focus_index = 0;
        app.builder.list_state.select(Some(1));
        press(&mut app, KeyCode::Enter);
        assert!(app.builder.class_choice_prompt.is_some());
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.builder.class_choice_prompt, None);
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.builder.class_id, Some(7));
    }

    #[test]
    fn edit_mode_lowers_a_saved_class_with_drop_status() {
        let mut app = edit_app_with_saved_wizard(5);
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.builder.multiclass_entries[0].level, 4);
        assert_eq!(app.status_msg, "Wizard will drop to level 4 on save.");
        press(&mut app, KeyCode::Char('+'));
        assert_eq!(app.builder.multiclass_entries[0].level, 5);
    }

    #[test]
    fn edit_mode_removes_a_saved_secondary_class_on_save() {
        let mut app = edit_app_with_saved_wizard(5);
        let rogue = BuilderClassEntry {
            class_id: 11,
            class_name: "Rogue".into(),
            ..tactician_entry(2)
        };
        app.builder.multiclass_entries.push(rogue.clone());
        if let crate::models::app_state::BuilderMode::Edit { baseline, .. } = &mut app.builder.mode
        {
            baseline.classes.push(rogue);
        }
        app.builder.active_multiclass_index = 1;
        press(&mut app, KeyCode::Char('d'));
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.status_msg, "Rogue will be removed on save.");
    }

    #[test]
    fn edit_mode_still_refuses_removing_the_primary_class() {
        let mut app = edit_app_with_saved_wizard(5);
        app.builder.active_multiclass_index = 0;
        press(&mut app, KeyCode::Char('d'));
        assert_eq!(app.builder.multiclass_entries.len(), 1);
        assert_eq!(app.status_msg, "The primary class cannot be removed here.");
    }

    #[test]
    fn panel_warns_about_levels_removed_by_a_lowered_class() {
        let mut app = edit_app_with_saved_wizard(5);
        app.builder.multiclass_entries[0].level = 3;
        let lines = class_panel_lines(&app);
        assert!(
            lines[0].ends_with("(saved Lv 5)  ⚠ Lv 4–5 choices will be removed on save"),
            "{}",
            lines[0]
        );
        app.builder.multiclass_entries[0].level = 4;
        let lines = class_panel_lines(&app);
        assert!(
            lines[0].ends_with("⚠ Lv 5 choices will be removed on save"),
            "{}",
            lines[0]
        );
    }

    #[test]
    fn panel_marks_a_removed_saved_class_with_an_error_row_before_add() {
        let mut app = edit_app_with_saved_wizard(5);
        app.builder.multiclass_entries = vec![tactician_entry(2)];
        app.builder.active_multiclass_index = 0;
        let lines = class_panel_lines(&app);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].starts_with("▶ Tactician"), "{}", lines[0]);
        assert_eq!(lines[1], "  ✗ Wizard (saved Lv 5) will be removed on save");
        assert_eq!(lines[2], "  + Add a class [a]");
    }

    #[test]
    fn edit_mode_allows_lowering_a_class_added_this_session() {
        let mut app = edit_app_with_saved_wizard(5);
        app.builder.multiclass_entries.push(tactician_entry(2));
        app.builder.active_multiclass_index = 1;
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.builder.multiclass_entries[1].level, 1);
        press(&mut app, KeyCode::Char('-'));
        assert_eq!(app.builder.multiclass_entries.len(), 1, "new class removed");
    }

    #[test]
    fn class_step_help_follows_focus_and_mode() {
        let mut app = wizard_tactician_app();
        app.builder.focus_index = 0;
        assert_eq!(
            class_step_help(&app),
            "Type to search   ↑↓ move   Enter choose class   x XPHB filter   → progression   Tab next step"
        );
        app.builder.focus_index = 1;
        assert_eq!(
            class_step_help(&app),
            "+/- level of ▶ class   1-9 or [ ] switch class   a add class   d remove class   s subclass   J/K move   Enter choose   Tab next step"
        );
        app.builder.adding_multiclass = true;
        assert_eq!(
            class_step_help(&app),
            "Type to search   ↑↓ move   Enter add class   Esc cancel"
        );
        app.builder.adding_multiclass = false;
        app.builder.class_choice_prompt = Some(9);
        assert_eq!(
            class_step_help(&app),
            "↑↓ choose   Enter confirm   Esc cancel"
        );
        app.builder.class_choice_prompt = None;
        app.builder.multiclass_entries.clear();
        app.builder.focus_index = 1;
        assert!(class_step_help(&app).starts_with("←→ switch pane"));
    }

    #[test]
    fn asi_reference_scores_ignore_active_character_in_create_mode() {
        let mut app = multiclass_app();
        app.active_character = Some(crate::models::character::Character {
            strength: 20,
            ..Default::default()
        });
        app.builder.abilities = [8, 8, 8, 8, 8, 8];
        app.builder.bg_ability_bonuses = [1, 0, 0, 0, 0, 0];
        assert_eq!(
            crate::ui::builder::asi_reference_scores(&app),
            [9, 8, 8, 8, 8, 8]
        );
    }

    #[test]
    fn asi_reference_scores_use_saved_character_in_edit_mode() {
        let mut app = edit_app_with_saved_wizard(5);
        if let crate::models::app_state::BuilderMode::Edit { baseline, .. } = &mut app.builder.mode
        {
            baseline.character.strength = 15;
        }
        app.builder.abilities = [8, 8, 8, 8, 8, 8];
        assert_eq!(crate::ui::builder::asi_reference_scores(&app)[0], 15);
    }

    #[test]
    fn left_pane_search_accepts_vim_letters() {
        for word in ["Paladin", "Warlock", "Monk", "Fighter"] {
            let mut app = multiclass_app();
            app.builder.focus_index = 0;
            type_text(&mut app, word);
            assert_eq!(app.builder.focus_index, 0, "{word}: focus left the list");
            assert_eq!(
                app.builder.class_search.value(),
                word,
                "{word}: search text"
            );
            assert!(
                app.builder.multiclass_entries.is_empty(),
                "{word}: a class was confirmed"
            );
        }
    }

    #[test]
    fn right_pane_vim_keys_and_left_pane_h_still_navigate() {
        let mut app = multiclass_app();
        app.builder.focus_index = 1;
        app.builder.feature_cursor = 2;
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(app.builder.feature_cursor, 3);
        press(&mut app, KeyCode::Char('k'));
        assert_eq!(app.builder.feature_cursor, 2);
        press(&mut app, KeyCode::Char('h'));
        assert_eq!(app.builder.focus_index, 0);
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

    fn app_with_skills(skills: &[&str]) -> App {
        crate::test_env::ensure();
        let rt: &'static tokio::runtime::Runtime =
            Box::leak(Box::new(tokio::runtime::Runtime::new().expect("runtime")));
        let mut app = App::new(crate::client::ApiClient::new(), rt.handle().clone());
        app.builder.skill_choices = skills.iter().map(|s| s.to_string()).collect();
        app
    }

    const GK: &str = "class:tacticianr20:tactician:expertise:3:expertise";

    #[test]
    fn non_proficient_option_shows_suffix_but_commit_stores_plain_name() {
        let mut app = app_with_skills(&["Investigation"]);
        let dp = expertise_dp(GK);
        let options = expertise_options(&app, &dp, GK);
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
        app.builder.active_grant_picker = Some(picker);
        crate::ui::builder::handle_key(&mut app, KeyEvent::from(KeyCode::Enter));
        assert!(
            app.builder.active_grant_picker.is_none(),
            "picker committed"
        );
        assert_eq!(
            app.builder.grant_choices.get(GK),
            Some(&vec!["Arcana".to_string()])
        );
    }

    #[test]
    fn expertise_gap_blocks_save_until_skill_is_proficient() {
        let mut app = app_with_skills(&[]);
        app.builder
            .grant_choices
            .insert(GK.into(), vec!["Arcana".into()]);
        assert_eq!(expertise_proficiency_gap(&app).as_deref(), Some("Arcana"));
        app.builder.background_skill_replacements = vec!["Arcana".into()];
        assert_eq!(expertise_proficiency_gap(&app), None);
    }

    #[test]
    fn expertise_gap_reads_legacy_single_expertise_choice() {
        let mut app = app_with_skills(&[]);
        app.builder.expertise_choice = Some("History".into());
        assert_eq!(expertise_proficiency_gap(&app).as_deref(), Some("History"));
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
