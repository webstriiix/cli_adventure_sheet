//! What the sheet says, before it gets a place on a page.

use serde_json::Value;

use super::flow::Flow;
use crate::Core;
use crate::models::compendium::Spell;
use crate::models::rules::{format_modifier, level_from_xp};
use crate::sheet::actions_view::{
    ActionRow, ActionsSubTab, Activation, FeatureRow, activation_in_text, is_ritual, ordinal,
    spell_components, spell_range, spell_text, spell_unit,
};
use crate::sheet::table_file::before;
use crate::utils::clean_entry_to_lines;
use crate::utils::spell_info::{SpellCheck, spell_check};
use crate::utils::weapon_mastery::get_mastery_property;

/// A row of the attack table.
#[derive(Debug, PartialEq)]
pub struct Attack {
    pub name: String,
    pub hit: String,
    pub damage: String,
    pub notes: String,
}

#[derive(Debug, PartialEq)]
pub enum SpellLine {
    /// A level, with its spell slots.
    Level(String, String),
    Spell(Box<SpellRow>),
    Gap,
}

#[derive(Debug, PartialEq)]
pub struct SpellRow {
    pub prepared: bool,
    pub name: String,
    pub source: String,
    pub check: String,
    pub time: String,
    pub range: String,
    pub components: String,
    pub duration: String,
    pub book: String,
    pub notes: String,
}

/// What always applies, out of the rules texts of features.
#[derive(Debug, Default, PartialEq)]
pub struct Standing {
    pub saves: Vec<String>,
    pub defenses: Vec<String>,
    /// How far, in feet.
    pub darkvision: Option<u32>,
}

impl Core {
    pub(super) fn experience_label(&self) -> String {
        let points = self
            .active_character
            .as_ref()
            .map_or(0, |c| c.experience_pts);
        // Levels that the points do not explain were given by the DM.
        if level_from_xp(points) < self.total_level() {
            "(Milestone)".into()
        } else {
            points.to_string()
        }
    }

    pub(super) fn species_label(&self) -> String {
        match self.char_subrace_name.as_str() {
            "" => self.char_race_name.clone(),
            lineage => format!("{} ({lineage})", self.char_race_name),
        }
    }

    pub(super) fn speed_lines(&self) -> Vec<String> {
        // The printed sheet keeps the speed without Exhaustion.
        let walking = self.base_speed();
        let mut lines = vec![format!("{walking} ft. (Walking)")];
        let race_id = self.active_character.as_ref().and_then(|c| c.race_id);
        let race = self.races.iter().find(|r| Some(r.id) == race_id);
        for (kind, label) in [
            ("fly", "Flying"),
            ("swim", "Swimming"),
            ("climb", "Climbing"),
            ("burrow", "Burrowing"),
        ] {
            let feet = race.and_then(|r| match r.speed.get(kind)? {
                Value::Bool(true) => Some(i64::from(walking)),
                Value::Object(speed) => speed.get("number")?.as_i64(),
                speed => speed.as_i64(),
            });
            lines.extend(feet.map(|feet| format!("{feet} ft. ({label})")));
        }
        lines
    }

    /// Reads "You have Resistance to Fire damage" and the like. Features that
    /// are switched on, such as Rage, are left out.
    pub(super) fn standing(&self) -> Standing {
        let mut standing = Standing::default();
        let mut see = |feet: Option<u32>| standing.darkvision = standing.darkvision.max(feet);
        let features = self.feature_texts();
        for feature in &features {
            let text = feature.text.to_lowercase();
            see(after(&text, "darkvision with a range of "));
            if feature.name.eq_ignore_ascii_case("darkvision") {
                see(after(&text, " within "));
            }
        }
        if let Some(lineage) = &self.char_race_lineage {
            for text in [&lineage.level_1_benefit, &lineage.level_3_benefit] {
                let text = text.as_deref().unwrap_or_default().to_lowercase();
                see(after(&text, "darkvision increases to "));
            }
        }
        for sentence in features
            .iter()
            .filter(|f| activation_in_text(&f.text).is_none())
            .flat_map(|f| f.text.lines())
            .flat_map(|line| line.split(". "))
        {
            let sentence = sentence.trim().trim_end_matches('.');
            let Some(rest) = ["You have ", "You also have "]
                .iter()
                .find_map(|start| sentence.strip_prefix(start))
            else {
                continue;
            };
            let lower = rest.to_lowercase();
            if lower.starts_with("advantage on ") && lower.contains("saving throw") {
                push_new(&mut standing.saves, format!("{rest}."));
            }
            for (start, label) in [
                ("resistance to ", "Resistance"),
                ("immunity to ", "Immunity"),
            ] {
                if lower.starts_with(start) {
                    let what = rest[start.len()..].replace(" damage", "");
                    push_new(&mut standing.defenses, format!("{label}: {what}"));
                }
            }
        }
        standing
    }

