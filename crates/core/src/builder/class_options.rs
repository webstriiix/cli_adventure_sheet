//! Class options of the character builder: Fighting Style, Eldritch
//! Invocations and Metamagic.
//!
//! The backend's progression manifest does not list these, so the slots are
//! derived here from the class features and the class table. Picks live in
//! `builder.grant_choices` under `option:<class name>:<class id>:<level>:<kind>`.
//! A fighting style is saved as a feat, the others as optional features.

use std::collections::BTreeMap;

use crate::Core;
use crate::builder::state::BuilderState;
use crate::builder::submission::{Method, PlanStep, SubmissionPlan};
use crate::models::character::{CharacterFeat, CharacterOptionalFeature};
use crate::models::compendium::{Class, ClassFeature, Feat, OptionalFeature, Spell};
use crate::models::grant_picker::GrantPicker;
use serde_json::{Value, json};

const KEY_PREFIX: &str = "option:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    FightingStyle,
    Invocation,
    Metamagic,
}

impl OptionKind {
    pub fn slug(self) -> &'static str {
        match self {
            Self::FightingStyle => "fighting_style",
            Self::Invocation => "invocation",
            Self::Metamagic => "metamagic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::FightingStyle => "Fighting Style",
            Self::Invocation => "Eldritch Invocation",
            Self::Metamagic => "Metamagic",
        }
    }

    fn from_slug(slug: &str) -> Option<Self> {
        [Self::FightingStyle, Self::Invocation, Self::Metamagic]
            .into_iter()
            .find(|k| k.slug() == slug)
    }

    /// `feature_type` of the compendium's optional features; `None` for feats.
    fn feature_type(self) -> Option<&'static str> {
        match self {
            Self::FightingStyle => None,
            Self::Invocation => Some("EI"),
            Self::Metamagic => Some("MM"),
        }
    }

    fn from_feature_type(feature_type: &str) -> Option<Self> {
        [Self::Invocation, Self::Metamagic]
            .into_iter()
            .find(|k| k.feature_type() == Some(feature_type))
    }
}

/// Where a pick was gained; the parsed form of its `grant_choices` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionKey {
    pub class_id: i32,
    pub level: i32,
    pub kind: OptionKind,
}

impl OptionKey {
    pub fn parse(key: &str) -> Option<Self> {
        let mut parts = key.strip_prefix(KEY_PREFIX)?.split(':').skip(1);
        let parsed = Self {
            class_id: parts.next()?.parse().ok()?,
            level: parts.next()?.parse().ok()?,
            kind: OptionKind::from_slug(parts.next()?)?,
        };
        parts.next().is_none().then_some(parsed)
    }

    pub fn format(&self, class_name: &str) -> String {
        format!(
            "{KEY_PREFIX}{}:{}:{}:{}",
            class_name.to_lowercase(),
            self.class_id,
            self.level,
            self.kind.slug()
        )
    }
}

/// One place in the class progression where options are chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionSlot {
    pub key: String,
    pub kind: OptionKind,
    pub count: usize,
}

/// What an edited character already had when the builder was opened.
#[derive(Debug, Clone, Default)]
pub struct SavedClassOptions {
    /// Same keys as `grant_choices`.
    pub picks: BTreeMap<String, Vec<String>>,
    /// Feats gained in any other way.
    pub other_feats: Vec<i32>,
}

/// Invocations known at a class level (0 for other classes).
fn invocations_at(class: &Class, level: i32) -> i32 {
    class
        .table_value(&["Invocations", "Invocations Known"], level)
        .unwrap_or(0)
}

/// Class level of `class_id` in the builder; 0 when the class is not taken.
pub(crate) fn builder_class_level(b: &BuilderState, class_id: i32) -> i32 {
    if b.multiclass_entries.is_empty() {
        return if b.class_id == Some(class_id) {
            b.level
        } else {
            0
        };
    }
    b.multiclass_entries
        .iter()
        .find(|e| e.class_id == class_id)
        .map_or(0, |e| e.level)
}

/// Level and earlier picks an invocation asks for. A required spell is not
/// checked: spells are chosen in a later step.
fn prerequisites_met(
    prerequisite: Option<&Value>,
    edition_2024: bool,
    level: i32,
    picked: &[String],
) -> bool {
    let has = |name: &str| picked.iter().any(|p| p.eq_ignore_ascii_case(name));
    let alternatives = match prerequisite.and_then(Value::as_array) {
        Some(list) if !list.is_empty() => list,
        _ => return true,
    };
    alternatives.iter().any(|p| {
        let level_ok = p
            .pointer("/level/level")
            .and_then(Value::as_i64)
            .is_none_or(|needed| i64::from(level) >= needed);
        let options_ok = p
            .get("optionalfeature")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .all(|name| has(name.split('|').next().unwrap_or(name)));
        // The 2024 pacts are invocations. The 2014 pact boon is not a builder
        // choice, so it cannot be checked.
        let pact_ok = p
            .get("pact")
            .and_then(Value::as_str)
            .is_none_or(|pact| !edition_2024 || has(&format!("Pact of the {pact}")));
        level_ok && options_ok && pact_ok
    })
}

