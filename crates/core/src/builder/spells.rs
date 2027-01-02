//! Spell choices of the character builder: what grants spells, how many, and
//! which spells the player may take.

use crate::Core;
use crate::builder::state::BuilderSpellPick;
use crate::models::compendium::{Class, Spell};

/// `grant_choices` keys of the Magic Initiate choices.
pub const FEAT_LIST_KEY: &str = "magic_initiate:list";
pub const FEAT_ABILITY_KEY: &str = "magic_initiate:ability";

/// One class, subclass or feat that lets the player choose spells.
#[derive(Debug, Clone, PartialEq)]
pub struct SpellSource {
    /// `class:<id>`, `subclass:<class id>` or `feat:<id>`.
    pub key: String,
    pub label: String,
    /// Class whose spell list is used.
    pub list_class_id: i32,
    pub cantrips: i32,
    /// Prepared (or known) spells of level 1 and higher.
    pub prepared: i32,
    pub max_level: i32,
    /// Spells a spellbook starts with; `None` without a spellbook.
    pub spellbook: Option<i32>,
    /// Spells the class always has prepared.
    pub always: Vec<i32>,
    /// Lists and abilities to choose from (Magic Initiate); empty when fixed.
    pub list_options: Vec<String>,
    pub ability_options: Vec<String>,
}

/// Cantrips and prepared spells of a 1/3 caster subclass at a class level.
fn third_caster(level: i32) -> (i32, i32, i32) {
    const PREPARED: [i32; 20] = [
        0, 0, 3, 4, 4, 4, 5, 6, 6, 7, 8, 8, 9, 10, 10, 11, 11, 11, 12, 13,
    ];
    let cantrips = match level {
        ..=2 => 0,
        3..=9 => 2,
        _ => 3,
    };
    let max_level = match level {
        ..=2 => 0,
        3..=6 => 1,
        7..=12 => 2,
        13..=18 => 3,
        _ => 4,
    };
    let prepared = PREPARED[(level.clamp(1, 20) - 1) as usize];
    (cantrips, prepared, max_level)
}

fn is_third_caster(class: &str, subclass: &str) -> bool {
    matches!(
        (class, subclass),
        ("Fighter", "Eldritch Knight") | ("Rogue", "Arcane Trickster") | ("Tactician", "Scholar")
    )
}

/// Highest spell level the class can cast at a level (0 = none).
fn max_spell_level(class: &Class, level: i32) -> i32 {
    if let Some(slot) = class.table_value(&["Slot Level"], level) {
        return slot;
    }
    let row = usize::try_from(level - 1).ok();
    row.and_then(|i| class.spell_slots.as_ref()?.get(i))
        .and_then(|slots| slots.iter().rposition(|&n| n > 0))
        .map_or(0, |i| i as i32 + 1)
}

fn prepared_limit(class: &Class, level: i32, modifier: i32) -> i32 {
    class
        .table_value(&["Prepared Spells", "Spells Known"], level)
        .unwrap_or_else(|| match class.name.as_str() {
            // 2014 rules: half casters prepare half their level.
            "Paladin" | "Artificer" => (level / 2 + modifier).max(1),
            _ => (level + modifier).max(1),
        })
}

/// Whether the spell is on the class's list. `None` when the backend did not
/// send the lists (older backend or cache).
fn on_list(spell: &Spell, class_id: i32) -> Option<bool> {
    let classes = spell.classes.as_ref()?;
    Some(
        classes
            .iter()
            .any(|c| c.get("id").and_then(|v| v.as_i64()) == Some(i64::from(class_id))),
    )
}

impl Core {
    /// Ability scores as they will be on the finished character.
    pub fn builder_final_scores(&self) -> [i32; 6] {
        let b = &self.builder;
        let increases = self.ability_increases();
        std::array::from_fn(|i| b.abilities[i] + b.bg_ability_bonuses[i] + increases[i])
    }

    /// Increases from the ASI choices and from the origin feats, per ability.
    pub fn ability_increases(&self) -> [i32; 6] {
        let asi = self.counted_asi_bumps();
        let origin = self.origin_feat_bumps();
        std::array::from_fn(|i| asi[i] + origin[i])
    }