    /// Weapons and cantrips. The other spells have their own page.
    pub(super) fn attacks(&self) -> Vec<Attack> {
        let mut attacks: Vec<Attack> = self
            .attack_rows()
            .into_iter()
            .filter(|row| !row.kind.contains(" Level"))
            .map(|row| {
                let mut notes = Vec::new();
                let damage = match row.damage.split_once("x ") {
                    Some((count, damage)) if count.parse::<u32>().is_ok() => {
                        notes.push(format!("Count: {count}"));
                        damage.to_string()
                    }
                    _ => row.damage,
                };
                if row.range != "5 ft." {
                    notes.push(row.range);
                }
                if !row.notes.is_empty() {
                    notes.push(row.notes);
                }
                if self.char_weapon_masteries.contains(&row.name) {
                    let mastery = get_mastery_property(&row.name);
                    notes.extend((mastery != "—").then(|| mastery.to_string()));
                }
                Attack {
                    name: row.name,
                    hit: row.hit_dc,
                    damage,
                    notes: notes.join(", "),
                }
            })
            .collect();
        // The second of two daggers.
        attacks.dedup();
        attacks
    }

    /// Armor, weapons, tools and languages.
    pub(super) fn trainings(&self, flow: &mut Flow) {
        let names = |rows: crate::sheet::training::Rows| {
            let names: Vec<String> = rows.into_iter().flat_map(|(_, names)| names).collect();
            if names.is_empty() {
                "None".into()
            } else {
                names.join(", ")
            }
        };
        for (title, text) in [
            ("ARMOR", names(self.armor_training())),
            ("WEAPONS", names(self.weapon_training())),
            ("TOOLS", names(self.tool_training().0)),
            ("LANGUAGES", self.languages().join(", ")),
        ] {
            flow.gap();
            flow.title(title);
            flow.text(&text);
        }
    }