/// Class level an option asks for; 1 when it asks for none.
fn required_level(feature: &OptionalFeature) -> i32 {
    feature
        .prerequisite
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|p| p.pointer("/level/level").and_then(Value::as_i64))
        .map(|level| level.map_or(1, |l| l as i32))
        .min()
        .unwrap_or(1)
}

/// The class levels at which `picks` were gained, for a character whose sheet
/// only lists the options. Picks with the lowest requirement fill the earliest
/// places; picks beyond what the class grants count as gained at `level`.
pub fn option_levels(class: &Class, level: i32, picks: &[&OptionalFeature]) -> Vec<i32> {
    let mut levels = vec![level; picks.len()];
    let edition_2024 = class.source_slug.eq_ignore_ascii_case("XPHB");
    for kind in [OptionKind::Invocation, OptionKind::Metamagic] {
        let slots: Vec<i32> = (1..=level)
            .flat_map(|l| {
                let count = match (kind, l) {
                    (OptionKind::Invocation, _) => {
                        invocations_at(class, l) - invocations_at(class, l - 1)
                    }
                    (_, 2 | 10 | 17) if edition_2024 => 2,
                    (_, 3) if !edition_2024 => 2,
                    (_, 10 | 17) => 1,
                    _ => 0,
                };
                std::iter::repeat_n(l, usize::try_from(count).unwrap_or(0))
            })
            .collect();
        let mut order: Vec<usize> = (0..picks.len())
            .filter(|i| Some(picks[*i].feature_type.as_str()) == kind.feature_type())
            .collect();
        order.sort_by_key(|i| required_level(picks[*i]));
        let mut slots = slots.into_iter();
        for i in order {
            if let Some(slot) = slots.find(|l| *l >= required_level(picks[i])) {
                levels[i] = slot;
            }
        }
    }
    levels
}