    fn builder_modifier(&self, ability: &str) -> i32 {
        let scores = self.builder_final_scores();
        ["str", "dex", "con", "int", "wis", "cha"]
            .iter()
            .position(|a| ability.to_lowercase().starts_with(a))
            .map_or(0, |i| (scores[i] - 10).div_euclid(2))
    }

    /// Everything that lets this character choose spells.
    pub fn builder_spell_sources(&self) -> Vec<SpellSource> {
        let b = &self.builder;
        // (class id, level, subclass id)
        let entries: Vec<(i32, i32, Option<String>)> = if b.multiclass_entries.is_empty() {
            b.class_id
                .map(|id| (id, b.level, None))
                .into_iter()
                .collect()
        } else {
            b.multiclass_entries
                .iter()
                .map(|e| (e.class_id, e.level, e.subclass_short_name.clone()))
                .collect()
        };

        let mut out = Vec::new();
        for (class_id, level, subclass) in entries {
            let Some(class) = self.classes.iter().find(|c| c.id == class_id) else {
                continue;
            };
            if let Some(ability) = &class.spellcasting_ability {
                out.extend(self.class_spell_source(class, level, ability));
            } else if let Some(subclass) = subclass.filter(|s| is_third_caster(&class.name, s))
                && let Some(list) = self.class_named("Wizard", "XPHB")
            {
                let (cantrips, prepared, max_level) = third_caster(level);
                if prepared > 0 {
                    out.push(SpellSource {
                        key: format!("subclass:{class_id}"),
                        label: format!("{} ({subclass})", class.name),
                        list_class_id: list.id,
                        cantrips,
                        prepared,
                        max_level,
                        spellbook: None,
                        always: Vec::new(),
                        list_options: Vec::new(),
                        ability_options: Vec::new(),
                    });
                }
            }
        }
        out.extend(self.magic_initiate_source());
        out.extend(self.fighting_style_sources());
        out
    }

    /// Cantrips of the Blessed Warrior and Druidic Warrior fighting styles.
    fn fighting_style_sources(&self) -> Vec<SpellSource> {
        let picks = self.fighting_styles();
        [("Blessed Warrior", "Cleric"), ("Druidic Warrior", "Druid")]
            .into_iter()
            .filter(|(style, _)| picks.iter().any(|p| p == style))
            .filter_map(|(style, list)| {
                let feat = self.all_feats.iter().find(|f| f.name == style)?;
                Some(SpellSource {
                    key: format!("feat:{}", feat.id),
                    label: style.to_string(),
                    list_class_id: self.class_named(list, "XPHB")?.id,
                    cantrips: 2,
                    prepared: 0,
                    max_level: 0,
                    spellbook: None,
                    always: Vec::new(),
                    list_options: Vec::new(),
                    ability_options: Vec::new(),
                })
            })
            .collect()
    }

    fn class_named(&self, name: &str, source: &str) -> Option<&Class> {
        self.classes
            .iter()
            .find(|c| c.name == name && c.source_slug.eq_ignore_ascii_case(source))
    }

    fn class_spell_source(&self, class: &Class, level: i32, ability: &str) -> Option<SpellSource> {
        let cantrips = class
            .table_value(&["Cantrips", "Cantrips Known"], level)
            .unwrap_or(0);
        let max_level = max_spell_level(class, level);
        if cantrips == 0 && max_level == 0 {
            return None;
        }
        let mut always = Vec::new();
        if let Some(additional) = &class.additional_spells {
            // Prefer the spell printing on this class's own list.
            let listed: Vec<Spell> = self
                .all_spells
                .iter()
                .filter(|s| on_list(s, class.id) == Some(true))
                .cloned()
                .collect();
            Core::collect_additional_spells(additional, level, &listed, &class.name, &mut always);
        }
        Some(SpellSource {
            key: format!("class:{}", class.id),
            label: class.name.clone(),
            list_class_id: class.id,
            cantrips,
            prepared: if max_level == 0 {
                0
            } else {
                prepared_limit(class, level, self.builder_modifier(ability))
            },
            max_level,
            spellbook: (class.name == "Wizard").then_some(6 + 2 * (level - 1)),
            always: always.into_iter().map(|(id, _)| id).collect(),
            list_options: Vec::new(),
            ability_options: Vec::new(),
        })
    }