    /// The actions that every character has, and those of features with at most
    /// `sentences` of their text.
    pub(super) fn actions(&self, flow: &mut Flow, sentences: usize) {
        let rows = self.action_rows(ActionsSubTab::All);
        let standard: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                ActionRow::Basic(names) => Some(*names),
                _ => None,
            })
            .flatten()
            .copied()
            .collect();
        flow.title("ACTIONS");
        flow.name("Standard Actions");
        flow.text(&standard.join(", "));
        let features = self.activatable_features();
        for (activation, title) in [
            (Activation::Action, None),
            (Activation::Bonus, Some("BONUS ACTIONS")),
            (Activation::Reaction, Some("REACTIONS")),
            (Activation::Special, Some("SPECIAL")),
        ] {
            let mut title = title;
            for feature in features.iter().filter(|f| f.activation == activation) {
                flow.gap();
                if let Some(title) = title.take() {
                    flow.title(title);
                }
                let extra = uses_label(feature);
                let name = match extra.as_str() {
                    "" => feature.name.clone(),
                    extra => format!("{} ({extra})", feature.name),
                };
                flow.name(&name);
                flow.text(&first_sentences(&feature.description, sentences));
            }
        }
    }

    /// The full text of every feature, trait and feat.
    pub(super) fn features(&self, flow: &mut Flow) {
        let active = self.activatable_features();
        let add = |flow: &mut Flow, name: &str, slug: &str, text: &str| {
            flow.gap();
            flow.name(&match book(slug).as_str() {
                "" => format!("* {name}"),
                book => format!("* {name} • {book}"),
            });
            for paragraph in text.lines() {
                flow.text(paragraph);
            }
            let extra = active.iter().find(|f| f.name == name).map(uses_label);
            if let Some(extra) = extra.filter(|e| !e.is_empty()) {
                flow.text(&format!("| {extra}"));
            }
        };
        let read = |entries: &Option<Vec<Value>>| {
            let entries = entries.iter().flatten();
            let lines: Vec<String> = entries.flat_map(clean_entry_to_lines).collect();
            lines.join("\n")
        };
        for section in self.class_sections() {
            let class = section
                .features
                .iter()
                .map(|f| (f.level, &f.name, &f.source_slug, &f.entries));
            let subclass = section
                .subclass_features
                .iter()
                .map(|f| (f.level, &f.name, &f.source_slug, &f.entries));
            let mut features: Vec<_> = class.chain(subclass).collect();
            features.sort_by_key(|(level, ..)| *level);
            flow.section(&format!("{} features", section.class_name));
            if !section.subclass_name.is_empty() {
                flow.gap();
                flow.name(&format!("Subclass: {}", section.subclass_name));
            }
            for (_, name, slug, entries) in features {
                add(flow, name, slug, &read(entries));
            }
        }
        if !self.char_race_traits.is_empty() {
            flow.section(&format!("{} species traits", self.char_race_name));
            for (name, text) in &self.char_race_traits {
                add(flow, name, "", text);
            }
        }
        if !self.char_feats.is_empty() {
            flow.section("Feats");
            for taken in &self.char_feats {
                let feat = self.all_feats.iter().find(|f| f.id == taken.feat_id);
                let text = feat.map(|f| clean_entry_to_lines(&f.entries).join("\n"));
                add(
                    flow,
                    &self.feat_name(taken.feat_id),
                    feat.map_or("", |f| f.source_slug_str()),
                    &text.unwrap_or_default(),
                );
            }
        }
    }

    pub(super) fn spell_lines(&self) -> Vec<SpellLine> {
        let mut spells: Vec<_> = self
            .char_spells
            .iter()
            .filter_map(|cs| Some((cs, self.all_spells.iter().find(|s| s.id == cs.spell_id)?)))
            .collect();
        spells.sort_by(|(_, a), (_, b)| (a.level, &a.name).cmp(&(b.level, &b.name)));
        let mut lines = Vec::new();
        for level in 0..=9 {
            let slots = self.slots_label(level);
            let mut here = spells.iter().filter(|(_, s)| s.level == level).peekable();
            if here.peek().is_none() && (level == 0 || slots.is_empty()) {
                continue;
            }
            if !lines.is_empty() {
                lines.push(SpellLine::Gap);
            }
            let title = match level {
                0 => "=== CANTRIPS ===".into(),
                level => format!("=== {} LEVEL ===", ordinal(level)),
            };
            lines.push(SpellLine::Level(title, slots));
            for (cs, spell) in here {
                let stats = self.spell_cast_stats(cs);
                let check = match (spell_check(spell), stats) {
                    (Some(SpellCheck::Attack), Some((attack, _))) => format_modifier(attack),
                    (Some(SpellCheck::Save(ability)), Some((_, dc))) => format!("{ability} {dc}"),
                    (Some(SpellCheck::Save(ability)), None) => ability.into(),
                    _ => "--".into(),
                };
                let mut source = self.spell_source_label(cs);
                if level > 0 && self.is_always_prepared(cs) {
                    source += " (Always)";
                }
                lines.push(SpellLine::Spell(Box::new(SpellRow {
                    prepared: level > 0 && cs.is_prepared,
                    source,
                    check,
                    ..spell_row(spell)
                })));
            }
        }
        lines
    }

    /// "3 Slots OOO", to cross off with a pencil.
    fn slots_label(&self, level: i32) -> String {
        if level == 0 {
            return "(At Will)".into();
        }
        let circles = |count: usize| "O".repeat(count);
        let mut labels = Vec::new();
        let slots = self.spell_slots_max_for_slot(level as usize - 1).into();
        if slots > 0 {
            labels.push(format!("{slots} Slots {}", circles(slots)));
        }
        if let Some(pact) = self.pact_magic().filter(|p| p.slot_level == level) {
            let count = pact.max.max(0) as usize;
            labels.push(format!("{count} Pact {}", circles(count)));
        }
        labels.join("  ")
    }
}

fn push_new(list: &mut Vec<String>, text: String) {
    if !list.contains(&text) {
        list.push(text);
    }
}

