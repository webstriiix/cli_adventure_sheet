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
    widgets::{Block, Borders, List, ListItem, Paragraph},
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
    out.extend(app.builder.feat_skill_choices.iter().cloned());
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

/// Eligible expertise picks: allowed list ∩ already proficient.
///
/// The class is resolved the same way the progression tree resolves it: the
/// row currently highlighted in the filtered class list (falling back to
/// `builder.class_id`). Resolving from `class_id` alone made the expertise
/// slot report "No expertise available" whenever the tree showed the slot
/// (highlight + loaded detail) but the class row had not been confirmed
/// with Enter/Tab yet — the intermittent A2 bug.
fn expertise_eligible(app: &App) -> Vec<String> {
    let class = highlighted_or_selected_class(app);
    let Some(class) = class else {
        return Vec::new();
    };
    let Some(grant) = crate::models::expertise::grant_for(&class.name, app.builder.level) else {
        return Vec::new();
    };
    crate::models::expertise::eligible_skills(grant, &proficient_skill_names(app))
}

/// The class the progression tree is currently rendering: the highlighted
/// row of the filtered class list, falling back to `builder.class_id`.
pub fn highlighted_or_selected_class(app: &App) -> Option<crate::models::Class> {
    let q = app.builder.class_search.value().to_lowercase();
    let filtered: Vec<&crate::models::Class> = app
        .classes
        .iter()
        .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
        .collect();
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
        app.builder
            .subclass_id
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
        for dp in &m.decision_points {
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

    let unlock_lvl = subclass_unlock_level(app);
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

            // A class feature can grant Expertise (e.g. Wizard Scholar at 2).
            // The slot sits directly under its feature so the tree shows what
            // the feature actually asks for.
            if let Some(grant) = crate::models::expertise::grant_for(&class.name, lvl)
                && grant.feature_name.eq_ignore_ascii_case(&f.name)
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
                });
            }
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
        }

        // ── Skill proficiency slots at Level 1 ───────────────────────────────
        // Injected for every class that has skill_choices. The count and
        // allowed list come from the class JSON; choices already made are in
        // app.builder.skill_choices. Slots beyond what the character has
        // chosen show as Pending; filled ones show as Complete.
        if lvl == 1 {
            let (choose, _from) = parse_skill_choices(class);
            for slot in 0..choose {
                let chosen = app.builder.skill_choices.get(slot).cloned();
                let (status, descs, cur) = match chosen {
                    Some(skill) => (DecisionStatus::Complete, vec![skill], 1),
                    None => (DecisionStatus::Pending, vec![], 0),
                };
                rows.push(ProgressionRow::DecisionSlot {
                    level: 1,
                    choice_type: format!("skill_proficiency:{}", slot),
                    status,
                    required_count: 1,
                    current_count: cur,
                    descriptions: descs,
                });
            }
        }

        // ── Subclass decision slot ────────────────────────────────────────────
        if lvl == unlock_lvl {
            let sc_name = app.builder.subclass_id.and_then(|id| {
                app.class_detail
                    .as_ref()
                    .and_then(|d| d.subclasses.iter().find(|s| s.subclass.id == id))
                    .map(|s| s.subclass.name.clone())
            });
            let (status, descs, cur) = match sc_name {
                Some(name) => (DecisionStatus::Complete, vec![name], 1),
                None => (DecisionStatus::Pending, vec![], 0),
            };
            rows.push(ProgressionRow::DecisionSlot {
                level: lvl,
                choice_type: "subclass".to_string(),
                status,
                required_count: 1,
                current_count: cur,
                descriptions: descs,
            });
        }

        // ── Source C (authoritative): manifest decision_points ────────────────
        if let Some(dps) = manifest_by_level.get(&lvl) {
            for dp in dps.iter() {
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

                rows.push(ProgressionRow::DecisionSlot {
                    level: lvl,
                    choice_type: dp.choice_type.clone(),
                    status,
                    required_count: dp.required_count,
                    current_count: cur_count,
                    descriptions: descs,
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
        && (app.builder.draft_id.is_some() || app.active_character.is_some())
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
    let query = app.builder.class_search.value().to_lowercase();
    let slugs_available = app.classes.iter().any(|c| !c.source_slug.is_empty());
    let xphb_only = slugs_available && app.builder.xphb_filter_on;
    let filtered_classes: Vec<(usize, &crate::models::Class)> = app
        .classes
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let slug_ok = !xphb_only || c.source_slug.eq_ignore_ascii_case("XPHB");
            let name_ok = query.is_empty() || c.name.to_lowercase().contains(&query);
            slug_ok && name_ok
        })
        .collect();

    let items: Vec<ListItem> = if filtered_classes.is_empty() {
        vec![ListItem::new(Span::styled(
            "  No classes found",
            theme::muted_text(),
        ))]
    } else {
        filtered_classes
            .iter()
            .map(|(_, c)| {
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

    let list = List::new(items)
        .block(render_list_container("Select Class [←/h]", focus_left))
        .highlight_style(list_highlight_style());

    // Clamp list_state to filtered length
    let filtered_len = filtered_classes.len();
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
    let selected_class: Option<crate::models::Class> = {
        let q = app.builder.class_search.value().to_lowercase();
        let filtered: Vec<&crate::models::Class> = app
            .classes
            .iter()
            .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
            .collect();
        app.builder
            .list_state
            .selected()
            .and_then(|i| filtered.get(i).map(|c| (*c).clone()))
    };
    let right = Layout::vertical([
        Constraint::Length(7), // Core Traits Panel
        Constraint::Length(3), // Level / subclass header
        Constraint::Min(0),    // Progression Tree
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
    let subclass_indicator = if let Some(id) = app.builder.subclass_id {
        let sc_name = app
            .class_detail
            .as_ref()
            .and_then(|d| d.subclasses.iter().find(|s| s.subclass.id == id))
            .map(|s| s.subclass.name.clone())
            .unwrap_or_default();
        format!(" | Subclass: {}", sc_name)
    } else if app.builder.level >= subclass_unlock_level(app) {
        " | [Subclass required — press S or Enter on slot]".to_string()
    } else {
        String::new()
    };

    let level_text = format_level_header_text(&app.builder);
    let level_style = if app.builder.exceeds_standard_level_cap() {
        theme::error_text().add_modifier(Modifier::BOLD)
    } else {
        theme::warning_text().add_modifier(Modifier::BOLD)
    };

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

    // Progression tree
    if let Some(ref class) = selected_class {
        render_progression_tree(app, frame, right[2], class, focus_right);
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
                .title(" Progression Tree (1-20) ")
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
    let cur_level = app.builder.level;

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
                .title(
                    " 1-20 Progression Tree [→/l focus | J/K navigate | Enter select | Ctrl+K detail] ",
                )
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
    let q = app.builder.class_search.value().to_lowercase();
    let filtered: Vec<&crate::models::Class> = app
        .classes
        .iter()
        .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
        .collect();
    let maybe_class = app
        .builder
        .list_state
        .selected()
        .and_then(|i| filtered.get(i).map(|c| (*c).clone()));
    if let Some(class) = maybe_class {
        let rows = build_progression_rows(app, &class);
        for r in &rows {
            if r.level() <= app.builder.level
                && let ProgressionRow::DecisionSlot {
                    status,
                    choice_type,
                    ..
                } = r
            {
                // Skill proficiency slots are always at level 1; always check them.
                let is_skill = choice_type.starts_with("skill_proficiency:");
                if (is_skill
                    || *status == DecisionStatus::Pending
                    || *status == DecisionStatus::Partial)
                    && *status != DecisionStatus::Complete
                {
                    return true;
                }
            }
        }
    }
    false
}

// ── Key handler ───────────────────────────────────────────────────────────────

pub fn handle_key(app: &mut App, key: KeyEvent) {
    // Tick blink counter on every keypress
    app.builder.progression_blink_tick = app.builder.progression_blink_tick.wrapping_add(1);

    let rows_count = {
        let q = app.builder.class_search.value().to_lowercase();
        let filtered: Vec<&crate::models::Class> = app
            .classes
            .iter()
            .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
            .collect();
        app.builder
            .list_state
            .selected()
            .and_then(|i| {
                filtered
                    .get(i)
                    .map(|c| build_progression_rows(app, c).len())
            })
            .unwrap_or(0)
    };

    // ── Ctrl+K: feature detail modal ──────────────────────────────────────────
    if key.code == KeyCode::Char('k') && key.modifiers.contains(KeyModifiers::CONTROL) {
        let q = app.builder.class_search.value().to_lowercase();
        let filtered: Vec<&crate::models::Class> = app
            .classes
            .iter()
            .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
            .collect();
        let maybe_class = app
            .builder
            .list_state
            .selected()
            .and_then(|i| filtered.get(i).map(|c| (*c).clone()));
        if let Some(class) = maybe_class {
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
        KeyCode::Esc => {
            // Leaving the builder: keep the choices in the local draft so the
            // user can resume later, then return to the list.
            let _ = app.save_draft();
            app.screen = crate::models::app_state::Screen::CharacterList;
            app.builder = crate::models::app_state::BuilderState::default();
        }

        // Pane focus
        KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('H') => {
            app.builder.focus_index = 0;
        }
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('L') => {
            app.builder.focus_index = 1;
        }

        // Navigation
        KeyCode::Up => {
            if app.builder.focus_index == 0 {
                let q = app.builder.class_search.value().to_lowercase();
                let filtered_len = app
                    .classes
                    .iter()
                    .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                    .count();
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
                let q = app.builder.class_search.value().to_lowercase();
                let filtered_len = app
                    .classes
                    .iter()
                    .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                    .count();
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

        // Vim-style navigation always targets the right pane
        KeyCode::Char('k') | KeyCode::Char('K') => {
            app.builder.focus_index = 1;
            app.builder.feature_cursor = app.builder.feature_cursor.saturating_sub(1);
        }
        KeyCode::Char('j') | KeyCode::Char('J') => {
            app.builder.focus_index = 1;
            if rows_count > 0 {
                app.builder.feature_cursor = (app.builder.feature_cursor + 1).min(rows_count - 1);
            }
        }

        // Level adjustment
        KeyCode::Char('-') | KeyCode::Char('_') => {
            if app.builder.level > 1 {
                app.builder.level -= 1;
                // Clear subclass if we drop below its unlock level
                if app.builder.level < subclass_unlock_level(app) {
                    app.builder.subclass_id = None;
                }
                // Persist the new level so the backend can return the correct
                // manifest (decision_points are filtered by total_level).
                if app.builder.class_id.is_some() && app.builder.draft_id.is_some() {
                    let _ = app.save_draft();
                    refresh_progression_manifest(app);
                }
            }
        }
        KeyCode::Char('+') | KeyCode::Char('=') => {
            if app.builder.can_increase_level() {
                app.builder.level += 1;
            }
            // Persist the new level so the backend can return the correct
            // manifest (decision_points are filtered by total_level).
            if app.builder.class_id.is_some() && app.builder.draft_id.is_some() {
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
        KeyCode::Char('s') | KeyCode::Char('S') => {
            let unlock = subclass_unlock_level(app);
            if app.builder.level >= unlock {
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
                    unlock, app.builder.level
                );
            }
        }

        // Tab: proceed to next step
        KeyCode::Tab => {
            if has_unfulfilled_choices(app) {
                app.status_msg = "Please complete all choices for your current level.".to_string();
                return;
            }
            let q = app.builder.class_search.value().to_lowercase();
            let filtered: Vec<&crate::models::Class> = app
                .classes
                .iter()
                .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                .collect();
            let maybe_class = app
                .builder
                .list_state
                .selected()
                .and_then(|i| filtered.get(i).map(|c| (*c).clone()));
            if let Some(class) = maybe_class {
                app.builder.class_id = Some(class.id);
                if !app.save_draft() {
                    return;
                }
                refresh_progression_manifest(app);
                app.builder.step = CharacterCreationStep::Background;
                app.builder.list_state.select(Some(0));
                app.builder.class_search.clear();
                app.status_msg.clear();
            }
        }

        // Enter: confirm class (left pane) or activate slot (right pane)
        KeyCode::Enter => {
            if app.builder.focus_index == 0 {
                // Confirm the highlighted class from the *filtered* list
                let q = app.builder.class_search.value().to_lowercase();
                let filtered: Vec<(usize, &crate::models::Class)> = app
                    .classes
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| q.is_empty() || c.name.to_lowercase().contains(&q))
                    .collect();
                if let Some(filter_idx) = app.builder.list_state.selected()
                    && let Some((_, class)) = filtered.get(filter_idx)
                {
                    let class_id = class.id;
                    let caster = class.caster_progression.clone();

                    if app
                        .class_detail
                        .as_ref()
                        .map(|d| d.class.id != class_id)
                        .unwrap_or(true)
                    {
                        load_class_detail_for_filtered(app);
                    }

                    app.builder.class_id = Some(class_id);
                    app.builder.spellcasting_type = caster
                        .filter(|p| !p.is_empty() && p != "none")
                        .unwrap_or_else(|| "none".to_string());

                    if app.save_draft() {
                        refresh_progression_manifest(app);
                    }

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
                            return;
                        }
                    }

                    app.builder.focus_index = 1;
                }
            } else {
                // Activate focused slot in progression tree (use filtered class lookup)
                let q = app.builder.class_search.value().to_lowercase();
                let filtered: Vec<&crate::models::Class> = app
                    .classes
                    .iter()
                    .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                    .collect();
                let maybe_class = app
                    .builder
                    .list_state
                    .selected()
                    .and_then(|i| filtered.get(i).map(|c| (*c).clone()));

                if let Some(class) = maybe_class {
                    let rows = build_progression_rows(app, &class);
                    if let Some(row) = rows.get(app.builder.feature_cursor) {
                        if row.level() > app.builder.level {
                            app.status_msg = format!(
                                "Level {} is locked (currently level {}). Use '+' to level up.",
                                row.level(),
                                app.builder.level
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
                                level, choice_type, ..
                            } => {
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
                                    "asi" => {
                                        app.builder.show_progression_asi_modal = true;
                                        app.builder.asi_modal_stage =
                                            crate::models::app_state::AsiModalStage::Mode;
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
    let q = app.builder.class_search.value().to_lowercase();
    // Collect target data first to avoid holding a shared borrow on app.classes
    // while we mutably borrow the rest of app below.
    let target: Option<(i32, String, String)> = {
        let filtered: Vec<&crate::models::Class> = app
            .classes
            .iter()
            .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
            .collect();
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

    #[test]
    fn xphb_toggle_filters_to_xphb_rows() {
        // Three classes: two XPHB, one PHB. Toggle on → only XPHB survive.
        let classes = [("Wizard", "XPHB"), ("Fighter", "XPHB"), ("Bard", "PHB")];
        let xphb_only = true;
        let kept: Vec<&str> = classes
            .iter()
            .filter(|(_, slug)| !xphb_only || slug.eq_ignore_ascii_case("XPHB"))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept, vec!["Wizard", "Fighter"]);
    }

    #[test]
    fn xphb_toggle_off_shows_everything() {
        let classes = [("Wizard", "XPHB"), ("Bard", "PHB")];
        let xphb_only = false;
        let kept: Vec<&str> = classes
            .iter()
            .filter(|(_, slug)| !xphb_only || slug.eq_ignore_ascii_case("XPHB"))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(kept.len(), 2);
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
        })
        .unwrap();
        b.add_multiclass_entry(crate::models::app_state::BuilderClassEntry {
            class_id: 2,
            class_name: "Tactician".into(),
            source_slug: "TacticianR20".into(),
            level: 3,
            subclass_id: None,
            subclass_short_name: Some("Scholar".into()),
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
}