    /// The spells of an origin Magic Initiate feat.
    fn magic_initiate_source(&self) -> Option<SpellSource> {
        let b = &self.builder;
        let feat = [b.background_feat_id, b.bonus_feat_id]
            .into_iter()
            .flatten()
            .filter_map(|id| self.all_feats.iter().find(|f| f.id == id))
            .find(|f| f.name == "Magic Initiate")?;
        let feat_id = feat.id;
        let book = if feat.source_slug.as_deref() == Some("PHB") {
            "PHB"
        } else {
            "XPHB"
        };
        // These 2024 backgrounds name the list.
        let fixed = b
            .bg_id
            .filter(|_| b.background_feat_id == Some(feat_id))
            .and_then(|id| self.backgrounds.iter().find(|bg| bg.id == id))
            .filter(|bg| bg.source_slug.eq_ignore_ascii_case("XPHB"))
            .and_then(|bg| match bg.name.as_str() {
                "Acolyte" => Some("Cleric"),
                "Guide" => Some("Druid"),
                "Sage" => Some("Wizard"),
                _ => None,
            });
        let list_options: Vec<String> = match (fixed, book) {
            (Some(_), _) => Vec::new(),
            (None, "PHB") => ["Bard", "Cleric", "Druid", "Sorcerer", "Warlock", "Wizard"]
                .map(String::from)
                .to_vec(),
            _ => ["Cleric", "Druid", "Wizard"].map(String::from).to_vec(),
        };
        let list = match fixed {
            Some(list) => list.to_string(),
            None => self
                .builder_choice(FEAT_LIST_KEY)
                .filter(|l| list_options.contains(l))
                .unwrap_or_else(|| list_options[0].clone()),
        };
        Some(SpellSource {
            key: format!("feat:{feat_id}"),
            label: format!("Magic Initiate ({list})"),
            list_class_id: self.class_named(&list, book)?.id,
            cantrips: 2,
            prepared: 1,
            max_level: 1,
            spellbook: None,
            always: Vec::new(),
            list_options,
            ability_options: if book == "PHB" {
                Vec::new()
            } else {
                ["int", "wis", "cha"].map(String::from).to_vec()
            },
        })
    }

    fn builder_choice(&self, key: &str) -> Option<String> {
        self.builder.grant_choices.get(key)?.first().cloned()
    }

    /// Spellcasting ability of Magic Initiate: the player's choice, else the
    /// best score. `None` when no such feat needs one.
    pub fn magic_initiate_ability(&self) -> Option<String> {
        let source = self.magic_initiate_source()?;
        if source.ability_options.is_empty() {
            return None;
        }
        self.builder_choice(FEAT_ABILITY_KEY).or_else(|| {
            source
                .ability_options
                .iter()
                .rev() // the first option wins a tie
                .max_by_key(|a| self.builder_modifier(a))
                .cloned()
        })
    }

    /// Record the Magic Initiate ability on the feat it belongs to.
    pub fn set_magic_initiate_abilities(&mut self) {
        let ability = self.magic_initiate_ability();
        let source = self.magic_initiate_source().map(|s| s.key);
        let of = |feat: Option<i32>| {
            let key = feat.map(|id| format!("feat:{id}"));
            ability.clone().filter(|_| key.is_some() && key == source)
        };
        let background = of(self.builder.background_feat_id);
        let bonus = of(self.builder.bonus_feat_id);
        self.builder.background_feat_ability = background;
        self.builder.bonus_feat_ability = bonus;
    }

    /// Spells the player can take from a source, by level then name.
    pub fn builder_available_spells(&self, source: &SpellSource) -> Vec<&Spell> {
        let mut spells: Vec<&Spell> = self
            .all_spells
            .iter()
            .filter(|s| {
                s.level <= source.max_level
                    && (s.level > 0 || source.cantrips > 0)
                    && on_list(s, source.list_class_id) == Some(true)
            })
            .collect();
        spells.sort_by(|a, b| a.level.cmp(&b.level).then_with(|| a.name.cmp(&b.name)));
        spells
    }

    /// False when the backend sent no class spell lists.
    pub fn has_class_spell_lists(&self) -> bool {
        self.all_spells.iter().any(|s| s.classes.is_some())
    }

    fn builder_spell_level(&self, spell_id: i32) -> i32 {
        self.all_spells
            .iter()
            .find(|s| s.id == spell_id)
            .map_or(0, |s| s.level)
    }