/// Spells an option's rules text gives, as `(name, source)`: "You can cast
/// {@spell Mage Armor|XPHB} on yourself", "You learn the {@spell ...} spell".
/// An option that only changes a spell says "When you cast {@spell ...}".
fn granted_spells(entries: &Value) -> Vec<(String, String)> {
    fn collect(entry: &Value, out: &mut Vec<(String, String)>) {
        match entry {
            Value::String(text) => {
                for (at, tag) in text.match_indices("{@spell ") {
                    let before = text[..at].to_lowercase();
                    let before = before.trim_end();
                    let before = before.strip_suffix(" the").unwrap_or(before);
                    let gives = ["you can cast", "you can also cast", "you learn"]
                        .iter()
                        .any(|phrase| before.ends_with(phrase));
                    let Some((spell, _)) = text[at + tag.len()..].split_once('}') else {
                        continue;
                    };
                    if gives {
                        let mut parts = spell.split('|');
                        let name = parts.next().unwrap_or(spell).to_string();
                        // Tags leave out the source of the 2014 rules.
                        out.push((name, parts.next().unwrap_or("PHB").to_string()));
                    }
                }
            }
            Value::Array(list) => list.iter().for_each(|e| collect(e, out)),
            Value::Object(map) => map.values().for_each(|e| collect(e, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    collect(entries, &mut out);
    out
}

fn entries_text(entries: &Value) -> String {
    match entries {
        Value::Array(list) => list
            .iter()
            .flat_map(crate::utils::clean_entry_to_lines)
            .collect::<Vec<_>>()
            .join("\n"),
        other => crate::utils::clean_entry_to_lines(other).join("\n"),
    }
}

impl Core {
    /// Slots opened by a class or subclass feature: Fighting Style and Metamagic.
    pub fn feature_option_slot(
        &self,
        class: &Class,
        level: i32,
        feature: &str,
    ) -> Option<OptionSlot> {
        let (kind, count) = match feature.to_lowercase().as_str() {
            "fighting style" | "additional fighting style" => (OptionKind::FightingStyle, 1),
            // 2014 sorcerers learn two options, then one at a time.
            "metamagic" if class.source_slug.eq_ignore_ascii_case("XPHB") || level == 3 => {
                (OptionKind::Metamagic, 2)
            }
            "metamagic" => (OptionKind::Metamagic, 1),
            _ => return None,
        };
        self.option_slot(class, level, kind, count)
    }

    /// Slot for the invocations a warlock gains at this level.
    pub fn invocation_slot(&self, class: &Class, level: i32) -> Option<OptionSlot> {
        let gained = invocations_at(class, level) - invocations_at(class, level - 1);
        let count = usize::try_from(gained).ok().filter(|n| *n > 0)?;
        self.option_slot(class, level, OptionKind::Invocation, count)
    }

    /// `None` when the compendium has nothing to offer (an older backend), so
    /// that the class step never blocks on a choice that cannot be made.
    fn option_slot(
        &self,
        class: &Class,
        level: i32,
        kind: OptionKind,
        count: usize,
    ) -> Option<OptionSlot> {
        if self.option_descriptions(class, kind).is_empty() {
            return None;
        }
        let key = OptionKey {
            class_id: class.id,
            level,
            kind,
        };
        Some(OptionSlot {
            key: key.format(&class.name),
            kind,
            count,
        })
    }

    fn fighting_style_feats<'a>(&'a self, class: &'a Class) -> impl Iterator<Item = &'a Feat> {
        self.all_feats.iter().filter(move |f| {
            if f.source_slug.as_deref() != Some("XPHB") {
                return false;
            }
            match f.name.as_str() {
                "Blessed Warrior" => class.name == "Paladin",
                "Druidic Warrior" => class.name == "Ranger",
                // College of Swords only offers these two.
                "Dueling" | "Two-Weapon Fighting" => true,
                _ => {
                    class.name != "Bard"
                        && f.prerequisite.as_ref().is_some_and(|p| {
                            p.pointer("/0/feature/0").and_then(Value::as_str)
                                == Some("Fighting Style")
                        })
                }
            }
        })
    }

    /// Optional features a class may take, one per name. A 2024 class may still
    /// take older ones that have no 2024 version.
    fn optional_features_for(&self, class: &Class, kind: OptionKind) -> Vec<&OptionalFeature> {
        let is_2024 = class.source_slug.eq_ignore_ascii_case("XPHB");
        let in_edition = |f: &OptionalFeature| f.source_slug.eq_ignore_ascii_case("XPHB");
        let mut out: Vec<&OptionalFeature> = self
            .optional_features
            .iter()
            .filter(|f| Some(f.feature_type.as_str()) == kind.feature_type())
            .filter(|f| {
                in_edition(f) == is_2024
                    || (is_2024
                        && !self.optional_features.iter().any(|o| {
                            in_edition(o) && o.feature_type == f.feature_type && o.name == f.name
                        }))
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out.dedup_by(|a, b| a.name == b.name);
        out
    }

    /// Name and rules text of everything a class may choose from.
    fn option_descriptions(&self, class: &Class, kind: OptionKind) -> Vec<(String, String)> {
        match kind {
            OptionKind::FightingStyle => self
                .fighting_style_feats(class)
                .map(|f| (f.name.clone(), entries_text(&f.entries)))
                .collect(),
            _ => self
                .optional_features_for(class, kind)
                .into_iter()
                .map(|f| (f.name.clone(), entries_text(&f.entries)))
                .collect(),
        }
    }

    /// Rules text of an option shown in the picker.
    pub fn option_description(&self, key: &str, name: &str) -> Option<String> {
        let parsed = OptionKey::parse(key)?;
        let class = self.classes.iter().find(|c| c.id == parsed.class_id)?;
        self.option_descriptions(class, parsed.kind)
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, text)| text)
    }

    /// Picks of one kind in every slot except `except`.
    fn option_picks(&self, kind: OptionKind, except: Option<&str>) -> Vec<String> {
        self.builder
            .grant_choices
            .iter()
            .filter(|(k, _)| {
                Some(k.as_str()) != except && OptionKey::parse(k).is_some_and(|o| o.kind == kind)
            })
            .flat_map(|(_, picks)| picks.iter().cloned())
            .collect()
    }

    /// All picks by kind, for the Summary step.
    pub fn class_option_summary(&self) -> Vec<(&'static str, Vec<String>)> {
        [
            ("Fighting Style", OptionKind::FightingStyle),
            ("Invocations", OptionKind::Invocation),
            ("Metamagic", OptionKind::Metamagic),
        ]
        .into_iter()
        .map(|(label, kind)| (label, self.option_picks(kind, None)))
        .filter(|(_, picks)| !picks.is_empty())
        .collect()
    }

    /// Fighting styles picked in the builder.
    pub fn fighting_styles(&self) -> Vec<String> {
        self.option_picks(OptionKind::FightingStyle, None)
    }

    /// Options that can be chosen in a slot right now.
    pub fn available_options(&self, key: &str) -> Vec<String> {
        let Some(parsed) = OptionKey::parse(key) else {
            return Vec::new();
        };
        let Some(class) = self.classes.iter().find(|c| c.id == parsed.class_id) else {
            return Vec::new();
        };
        let elsewhere = self.option_picks(parsed.kind, Some(key));
        if parsed.kind == OptionKind::FightingStyle {
            let b = &self.builder;
            let other_feats: Vec<i32> = b
                .structured_asi_choices
                .iter()
                .filter_map(|c| c.feat_id)
                .chain(b.saved_class_options.other_feats.iter().copied())
                .collect();
            return self
                .fighting_style_feats(class)
                .filter(|f| !elsewhere.contains(&f.name) && !other_feats.contains(&f.id))
                .map(|f| f.name.clone())
                .collect();
        }
        let is_2024 = class.source_slug.eq_ignore_ascii_case("XPHB");
        let level = builder_class_level(&self.builder, class.id);
        let picked = self.option_picks(parsed.kind, None);
        self.optional_features_for(class, parsed.kind)
            .into_iter()
            .filter(|f| {
                !elsewhere.contains(&f.name)
                    && prerequisites_met(f.prerequisite.as_ref(), is_2024, level, &picked)
            })
            .map(|f| f.name.clone())
            .collect()
    }

    /// Open the picker of a slot.
    pub fn open_option_picker(&mut self, key: &str, count: usize) {
        let Some(parsed) = OptionKey::parse(key) else {
            return;
        };
        let mut options = self.available_options(key);
        let mut selected = self
            .builder
            .grant_choices
            .get(key)
            .cloned()
            .unwrap_or_default();
        selected.retain(|s| options.contains(s));
        if self.builder.xphb_filter_on && parsed.kind != OptionKind::FightingStyle {
            // The filter hides older options, except those already taken.
            let is_2024 = |name: &str| {
                self.optional_features
                    .iter()
                    .any(|f| f.name == name && f.source_slug.eq_ignore_ascii_case("XPHB"))
            };
            let has_2024 = options.iter().any(|o| is_2024(o));
            options.retain(|o| !has_2024 || is_2024(o) || selected.contains(o));
        }
        if options.is_empty() {
            self.status_msg = "No options left for this choice.".to_string();
            return;
        }
        let picker = GrantPicker {
            grant_key: Some(key.to_string()),
            choice_type: parsed.kind.slug().to_string(),
            title: parsed.kind.label().to_string(),
            required_count: count,
            options,
            selected,
            cursor: 0,
            search: String::new(),
        };
        self.builder.active_grant_picker = Some(picker.with_cursor_on_selection());
    }

    /// Drop picks whose class level or prerequisite is gone.
    pub fn prune_class_options(&mut self) {
        loop {
            let mut changed = false;
            let keys: Vec<String> = self
                .builder
                .grant_choices
                .keys()
                .filter(|k| k.starts_with(KEY_PREFIX))
                .cloned()
                .collect();
            for key in keys {
                let gone = OptionKey::parse(&key)
                    .is_none_or(|o| o.level > builder_class_level(&self.builder, o.class_id));
                if gone {
                    self.builder.grant_choices.remove(&key);
                    changed = true;
                    continue;
                }
                let allowed = self.available_options(&key);
                // Nothing to compare with while the compendium is missing.
                if allowed.is_empty() {
                    continue;
                }
                if let Some(picks) = self.builder.grant_choices.get_mut(&key) {
                    let before = picks.len();
                    picks.retain(|p| allowed.contains(p));
                    changed |= picks.len() != before;
                }
            }
            // Dropping a pact can invalidate an invocation that needs it.
            if !changed {
                return;
            }
        }
    }

    /// Fill in the options a saved character already has.
    pub fn load_saved_class_options(
        &mut self,
        feats: &[CharacterFeat],
        features: &[CharacterOptionalFeature],
    ) {
        let mut saved = SavedClassOptions::default();
        for feat in feats {
            let key = feat
                .grant_key
                .as_ref()
                .filter(|k| OptionKey::parse(k).is_some());
            let info = self.all_feats.iter().find(|f| f.id == feat.feat_id);
            match (key, info) {
                (Some(key), Some(info)) => {
                    let picks = saved.picks.entry(key.clone()).or_default();
                    picks.push(info.name.clone());
                }
                _ => saved.other_feats.push(feat.feat_id),
            }
        }
        for feature in features {
            let class = self.classes.iter().find(|c| c.id == feature.class_id);
            let kind = OptionKind::from_feature_type(&feature.feature_type);
            if let (Some(class), Some(kind)) = (class, kind) {
                let key = OptionKey {
                    class_id: class.id,
                    level: feature.gained_at_level,
                    kind,
                };
                let picks = saved.picks.entry(key.format(&class.name)).or_default();
                picks.push(feature.name.clone());
            }
        }
        self.builder
            .grant_choices
            .extend(saved.picks.iter().map(|(k, v)| (k.clone(), v.clone())));
        self.builder.saved_class_options = saved;
    }

    /// Requests that save the class options, for a new or an edited character.
    fn class_option_steps(&self) -> Vec<PlanStep> {
        let b = &self.builder;
        // The backend itself takes back what a lowered or removed class gave.
        let live = |picks: &BTreeMap<String, Vec<String>>| -> Vec<(String, OptionKey, String)> {
            picks
                .iter()
                .filter_map(|(k, v)| Some((k, OptionKey::parse(k)?, v)))
                .filter(|(_, o, _)| o.level <= builder_class_level(b, o.class_id))
                .flat_map(|(k, o, v)| v.iter().map(move |name| (k.clone(), o, name.clone())))
                .collect()
        };
        let (styles, features): (Vec<_>, Vec<_>) = live(&b.grant_choices)
            .into_iter()
            .partition(|(_, o, _)| o.kind == OptionKind::FightingStyle);
        let (saved_styles, saved_features): (Vec<_>, Vec<_>) = live(&b.saved_class_options.picks)
            .into_iter()
            .partition(|(_, o, _)| o.kind == OptionKind::FightingStyle);

        let mut steps = Vec::new();
        let feat_id = |name: &str| {
            let is_style = |f: &&Feat| f.name == name && f.source_slug.as_deref() == Some("XPHB");
            self.all_feats.iter().find(is_style).map(|f| f.id)
        };
        for style in saved_styles.iter().filter(|s| !styles.contains(s)) {
            if let Some(id) = feat_id(&style.2) {
                steps.push(PlanStep::new(
                    format!("remove fighting style {}", style.2),
                    Method::Delete,
                    format!("/characters/{{id}}/feats/{id}"),
                    json!(null),
                ));
            }
        }
        for style in styles.iter().filter(|s| !saved_styles.contains(s)) {
            if let Some(id) = feat_id(&style.2) {
                steps.push(PlanStep::new(
                    format!("add fighting style {}", style.2),
                    Method::Post,
                    "/characters/{id}/feats",
                    json!({
                        "feat_id": id,
                        "source_type": "class",
                        "gained_at_level": style.1.level,
                        "grant_key": style.0,
                    }),
                ));
            }
        }

        if features != saved_features {
            let items: Vec<Value> = features
                .iter()
                .filter_map(|(_, o, name)| {
                    let class = self.classes.iter().find(|c| c.id == o.class_id)?;
                    let feature = self
                        .optional_features_for(class, o.kind)
                        .into_iter()
                        .find(|f| f.name == *name)?;
                    Some(json!({
                        "optional_feature_id": feature.id,
                        "class_id": o.class_id,
                        "gained_at_level": o.level,
                    }))
                })
                .collect();
            // The request replaces the whole set, so it must be complete.
            if items.len() == features.len() {
                steps.push(PlanStep::new(
                    "set invocations and metamagic",
                    Method::Put,
                    "/characters/{id}/optional-features",
                    json!({ "features": items }),
                ));
                // The backend drops the spells of options that are gone.
                let had = |name: &str| saved_features.iter().any(|(_, _, n)| n == name);
                for (_, o, name) in features.iter().filter(|(_, _, name)| !had(name)) {
                    steps.extend(self.option_spell_steps(o, name));
                }
            }
        }
        steps
    }

    /// Requests that add the spells a newly picked option gives.
    fn option_spell_steps(&self, key: &OptionKey, name: &str) -> Vec<PlanStep> {
        let class = self.classes.iter().find(|c| c.id == key.class_id);
        let feature = class.and_then(|class| {
            self.optional_features_for(class, key.kind)
                .into_iter()
                .find(|f| f.name == name)
        });
        let Some(feature) = feature else {
            return Vec::new();
        };
        granted_spells(&feature.entries)
            .into_iter()
            .filter_map(|(spell, source)| {
                let named = |s: &&Spell| s.name.eq_ignore_ascii_case(&spell);
                let mut same_name = self.all_spells.iter().filter(named);
                let exact = same_name
                    .clone()
                    .find(|s| s.source_slug.eq_ignore_ascii_case(&source));
                let id = exact.or_else(|| same_name.next())?.id;
                Some(PlanStep::new(
                    format!("add spell {spell} from {name}"),
                    Method::Post,
                    "/characters/{id}/spells",
                    json!({
                        "spell_id": id,
                        "is_prepared": true,
                        "always_prepared": true,
                        "source_type": "optional_feature",
                        "source_optional_feature_id": feature.id,
                    }),
                ))
            })
            .collect()
    }

    /// Add the class options to a plan: after the levels they depend on, before
    /// the spells a fighting style can grant.
    pub fn add_class_option_steps(&self, plan: &mut SubmissionPlan) {
        let at = plan
            .steps
            .iter()
            .position(|s| s.path == "/characters/{id}/spells")
            .unwrap_or(plan.steps.len());
        plan.steps.splice(at..at, self.class_option_steps());
    }

    /// Show the chosen options among the features of their class on the sheet.
    pub fn add_options_to_class_sections(&mut self, features: &[CharacterOptionalFeature]) {
        for feature in features {
            let Some(class) = self.classes.iter().find(|c| c.id == feature.class_id) else {
                continue;
            };
            let Some(section) = self
                .char_class_sections
                .iter_mut()
                .find(|s| s.class_name == class.name)
            else {
                continue;
            };
            let kind = match OptionKind::from_feature_type(&feature.feature_type) {
                Some(OptionKind::Invocation) => "Invocation",
                Some(kind) => kind.label(),
                None => "Option",
            };
            section.features.push(ClassFeature {
                id: feature.optional_feature_id,
                name: format!("{kind}: {}", feature.name),
                source_slug: feature.source_slug.clone(),
                class_name: class.name.clone(),
                level: feature.gained_at_level,
                entries: feature.entries.as_array().cloned(),
                is_subclass_gate: false,
            });
            section.features.sort_by_key(|f| f.level);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::state::BuilderClassEntry;

    const WARLOCK: i32 = 9;
    const PALADIN: i32 = 27;

    fn class(id: i32, name: &str, source: &str) -> Class {
        serde_json::from_value(json!({
            "id": id, "name": name, "source_slug": source, "hit_die": 8,
            "skill_choices": [], "starting_equipment": null,
            "class_table": [{
                "colLabels": ["Eldritch Invocations", "Invocations"],
                "rows": [["", 1], ["", 3], ["", 3], ["", 3], ["", 5]]
            }]
        }))
        .unwrap()
    }

    fn feature(id: i32, name: &str, source: &str, prerequisite: Value) -> OptionalFeature {
        serde_json::from_value(json!({
            "id": id, "name": name, "source_slug": source, "feature_type": "EI",
            "prerequisite": prerequisite, "entries": [format!("Text of {name}")]
        }))
        .unwrap()
    }

    fn feat(id: i32, name: &str, prerequisite: Value) -> Feat {
        serde_json::from_value(json!({
            "id": id, "name": name, "source_id": 1, "source_slug": "XPHB",
            "prerequisite": prerequisite, "entries": [], "has_uses": false
        }))
        .unwrap()
    }

    fn app(warlock_level: i32) -> Core {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.classes = vec![
            class(WARLOCK, "Warlock", "XPHB"),
            class(PALADIN, "Paladin", "XPHB"),
        ];
        let blade = json!(["pact of the blade|xphb"]);
        core.optional_features = vec![
            feature(1, "Pact of the Blade", "XPHB", Value::Null),
            feature(
                2,
                "Thirsting Blade",
                "XPHB",
                json!([{"level": {"level": 5}, "optionalfeature": blade}]),
            ),
            feature(3, "Thirsting Blade", "PHB", Value::Null),
            feature(4, "Tomb of Levistus", "XGE", Value::Null),
            feature(5, "Aspect of the Moon", "XGE", json!([{"pact": "Tome"}])),
        ];
        let style = json!([{"feature": ["Fighting Style"]}]);
        core.all_feats = vec![
            feat(66, "Defense", style.clone()),
            feat(12, "Archery", style),
            feat(17, "Blessed Warrior", json!([{"otherSummary": {}}])),
            feat(75, "Druidic Warrior", json!([{"otherSummary": {}}])),
            feat(1, "Alert", Value::Null),
        ];
        core.builder.multiclass_entries =
            [(WARLOCK, "Warlock", warlock_level), (PALADIN, "Paladin", 2)]
                .map(|(id, name, level)| -> BuilderClassEntry {
                    serde_json::from_value(json!({
                        "class_id": id, "class_name": name, "source_slug": "XPHB",
                        "level": level, "subclass_id": null, "subclass_short_name": null
                    }))
                    .unwrap()
                })
                .to_vec();
        core
    }

    fn pick(core: &mut Core, key: &str, names: &[&str]) {
        let names = names.iter().map(|n| n.to_string()).collect();
        core.builder.grant_choices.insert(key.into(), names);
    }

    const FIRST: &str = "option:warlock:9:1:invocation";
    const FIFTH: &str = "option:warlock:9:5:invocation";
    const STYLE: &str = "option:paladin:27:2:fighting_style";

    #[test]
    fn keys_round_trip_and_reject_others() {
        let key = OptionKey::parse(FIRST).unwrap();
        assert_eq!((key.class_id, key.level), (WARLOCK, 1));
        assert_eq!(key.format("Warlock"), FIRST);
        for other in [
            "class:xphb:wizard:scholar:2:expertise",
            "option:x:1:2:feat",
            "option:x",
        ] {
            assert_eq!(OptionKey::parse(other), None, "{other}");
        }
    }

    #[test]
    fn invocation_slots_follow_the_class_table() {
        let core = app(5);
        let counts: Vec<usize> = (1..=5)
            .map(|l| {
                core.invocation_slot(&core.classes[0], l)
                    .map_or(0, |s| s.count)
            })
            .collect();
        assert_eq!(counts, [1, 2, 0, 0, 2]);
    }

    #[test]
    fn metamagic_counts_depend_on_the_edition() {
        let mut core = app(5);
        let mut metamagic = feature(9, "Quickened Spell", "XPHB", Value::Null);
        metamagic.feature_type = "MM".into();
        let mut older = metamagic.clone();
        older.source_slug = "PHB".into();
        core.optional_features = vec![metamagic, older];
        let count = |source: &str, level: i32| {
            core.feature_option_slot(&class(1, "Sorcerer", source), level, "Metamagic")
                .map(|s| s.count)
        };
        assert_eq!((count("XPHB", 2), count("XPHB", 10)), (Some(2), Some(2)));
        assert_eq!((count("PHB", 3), count("PHB", 10)), (Some(2), Some(1)));
    }

    #[test]
    fn no_slots_without_compendium_data() {
        let mut core = app(5);
        core.optional_features.clear();
        core.all_feats.clear();
        assert_eq!(core.invocation_slot(&core.classes[0], 1), None);
        let slot = core.feature_option_slot(&core.classes[1], 2, "Fighting Style");
        assert_eq!(slot, None);
    }

    #[test]
    fn prerequisites_need_the_level_and_the_pact() {
        let mut core = app(5);
        let has = |core: &Core, name: &str| core.available_options(FIFTH).iter().any(|o| o == name);
        assert!(!has(&core, "Thirsting Blade"));
        pick(&mut core, FIRST, &["Pact of the Blade"]);
        assert!(has(&core, "Thirsting Blade"));
        assert!(!has(&core, "Pact of the Blade"), "already taken");
        assert!(!has(&core, "Aspect of the Moon"), "needs Pact of the Tome");
        core.builder.multiclass_entries[0].level = 4;
        assert!(!has(&core, "Thirsting Blade"));
    }

    #[test]
    fn the_filter_hides_older_options_that_are_not_taken() {
        let mut core = app(5);
        core.builder.xphb_filter_on = true;
        core.open_option_picker(FIRST, 1);
        let options = core.builder.active_grant_picker.take().unwrap().options;
        assert_eq!(options, ["Pact of the Blade"]);
        pick(&mut core, FIRST, &["Tomb of Levistus"]);
        core.open_option_picker(FIRST, 1);
        let picker = core.builder.active_grant_picker.take().unwrap();
        assert_eq!(picker.options, ["Pact of the Blade", "Tomb of Levistus"]);
        assert_eq!(picker.cursor, 1);
    }

    #[test]
    fn pruning_follows_broken_prerequisites_and_lost_levels() {
        let mut core = app(5);
        pick(&mut core, FIRST, &["Pact of the Blade"]);
        pick(&mut core, FIFTH, &["Thirsting Blade", "Tomb of Levistus"]);
        core.prune_class_options();
        assert_eq!(core.builder.grant_choices[FIFTH].len(), 2);

        pick(&mut core, FIRST, &[]);
        core.prune_class_options();
        assert_eq!(core.builder.grant_choices[FIFTH], ["Tomb of Levistus"]);

        core.builder.multiclass_entries[0].level = 4;
        core.prune_class_options();
        assert!(!core.builder.grant_choices.contains_key(FIFTH));
    }

    #[test]
    fn fighting_styles_depend_on_the_class_and_the_feats_taken() {
        let mut core = app(5);
        assert_eq!(
            core.available_options(STYLE),
            ["Defense", "Archery", "Blessed Warrior"]
        );
        core.builder.saved_class_options.other_feats = vec![66];
        assert_eq!(
            core.available_options(STYLE),
            ["Archery", "Blessed Warrior"]
        );
    }

    #[test]
    fn a_new_character_saves_style_as_feat_and_the_rest_as_a_set() {
        let mut core = app(5);
        pick(&mut core, FIRST, &["Pact of the Blade"]);
        pick(&mut core, FIFTH, &["Thirsting Blade"]);
        pick(&mut core, STYLE, &["Blessed Warrior"]);
        let spell = PlanStep::new("spell", Method::Post, "/characters/{id}/spells", json!({}));
        let level = PlanStep::new("level", Method::Post, "/level-up", json!({}));
        let mut plan = SubmissionPlan {
            steps: vec![level, spell],
            skipped: Vec::new(),
        };
        core.add_class_option_steps(&mut plan);
        let names: Vec<&str> = plan.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "level",
                "add fighting style Blessed Warrior",
                "set invocations and metamagic",
                "spell"
            ]
        );
        assert_eq!(plan.steps[1].body["feat_id"], 17);
        assert_eq!(plan.steps[1].body["grant_key"], STYLE);
        let saved = plan.steps[2].body["features"].as_array().unwrap();
        // The 2024 printing, not the older one of the same name.
        assert_eq!(saved[1]["optional_feature_id"], 2);
        assert_eq!(saved[1]["gained_at_level"], 5);
    }

    #[test]
    fn an_edit_only_sends_what_changed() {
        let mut core = app(5);
        let style: CharacterFeat = serde_json::from_value(json!({
            "id": 1, "character_id": uuid::Uuid::nil(), "feat_id": 66, "chosen_ability": null,
            "uses_remaining": null, "uses_max": null, "recharge_on": null,
            "source_type": "class", "gained_at_level": 2, "grant_key": STYLE
        }))
        .unwrap();
        let mut alert = style.clone();
        (alert.feat_id, alert.grant_key) = (1, None);
        let pact: CharacterOptionalFeature = serde_json::from_value(json!({
            "optional_feature_id": 1, "name": "Pact of the Blade", "source_slug": "XPHB",
            "feature_type": "EI", "entries": [], "class_id": WARLOCK, "gained_at_level": 1
        }))
        .unwrap();
        core.load_saved_class_options(&[style, alert], &[pact]);
        assert_eq!(core.builder.grant_choices[STYLE], ["Defense"]);
        assert_eq!(core.builder.grant_choices[FIRST], ["Pact of the Blade"]);
        assert_eq!(core.builder.saved_class_options.other_feats, [1]);
        assert!(core.class_option_steps().is_empty());

        pick(&mut core, STYLE, &["Archery"]);
        let names: Vec<String> = core
            .class_option_steps()
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(
            names,
            [
                "remove fighting style Defense",
                "add fighting style Archery"
            ]
        );
    }

    #[test]
    fn an_unknown_option_never_replaces_the_saved_set() {
        let mut core = app(5);
        pick(&mut core, FIRST, &["Not in this compendium"]);
        assert!(core.class_option_steps().is_empty());
    }

    #[test]
    fn blessed_warrior_brings_two_cleric_cantrips() {
        let mut core = app(5);
        core.classes.push(class(5, "Cleric", "XPHB"));
        pick(&mut core, STYLE, &["Blessed Warrior"]);
        let sources = core.builder_spell_sources();
        let source = sources.iter().find(|s| s.key == "feat:17").unwrap();
        assert_eq!(
            (source.list_class_id, source.cantrips, source.prepared),
            (5, 2, 0)
        );
    }
    #[test]
    fn option_texts_name_the_spells_they_give() {
        for (text, expected) in [
            (
                "You can cast {@spell Mage Armor|XPHB} for free, but only on yourself.",
                Some(("Mage Armor", "XPHB")),
            ),
            (
                "You can cast {@spell bane} with a pact slot, one time per day.",
                Some(("bane", "PHB")),
            ),
            (
                "You can also cast {@spell water breathing} once.",
                Some(("water breathing", "PHB")),
            ),
            (
                "You learn the {@spell Find Familiar|XPHB} spell.",
                Some(("Find Familiar", "XPHB")),
            ),
            (
                "When you cast {@spell Find Familiar|XPHB}, you infuse it.",
                None,
            ),
            (
                "When you hit with {@spell eldritch blast}, you can push it.",
                None,
            ),
        ] {
            let spells = granted_spells(&json!([{"type": "entries", "entries": [text]}]));
            let expected: Vec<_> = expected
                .map(|(n, s)| (n.to_string(), s.to_string()))
                .into_iter()
                .collect();
            assert_eq!(spells, expected, "{text}");
        }
    }

    #[test]
    fn a_new_option_adds_its_spell_and_a_saved_one_does_not() {
        let mut core = app(5);
        let mut armor = feature(6, "Armor of Shadows", "XPHB", Value::Null);
        armor.entries = json!(["You can cast {@spell Mage Armor|XPHB} on yourself."]);
        core.optional_features.push(armor);
        for (id, source) in [(20, "PHB"), (21, "XPHB")] {
            core.all_spells.push(
                serde_json::from_value(json!({
                    "id": id, "name": "Mage Armor", "source_id": 1, "source_slug": source,
                    "level": 1, "school": "A"
                }))
                .unwrap(),
            );
        }
        pick(&mut core, FIRST, &["Armor of Shadows"]);
        let steps = core.class_option_steps();
        assert_eq!(steps[0].path, "/characters/{id}/optional-features");
        assert_eq!(steps[1].path, "/characters/{id}/spells");
        assert_eq!(
            steps[1].body,
            json!({"spell_id": 21, "is_prepared": true, "always_prepared": true,
                   "source_type": "optional_feature", "source_optional_feature_id": 6})
        );

        let picks = [(FIRST.to_string(), vec!["Armor of Shadows".to_string()])];
        core.builder.saved_class_options.picks = picks.into();
        pick(&mut core, FIFTH, &["Pact of the Blade"]);
        let steps = core.class_option_steps();
        assert_eq!(steps.len(), 1, "only the changed set");
    }
}