/// The number that follows some words.
fn after(text: &str, words: &str) -> Option<u32> {
    let rest = text.split_once(words)?.1;
    rest.split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// "2 / Long Rest" and "8 temp HP" of a feature.
fn uses_label(feature: &FeatureRow) -> String {
    let uses = feature.uses.as_ref().map(|uses| {
        let die = uses
            .die
            .as_ref()
            .map(|d| format!("{d} "))
            .unwrap_or_default();
        format!("{} {die}/ {}", uses.max, uses.reset)
    });
    let parts: Vec<String> = uses.into_iter().chain(feature.temp_hp.clone()).collect();
    parts.join(" • ")
}

/// The beginning of a text, on one line.
fn first_sentences(text: &str, count: usize) -> String {
    let text = text.lines().collect::<Vec<_>>().join(" ");
    let end = text
        .match_indices(". ")
        .nth(count.saturating_sub(1))
        .map_or(text.len(), |(at, _)| at + 1);
    if count == 0 {
        String::new()
    } else {
        text[..end].to_string()
    }
}

/// How players call a book, from the code in the compendium.
fn book(slug: &str) -> String {
    match slug {
        "XPHB" => "PHB-2024".into(),
        "XDMG" => "DMG-2024".into(),
        "XMM" => "MM-2024".into(),
        other => other.into(),
    }
}

/// The columns that are the same for everyone who casts it.
fn spell_row(spell: &Spell) -> SpellRow {
    let (duration, short) = duration(spell);
    let area = area(spell);
    let range = spell_range(spell);
    let components = spell_components(spell);
    // The letters only; concentration is in the duration.
    let components = components.split(',').next().unwrap_or_default();
    let ritual = if is_ritual(spell) { " [R]" } else { "" };
    let notes: Vec<String> = short
        .map(|short| format!("D: {short}"))
        .into_iter()
        .chain(area.clone())
        .chain((!components.is_empty()).then(|| components.to_string()))
        .collect();
    SpellRow {
        prepared: false,
        name: format!("{}{ritual}", spell.name),
        source: String::new(),
        check: String::new(),
        time: casting_time(spell),
        range: match area {
            // "15 ft. cone" starts at the caster.
            Some(area) if range == "Self" || shape_of_range(spell).is_some() => {
                format!("Self/{area}")
            }
            Some(area) => format!("{range}/{area}"),
            None => range,
        },
        components: components.replace('/', ","),
        duration,
        book: book(&spell.source_slug),
        notes: notes.join(", "),
    }
}

fn casting_time(spell: &Spell) -> String {
    let time = spell.casting_time.as_ref().and_then(|t| t.first());
    let number = time.and_then(|t| t["number"].as_i64()).unwrap_or(1);
    match spell_unit(spell) {
        "action" => format!("{number}A"),
        "bonus" => format!("{number}BA"),
        "reaction" => format!("{number}R"),
        "minute" => format!("{number}m"),
        "hour" => format!("{number}h"),
        other => format!("{number} {other}"),
    }
}

/// The duration in words, and short for the notes ("10m").
fn duration(spell: &Spell) -> (String, Option<String>) {
    let Some(first) = spell.duration.as_ref().and_then(|d| d.first()) else {
        return ("--".into(), None);
    };
    match first["type"].as_str().unwrap_or_default() {
        "instant" => ("Instantaneous".into(), None),
        "timed" => {
            let amount = first["duration"]["amount"].as_i64().unwrap_or(1);
            let unit = first["duration"]["type"].as_str().unwrap_or("round");
            let plural = if amount == 1 { "" } else { "s" };
            let long = format!("{amount} {unit}{plural}");
            let concentrates = first["concentration"].as_bool() == Some(true)
                || spell.concentration.unwrap_or(false);
            let short = match unit {
                "minute" => format!("{amount}m"),
                "hour" => format!("{amount}h"),
                "day" => format!("{amount}d"),
                _ => long.clone(),
            };
            let long = if concentrates {
                format!("Concentration, up to {long}")
            } else {
                long
            };
            (long, Some(short))
        }
        "permanent" => ("Until dispelled".into(), None),
        _ => ("Special".into(), None),
    }
}

/// The shape in the range of a spell that starts at the caster.
fn shape_of_range(spell: &Spell) -> Option<String> {
    let range = spell.range.as_ref()?;
    let shape = range["type"].as_str()?;
    let known = [
        "cone",
        "line",
        "cube",
        "sphere",
        "radius",
        "hemisphere",
        "emanation",
    ];
    let feet = range["distance"]["amount"].as_i64()?;
    known.contains(&shape).then(|| {
        let (first, rest) = shape.split_at(1);
        format!("{feet} ft. {}{rest}", first.to_uppercase())
    })
}

/// "20 ft. Sphere", from the range or else from the text.
fn area(spell: &Spell) -> Option<String> {
    let text = spell_text(spell).to_lowercase();
    shape_of_range(spell).or_else(|| {
        [
            ("-foot-radius sphere", "Sphere"),
            ("-foot radius sphere", "Sphere"),
            ("-foot-radius", "Radius"),
            ("-foot cube", "Cube"),
            ("-foot cone", "Cone"),
            ("-foot-long", "Line"),
            ("-foot emanation", "Emanation"),
        ]
        .iter()
        .find_map(|(words, shape)| Some(format!("{} ft. {shape}", before(&text, &[words])?)))
    })
}