    /// Chosen spells of a source: (cantrips, prepared, in the spellbook).
    pub fn builder_spell_counts(&self, source: &SpellSource) -> (i32, i32, i32) {
        let mut counts = (0, 0, 0);
        for pick in self
            .builder
            .spell_picks
            .iter()
            .filter(|p| p.source == source.key)
        {
            if self.builder_spell_level(pick.spell_id) == 0 {
                counts.0 += 1;
                continue;
            }
            counts.1 += i32::from(pick.prepared);
            counts.2 += i32::from(pick.in_spellbook);
        }
        counts
    }

    /// What is still to be chosen, e.g. "2 cantrips (Wizard)".
    pub fn builder_missing_spells(&self) -> Vec<String> {
        let mut out = Vec::new();
        for source in &self.builder_spell_sources() {
            let (cantrips, prepared, book) = self.builder_spell_counts(source);
            for (left, what) in [
                (source.cantrips - cantrips, "cantrip"),
                (source.spellbook.unwrap_or(0) - book, "spellbook spell"),
                (source.prepared - prepared, "prepared spell"),
            ] {
                if left > 0 {
                    let s = if left == 1 { "" } else { "s" };
                    out.push(format!("{left} {what}{s} ({})", source.label));
                }
            }
        }
        out
    }

    /// Space on a spell: take it, prepare it (spellbook), or drop it again.
    pub fn toggle_builder_spell(&mut self, source: &SpellSource, spell_id: i32) {
        self.status_msg.clear();
        if source.always.contains(&spell_id) {
            self.status_msg = "Your class always has this spell prepared.".into();
            return;
        }
        let is_cantrip = self.builder_spell_level(spell_id) == 0;
        let (cantrips, prepared, _) = self.builder_spell_counts(source);
        let has_book = source.spellbook.is_some();
        let at = self
            .builder
            .spell_picks
            .iter()
            .position(|p| p.source == source.key && p.spell_id == spell_id);
        if let Some(at) = at {
            let pick = &mut self.builder.spell_picks[at];
            if !pick.prepared && prepared < source.prepared {
                pick.prepared = true;
            } else {
                if !pick.prepared {
                    self.status_msg = format!(
                        "Removed from the spellbook ({} prepared spells is the limit).",
                        source.prepared
                    );
                }
                self.builder.spell_picks.remove(at);
            }
            return;
        }
        if is_cantrip && cantrips >= source.cantrips {
            self.status_msg = format!("You can only take {} cantrips here.", source.cantrips);
            return;
        }
        if !is_cantrip && !has_book && prepared >= source.prepared {
            self.status_msg = format!("You can only prepare {} spells here.", source.prepared);
            return;
        }
        self.builder.spell_picks.push(BuilderSpellPick {
            source: source.key.clone(),
            spell_id,
            prepared: is_cantrip || !has_book,
            in_spellbook: has_book && !is_cantrip,
        });
    }

    /// Drop picks that no longer fit after an earlier step changed.
    pub fn prune_builder_spells(&mut self) {
        if !self.has_class_spell_lists() {
            return;
        }
        let sources = self.builder_spell_sources();
        let mut kept = Vec::new();
        for source in &sources {
            let allowed: Vec<(i32, i32)> = self
                .builder_available_spells(source)
                .iter()
                .map(|s| (s.id, s.level))
                .collect();
            let (mut cantrips, mut prepared) = (0, 0);
            for pick in &self.builder.spell_picks {
                if pick.source != source.key || source.always.contains(&pick.spell_id) {
                    continue;
                }
                let Some((_, level)) = allowed.iter().find(|(id, _)| *id == pick.spell_id) else {
                    continue;
                };
                let mut pick = pick.clone();
                if *level == 0 {
                    cantrips += 1;
                    if cantrips > source.cantrips {
                        continue;
                    }
                } else if pick.prepared {
                    prepared += 1;
                    if prepared > source.prepared {
                        if !pick.in_spellbook {
                            continue;
                        }
                        pick.prepared = false;
                    }
                }
                kept.push(pick);
            }
        }
        self.builder.spell_picks = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::state::BuilderClassEntry;
    use serde_json::json;

    fn class(id: i32, name: &str, extra: serde_json::Value) -> Class {
        let mut v = json!({
            "id": id, "name": name, "source_slug": "XPHB", "hit_die": 8,
            "skill_choices": [], "starting_equipment": null
        });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn spell(id: i32, level: i32, classes: &[i32]) -> Spell {
        let classes: Vec<_> = classes.iter().map(|id| json!({ "id": id })).collect();
        serde_json::from_value(json!({
            "id": id, "name": format!("Spell {id}"), "source_id": 1,
            "level": level, "school": "V", "classes": classes
        }))
        .unwrap()
    }

    fn entry(id: i32, name: &str, level: i32, subclass: Option<&str>) -> BuilderClassEntry {
        serde_json::from_value(json!({
            "class_id": id, "class_name": name, "source_slug": "XPHB", "level": level,
            "subclass_id": null, "subclass_short_name": subclass
        }))
        .unwrap()
    }

    fn app() -> Core {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.classes = vec![
            class(
                28,
                "Wizard",
                json!({
                    "spellcasting_ability": "int",
                    "spell_slots": [[2, 0], [3, 0], [4, 2]],
                    "class_table": [{
                        "colLabels": ["{@filter Cantrips|spells|level=0}", "Prepared Spells"],
                        "rows": [[3, 4], [3, 5], [3, 6]]
                    }]
                }),
            ),
            class(24, "Tactician", json!({})),
            class(
                27,
                "Paladin",
                json!({ "spellcasting_ability": "cha", "spell_slots": [[0, 0], [2, 0]] }),
            ),
        ];
        core.all_spells = vec![
            spell(1, 0, &[28]),
            spell(2, 1, &[28]),
            spell(3, 2, &[28, 27]),
            spell(4, 1, &[27]),
            spell(5, 3, &[28]),
        ];
        core.builder.spell_picks.clear();
        core
    }

    #[test]
    fn wizard_and_scholar_are_separate_sources() {
        let mut core = app();
        core.builder.multiclass_entries = vec![
            entry(28, "Wizard", 3, None),
            entry(24, "Tactician", 3, Some("Scholar")),
        ];
        let sources = core.builder_spell_sources();
        assert_eq!(sources.len(), 2);
        let w = &sources[0];
        assert_eq!((w.cantrips, w.prepared, w.max_level), (3, 6, 2));
        assert_eq!(w.spellbook, Some(10));
        let s = &sources[1];
        assert_eq!(s.key, "subclass:24");
        assert_eq!((s.cantrips, s.prepared, s.max_level), (2, 3, 1));
        assert_eq!(s.list_class_id, 28);
        let ids = |src| -> Vec<i32> {
            core.builder_available_spells(src)
                .iter()
                .map(|s| s.id)
                .collect()
        };
        assert_eq!(ids(w), [1, 2, 3]);
        assert_eq!(ids(s), [1, 2]);
    }

    #[test]
    fn half_caster_without_slots_has_no_source() {
        let mut core = app();
        core.builder.multiclass_entries = vec![entry(27, "Paladin", 1, None)];
        assert!(core.builder_spell_sources().is_empty());
        core.builder.multiclass_entries[0].level = 2;
        core.builder.abilities = [10, 10, 10, 10, 10, 16];
        assert_eq!(core.builder_spell_sources()[0].prepared, 4);
    }

    #[test]
    fn spellbook_spell_cycles_and_pruning_follows_the_level() {
        let mut core = app();
        core.builder.multiclass_entries = vec![entry(28, "Wizard", 3, None)];
        let source = core.builder_spell_sources().remove(0);
        core.toggle_builder_spell(&source, 3);
        assert!(!core.builder.spell_picks[0].prepared);
        assert!(core.builder.spell_picks[0].in_spellbook);
        core.toggle_builder_spell(&source, 3);
        assert!(core.builder.spell_picks[0].prepared);
        core.toggle_builder_spell(&source, 3);
        assert!(core.builder.spell_picks.is_empty());

        for id in [1, 2, 3] {
            core.toggle_builder_spell(&source, id);
        }
        assert_eq!(core.builder_spell_counts(&source), (1, 0, 2));
        // At level 1 the level 2 spell is out of reach.
        core.builder.multiclass_entries[0].level = 1;
        core.prune_builder_spells();
        let left: Vec<i32> = core
            .builder
            .spell_picks
            .iter()
            .map(|p| p.spell_id)
            .collect();
        assert_eq!(left, [1, 2]);
    }
}
