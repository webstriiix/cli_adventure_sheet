//! Builds the content of the Actions tab the way D&D Beyond lays it out:
//! an attack table, the basic combat actions as one compact list, and only the
//! spells and features the character can actually activate.
//!
//! The UI and the key handler both read the same rows, so the selected row, the
//! detail popup and the limited-use counter can never disagree.

use serde_json::Value;

use crate::Core;
use crate::models::actions::ActionEntry;
use crate::models::compendium::{Item, Spell};
use crate::models::rules;
use crate::utils::weapon_properties::{parse_property_code, property_name};
use crate::utils::{clean_5etools_markup, clean_entry_to_lines};

/// Which of the actions to show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActionsSubTab {
    All,
    Attack,
    Action,
    BonusAction,
    Reaction,
    Other,
    LimitedUse,
}

const BASIC_ACTIONS: &[&str] = &[
    "Attack",
    "Dash",
    "Disengage",
    "Dodge",
    "Grapple",
    "Help",
    "Hide",
    "Improvise",
    "Influence",
    "Magic",
    "Ready",
    "Search",
    "Shove",
    "Study",
    "Utilize",
];
const BASIC_BONUS_ACTIONS: &[&str] = &["Two-Weapon Fighting"];
const BASIC_REACTIONS: &[&str] = &["Opportunity Attack"];
const BASIC_OTHER: &[&str] = &["Interact with an Object"];

/// Features whose text mentions actions but that are not activated themselves.
const PASSIVE_FEATURES: &[&str] = &[
    "spellcasting",
    "pact magic",
    "weapon mastery",
    "ability score improvement",
];

/// How traits and feats word a spell that is free once per rest.
const FREE_CAST: &str = "cast it once without a spell slot";

/// Which part of the action economy something uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    Action,
    Bonus,
    Reaction,
    /// No action, or a trigger such as "when you finish a Short Rest".
    Special,
    /// A spell cast once without a slot. The spell itself is already listed
    /// under its casting time, so this only shows up as a limited use.
    FreeCast,
}

/// One line of the attack table.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackRow {
    pub name: String,
    /// e.g. "Cantrip • Wizard" or "Melee Weapon".
    pub kind: String,
    pub range: String,
    /// "+8" for an attack roll, "DEX 16" for a saving throw.
    pub hit_dc: String,
    pub damage: String,
    /// Damage when a Versatile inventory weapon is held in two hands.
    pub two_handed: Option<String>,
    /// The spell, for a row that is one of the character's spells.
    pub spell_id: Option<i32>,
    pub notes: String,
    pub description: String,
}

/// A spell in one of the compact "Spells" lists.
#[derive(Debug, Clone, PartialEq)]
pub struct SpellRef {
    pub name: String,
    pub level: i32,
    pub concentration: bool,
    pub ritual: bool,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Uses {
    /// Name the counter is stored under.
    pub counter: String,
    pub max: i32,
    pub current: i32,
    pub reset: String,
    /// "d4" when every use is a die that is rolled.
    pub die: Option<String>,
    /// The server keeps this counter; the others are kept on this computer.
    pub on_server: bool,
}

/// A pool of dice that belongs to another feature, e.g. the Perfect Plan dice
/// that Analyze spends and Contingency Plan gives back.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedPool {
    /// e.g. "Perfect Plan dice".
    pub label: String,
    pub uses: Uses,
    /// Dice that come back when this feature is used; 0 when it spends them.
    pub regain: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FeatureRow {
    pub name: String,
    pub activation: Activation,
    pub description: String,
    pub uses: Option<Uses>,
    pub shares: Option<SharedPool>,
    /// "8 temp HP" for a feature that gives a computed amount.
    pub temp_hp: Option<String>,
}

/// A feature text as written in the compendium.
pub(crate) struct FeatureText {
    pub(crate) name: String,
    pub(crate) text: String,
    /// Level in the class that grants it, or the character level.
    level: i32,
    feat_id: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ActionRow {
    /// Group title, e.g. "ACTIONS • Attacks per Action: 1".
    Group(String),
    AttackHeader,
    Attack(AttackRow),
    /// Compact list of the standard combat actions.
    Basic(&'static [&'static str]),
    Spells {
        title: &'static str,
        spells: Vec<SpellRef>,
    },
    Feature(FeatureRow),
}

impl ActionRow {
    pub fn is_selectable(&self) -> bool {
        !matches!(self, ActionRow::Group(_) | ActionRow::AttackHeader)
    }
}

impl Core {
    /// The rows of the active Actions sub-tab, top to bottom.
    pub fn action_rows(&self, tab: ActionsSubTab) -> Vec<ActionRow> {
        let features = self.activatable_features();
        let mut rows = Vec::new();

        if tab == ActionsSubTab::LimitedUse {
            rows.extend(
                features
                    .into_iter()
                    .filter(|f| f.uses.is_some())
                    .map(ActionRow::Feature),
            );
            return rows;
        }

        let all = tab == ActionsSubTab::All;
        if all || matches!(tab, ActionsSubTab::Attack | ActionsSubTab::Action) {
            rows.push(ActionRow::Group(format!(
                "ACTIONS • Attacks per Action: {}",
                self.attacks_per_action()
            )));
            rows.push(ActionRow::AttackHeader);
            rows.extend(self.attack_rows().into_iter().map(ActionRow::Attack));
            if tab != ActionsSubTab::Attack {
                rows.push(ActionRow::Basic(BASIC_ACTIONS));
                push_features(&mut rows, &features, Activation::Action);
            }
        }
        if all || tab == ActionsSubTab::BonusAction {
            rows.push(ActionRow::Group("BONUS ACTIONS".into()));
            rows.push(ActionRow::Basic(BASIC_BONUS_ACTIONS));
            self.push_spells(&mut rows, "Spells", |s| spell_unit(s) == "bonus");
            push_features(&mut rows, &features, Activation::Bonus);
        }
        if all || tab == ActionsSubTab::Reaction {
            rows.push(ActionRow::Group("REACTIONS".into()));
            rows.push(ActionRow::Basic(BASIC_REACTIONS));
            self.push_spells(&mut rows, "Spells", |s| spell_unit(s) == "reaction");
            push_features(&mut rows, &features, Activation::Reaction);
        }
        if all || tab == ActionsSubTab::Other {
            rows.push(ActionRow::Group("OTHER".into()));
            rows.push(ActionRow::Basic(BASIC_OTHER));
            self.push_spells(&mut rows, "Spells", |s| {
                !is_ritual(s) && !matches!(spell_unit(s), "action" | "bonus" | "reaction")
            });
            self.push_spells(&mut rows, "Ritual Spells", is_ritual);
            push_features(&mut rows, &features, Activation::Special);
        }
        rows
    }

    /// Title and full text for the detail popup of a row.
    pub fn action_row_detail(&self, row: &ActionRow) -> Option<(String, String)> {
        match row {
            ActionRow::Group(_) | ActionRow::AttackHeader => None,
            ActionRow::Attack(a) => Some((a.name.clone(), a.description.clone())),
            ActionRow::Feature(f) => Some((f.name.clone(), f.description.clone())),
            ActionRow::Spells { title, spells } => Some((
                title.to_string(),
                spells
                    .iter()
                    .map(|s| format!("{}\n{}", s.name.to_uppercase(), s.description))
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            )),
            ActionRow::Basic(names) => Some((
                "Actions in Combat".into(),
                names
                    .iter()
                    .map(|n| format!("{}\n{}", n.to_uppercase(), self.basic_action_text(n)))
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            )),
        }
    }

    /// Rules text of a standard action, preferring the 2024 rules.
    fn basic_action_text(&self, name: &str) -> String {
        let wanted = match name {
            "Improvise" => "Improvising an Action",
            "Interact with an Object" => "Use an Object",
            other => other,
        };
        let entries: &[ActionEntry] = self.char_actions.as_ref().map_or(&[], |a| &a.all);
        let matching = |source: &str| {
            entries.iter().find(|e| {
                e.name.eq_ignore_ascii_case(wanted) && e.source.as_deref() == Some(source)
            })
        };
        matching("XPHB")
            .or_else(|| matching("PHB"))
            .and_then(|e| e.description.as_deref())
            .map(clean_5etools_markup)
            .unwrap_or_else(|| "No description available.".into())
    }

    pub(crate) fn total_level(&self) -> i32 {
        self.active_total_level.unwrap_or_else(|| {
            self.active_character
                .as_ref()
                .map_or(1, |c| rules::level_from_xp(c.experience_pts))
        })
    }

    pub(crate) fn proficiency(&self) -> i32 {
        self.active_proficiency_bonus
            .unwrap_or_else(|| rules::proficiency_bonus(self.total_level()))
    }

    /// Whether a class or subclass gives this feature at its current level.
    pub fn has_class_feature(&self, name: &str) -> bool {
        self.class_feature_texts()
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(name))
    }

    /// Every class and subclass feature.
    fn class_feature_texts(&self) -> Vec<FeatureText> {
        let feature = |name: &str, entries: &Option<Vec<Value>>, level: i32| FeatureText {
            name: name.to_string(),
            text: entries
                .iter()
                .flatten()
                .flat_map(clean_entry_to_lines)
                .collect::<Vec<_>>()
                .join("\n"),
            level,
            feat_id: None,
        };
        if self.char_class_sections.is_empty() {
            let class = self.char_class_features.iter();
            let subclass = self.char_subclass_features.iter();
            let level = self.total_level();
            return class
                .map(|f| feature(&f.name, &f.entries, level))
                .chain(subclass.map(|f| feature(&f.name, &f.entries, level)))
                .collect();
        }
        self.char_class_sections
            .iter()
            .flat_map(|s| {
                let class = s.features.iter();
                let subclass = s.subclass_features.iter();
                class
                    .map(|f| feature(&f.name, &f.entries, s.class_level))
                    .chain(subclass.map(|f| feature(&f.name, &f.entries, s.class_level)))
            })
            .collect()
    }

    pub(crate) fn attacks_per_action(&self) -> i32 {
        self.class_feature_texts()
            .iter()
            .map(|f| match f.name.to_lowercase().as_str() {
                "extra attack" => 2,
                "two extra attacks" => 3,
                "three extra attacks" => 4,
                _ => 1,
            })
            .max()
            .unwrap_or(1)
    }

    // ── Attack table ───────────────────────────────────────────────────────

    pub(crate) fn attack_rows(&self) -> Vec<AttackRow> {
        let mut weapons = Vec::new();
        let mut unarmed = Vec::new();
        for entry in self.derive_actions() {
            if entry.name == "Unarmed Strike" {
                unarmed.push(attack_from_entry(entry, "Melee Attack", String::new()));
            } else if entry.hit_bonus.is_some() {
                let item = self.inventory_weapon(&entry.name);
                let kind = match item.and_then(|i| i.item_type.as_deref()) {
                    Some(t) if parse_property_code(t) == "R" => "Ranged Weapon",
                    _ => "Melee Weapon",
                };
                let notes = item.map(weapon_notes).unwrap_or_default();
                let two_handed = item.and_then(|i| {
                    let ability_mod = self.weapon_ability_modifier(i)?;
                    self.weapon_damage_text(i, ability_mod, true)
                });
                let mut row = attack_from_entry(entry, kind, notes);
                row.two_handed = two_handed;
                weapons.push(row);
            }
        }
        // Weapons the server knows about but the local compendium does not.
        if let Some(actions) = &self.char_actions {
            for entry in &actions.attack {
                let known = weapons.iter().chain(&unarmed).any(|w| w.name == entry.name);
                if !known {
                    weapons.push(attack_from_entry(entry.clone(), "Weapon", String::new()));
                }
            }
        }
        weapons.extend(self.spell_attack_rows("action"));
        weapons.extend(unarmed);
        weapons
    }

    fn inventory_weapon(&self, name: &str) -> Option<&Item> {
        self.char_inventory
            .iter()
            .filter_map(|inv| self.all_items.iter().find(|i| i.id == inv.item_id))
            .find(|i| i.name == name)
    }

    /// Spells with this casting time that roll to hit or ask for a saving throw.
    pub(crate) fn spell_attack_rows(&self, unit: &str) -> Vec<AttackRow> {
        let casters = self.spellcasting_classes();
        self.castable_spells(false)
            .into_iter()
            .filter(|s| spell_unit(s) == unit)
            .filter_map(|spell| {
                let damage = self.cantrip_bonus(spell, spell_damage(spell, self.total_level())?);
                let caster = casters
                    .iter()
                    .find(|(class, ..)| spell_is_on_class_list(spell, class))
                    .or_else(|| casters.first());
                let hit_dc = if is_spell_attack(spell) {
                    caster.map(|(_, _, attack, _)| rules::format_modifier(*attack))
                } else {
                    let ability = spell_save_ability(spell)?;
                    caster.map(|(_, _, _, dc)| format!("{ability} {dc}"))
                };
                let source = self
                    .spell_sources
                    .get(&spell.id)
                    .filter(|s| s.as_str() != "Spellbook")
                    .cloned()
                    .or_else(|| caster.map(|(class, ..)| class.clone()));
                let level = level_label(spell.level);
                Some(AttackRow {
                    name: spell.name.clone(),
                    kind: match source {
                        Some(source) => format!("{level} • {source}"),
                        None => level,
                    },
                    range: spell_range(spell),
                    hit_dc: hit_dc.unwrap_or_else(|| "--".into()),
                    damage,
                    two_handed: None,
                    spell_id: Some(spell.id),
                    notes: spell_components(spell),
                    description: spell_text(spell),
                })
            })
            .collect()
    }

    /// Adds what the dice alone do not show: the number of beams, and the
    /// Charisma of Agonizing Blast. Which cantrip was chosen for it is not
    /// stored; it is Eldritch Blast, the only one the 2014 version allows.
    pub fn cantrip_bonus(&self, spell: &Spell, damage: String) -> String {
        if spell.level != 0 {
            return damage;
        }
        let mut damage = damage;
        if spell.name == "Eldritch Blast"
            && self.has_class_feature("Invocation: Agonizing Blast")
            && let Some(c) = &self.active_character
            && let Some((dice, kind)) = damage.split_once(' ')
            && c.ability_modifier("cha") != 0
        {
            let bonus = rules::format_modifier(c.ability_modifier("cha"));
            damage = format!("{dice}{bonus} {kind}");
        }
        match beams(spell, self.total_level()) {
            1 => damage,
            n => format!("{n}x {damage}"),
        }
    }

    // ── Spells ─────────────────────────────────────────────────────────────

    /// Cantrips and prepared spells, by level then name. A Wizard can also cast
    /// unprepared rituals straight from the spellbook.
    pub(crate) fn castable_spells(&self, include_spellbook_rituals: bool) -> Vec<&Spell> {
        let spellbook_rituals = include_spellbook_rituals
            && (self.char_class_name.eq_ignore_ascii_case("wizard")
                || self
                    .char_class_sections
                    .iter()
                    .any(|s| s.class_name.eq_ignore_ascii_case("wizard")));
        let mut spells: Vec<&Spell> = self
            .char_spells
            .iter()
            .filter_map(|cs| {
                let spell = self.all_spells.iter().find(|s| s.id == cs.spell_id)?;
                let castable =
                    spell.level == 0 || cs.is_prepared || (spellbook_rituals && is_ritual(spell));
                castable.then_some(spell)
            })
            .collect();
        spells.sort_by(|a, b| a.level.cmp(&b.level).then_with(|| a.name.cmp(&b.name)));
        spells.dedup_by(|a, b| a.name == b.name);
        spells
    }

    fn push_spells(
        &self,
        rows: &mut Vec<ActionRow>,
        title: &'static str,
        belongs: impl Fn(&Spell) -> bool,
    ) {
        let spells: Vec<SpellRef> = self
            .castable_spells(title == "Ritual Spells")
            .into_iter()
            .filter(|s| belongs(s))
            .map(|s| SpellRef {
                name: s.name.clone(),
                level: s.level,
                concentration: s.concentration.unwrap_or(false),
                ritual: is_ritual(s),
                description: spell_text(s),
            })
            .collect();
        if !spells.is_empty() {
            rows.push(ActionRow::Spells { title, spells });
        }
    }

    // ── Features ───────────────────────────────────────────────────────────

    /// Every class feature, species trait and feat.
    pub(crate) fn feature_texts(&self) -> Vec<FeatureText> {
        let total_level = self.total_level();
        let traits = self
            .char_race_traits
            .iter()
            .map(|(name, text)| FeatureText {
                name: name.clone(),
                text: text.clone(),
                level: total_level,
                feat_id: None,
            });
        let feats = self.char_feats.iter().filter_map(|cf| {
            let feat = self.all_feats.iter().find(|f| f.id == cf.feat_id)?;
            Some(FeatureText {
                name: feat.name.clone(),
                text: clean_entry_to_lines(&feat.entries).join("\n"),
                level: total_level,
                feat_id: Some(feat.id),
            })
        });
        self.class_feature_texts()
            .into_iter()
            .chain(traits)
            .chain(feats)
            .collect()
    }

    /// The rules text of everything in [`Self::feature_texts`].
    pub(crate) fn rules_texts(&self) -> Vec<String> {
        self.feature_texts().into_iter().map(|f| f.text).collect()
    }

    /// Class features, species traits and feats that are activated or have
    /// limited uses. Passive features belong to the Features & Traits tab.
    pub(crate) fn activatable_features(&self) -> Vec<FeatureRow> {
        let texts = self.feature_texts();
        let pools: Vec<SharedPool> = texts.iter().filter_map(|f| self.dice_pool(f)).collect();

        let mut rows: Vec<FeatureRow> = Vec::new();
        for feature in &texts {
            let name = &feature.name;
            if PASSIVE_FEATURES.contains(&name.to_lowercase().as_str())
                || rows.iter().any(|r| r.name == *name)
            {
                continue;
            }
            if feature.text.contains(FREE_CAST) {
                rows.extend(self.free_casts(feature));
                continue;
            }
            let activation = activation_in_text(&feature.text);
            let own_pool = pools.iter().find(|p| p.uses.counter == *name);
            let uses = match own_pool {
                Some(pool) => Some(pool.uses.clone()),
                None => self.feature_uses(feature),
            };
            if activation.is_none() && uses.is_none() {
                continue;
            }
            let shares = match own_pool {
                Some(_) => None,
                None => pools.iter().find_map(|p| share_of(p, &feature.text)),
            };
            rows.push(FeatureRow {
                name: name.clone(),
                activation: activation.unwrap_or(Activation::Special),
                description: feature.text.clone(),
                uses,
                shares,
                temp_hp: self.temp_hp_label(&feature.text),
            });
        }

        // Counters whose feature text is not available locally.
        for entry in self.char_actions.iter().flat_map(|a| &a.limited_use) {
            let listed = rows.iter().any(|r| {
                r.name == entry.name || r.uses.as_ref().is_some_and(|u| u.counter == entry.name)
            });
            if listed {
                continue;
            }
            let description = entry.description.clone().unwrap_or_default();
            rows.push(FeatureRow {
                name: entry.name.clone(),
                activation: activation_in_text(&description).unwrap_or(Activation::Special),
                description: clean_5etools_markup(&description),
                uses: self.tracked_uses(&entry.name),
                shares: None,
                temp_hp: self.temp_hp_label(&clean_5etools_markup(&description)),
            });
        }
        rows
    }

    /// The feature's own uses. The server only remembers class counters: what
    /// it sends for a feat is a fixed number, so those are counted here.
    fn feature_uses(&self, feature: &FeatureText) -> Option<Uses> {
        let from_server = self.tracked_uses(&feature.name);
        if feature.feat_id.is_none() && from_server.is_some() {
            return from_server;
        }
        self.uses_in_text(&feature.text)
            .or_else(|| from_server.map(|u| (u.max, u.reset)))
            .map(|(max, reset)| self.local_uses(&feature.name, max, reset))
    }

    /// Uses of a counter the app keeps. When the server keeps the counters
    /// (`resource_pools` is `Some`), its number is used and it is saved there;
    /// otherwise the uses spent on this computer count.
    fn local_uses(&self, counter: &str, max: i32, reset: String) -> Uses {
        let current = match &self.resource_pools {
            Some(pools) => match pools.iter().find(|p| p.resource_name == counter) {
                Some(pool) => pool.uses_remaining,
                None => max - self.spent_uses.get(counter).copied().unwrap_or(0),
            },
            None => max - self.spent_uses.get(counter).copied().unwrap_or(0),
        };
        Uses {
            counter: counter.to_string(),
            max,
            current: current.clamp(0, max),
            reset,
            die: None,
            on_server: self.resource_pools.is_some(),
        }
    }

    /// The pool behind a feature that hands out a number of "<name> dice", sized
    /// by an ability modifier or the proficiency bonus. Some pools switch to a
    /// bigger formula once the class reaches a given level.
    fn dice_pool(&self, feature: &FeatureText) -> Option<SharedPool> {
        const EQUAL: &str = " dice equal to your ";
        let lower = feature.text.to_ascii_lowercase();
        let end = lower.find(EQUAL)?;
        let start = lower[..end].rfind("number of ")? + "number of ".len();
        let amount = &lower[end + EQUAL.len()..];
        let mut max = self.amount_in_text(amount)?;

        let upgrade = format!(
            ", your maximum number of {} dice is instead equal to your ",
            &lower[start..end]
        );
        if let Some(at) = lower.find(&upgrade) {
            let needed: Option<i32> = lower[..at]
                .rsplit(' ')
                .next()
                .and_then(|level| level.parse().ok());
            if needed.is_some_and(|level| feature.level >= level) {
                max = self
                    .amount_in_text(&lower[at + upgrade.len()..])
                    .unwrap_or(max);
            }
        }

        let die = amount.split_once("which are d").map(|(_, rest)| {
            let sides: String = rest.chars().take_while(char::is_ascii_digit).collect();
            format!("d{sides}")
        });
        let reset = reset_in_text(&lower[end..]).unwrap_or("Long Rest");
        Some(SharedPool {
            label: format!("{} dice", &feature.text[start..end]),
            uses: Uses {
                die,
                ..self.local_uses(&feature.name, max, reset.into())
            },
            regain: 0,
        })
    }

    /// Works out an ability modifier, the proficiency bonus or their sum, with
    /// the minimum given in brackets. `text` is lowercase and starts right after
    /// "equal to your ".
    fn amount_in_text(&self, text: &str) -> Option<i32> {
        let sentence = text.split('.').next()?;
        let amount = if sentence.starts_with("proficiency bonus") {
            self.proficiency()
        } else {
            let key = ability_code(sentence.split(' ').next()?)?.to_lowercase();
            let modifier = self.active_character.as_ref()?.ability_modifier(&key);
            let plus_proficiency = sentence.contains("modifier plus your proficiency bonus");
            modifier
                + if plus_proficiency {
                    self.proficiency()
                } else {
                    0
                }
        };
        let minimum = sentence
            .split_once("(minimum of ")
            .and_then(|(_, rest)| rest.split([' ', ')']).next()?.parse().ok())
            .unwrap_or(1);
        Some(amount.max(minimum))
    }

    /// One row per spell a trait or feat lets the character cast without a slot.
    fn free_casts(&self, feature: &FeatureText) -> Vec<FeatureRow> {
        let reset = feature
            .text
            .split_once(FREE_CAST)
            .and_then(|(_, rest)| reset_in_text(&rest.to_lowercase()))
            .unwrap_or("Long Rest");
        let row = |name: String, counter: &str, description: String| FeatureRow {
            name,
            activation: Activation::FreeCast,
            description: format!("One free casting, no spell slot needed.\n{description}"),
            uses: Some(self.local_uses(counter, 1, reset.into())),
            shares: None,
            temp_hp: None,
        };

        if let Some(feat_id) = feature.feat_id {
            let spell = self
                .char_spells
                .iter()
                .filter(|cs| cs.source_type == "feat" && cs.source_feat_id == Some(feat_id))
                .filter_map(|cs| self.all_spells.iter().find(|s| s.id == cs.spell_id))
                .find(|s| s.level > 0);
            let name = match spell {
                Some(spell) => format!("{} ({})", spell.name, feature.name),
                None => feature.name.clone(),
            };
            return vec![row(name, &feature.name, feature.text.clone())];
        }

        let spells = self.lineage_spells(&feature.name);
        if spells.is_empty() {
            return vec![row(
                feature.name.clone(),
                &feature.name,
                feature.text.clone(),
            )];
        }
        spells
            .into_iter()
            .map(|spell| {
                let name = format!("{spell} ({})", self.char_subrace_name);
                row(name.clone(), &name, feature.text.clone())
            })
            .collect()
    }

    /// The leveled spells of the character's lineage, read from the table of a
    /// species trait whose columns are "Lineage", "Level 1", "Level 3", ...
    fn lineage_spells(&self, trait_name: &str) -> Vec<String> {
        const TAG: &str = "{@spell ";
        let race_id = self.active_character.as_ref().and_then(|c| c.race_id);
        let table = self
            .races
            .iter()
            .find(|r| Some(r.id) == race_id)
            .and_then(|r| r.entries.as_ref())
            .into_iter()
            .flatten()
            .find(|e| e.get("name").and_then(Value::as_str) == Some(trait_name))
            .and_then(|e| e.get("entries")?.as_array())
            .and_then(|entries| entries.iter().find(|e| e.get("colLabels").is_some()));
        let row = table.and_then(|t| {
            t.get("rows")?
                .as_array()?
                .iter()
                .filter_map(Value::as_array)
                .find(|row| {
                    row.first()
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&self.char_subrace_name))
                })
        });
        let (Some(row), Some(labels)) = (row, table.and_then(|t| t.get("colLabels")?.as_array()))
        else {
            return Vec::new();
        };
        labels
            .iter()
            .zip(row)
            .filter(|(label, _)| {
                label
                    .as_str()
                    .and_then(|l| l.strip_prefix("Level ")?.parse::<i32>().ok())
                    // The level 1 column holds the cantrip.
                    .is_some_and(|level| level > 1 && level <= self.total_level())
            })
            .filter_map(|(_, cell)| {
                let cell = cell.as_str()?;
                let start = cell.find(TAG)? + TAG.len();
                cell[start..].split(['|', '}']).next().map(String::from)
            })
            .collect()
    }

    /// Uses the server keeps a counter for.
    fn tracked_uses(&self, name: &str) -> Option<Uses> {
        let entry = self
            .char_actions
            .as_ref()?
            .limited_use
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))?;
        let max = entry.max_uses.filter(|m| *m > 0)?;
        // With the server's counters, a counter missing from its list is full.
        let left = match &self.resource_pools {
            Some(pools) => pools
                .iter()
                .find(|p| p.resource_name == entry.name)
                .map_or(max, |p| p.uses_remaining),
            None => entry.current_uses.unwrap_or(max),
        };
        Some(Uses {
            counter: entry.name.clone(),
            max,
            current: left.clamp(0, max),
            reset: entry
                .reset_type
                .clone()
                .unwrap_or_else(|| "Long Rest".into()),
            die: None,
            on_server: true,
        })
    }

    /// `(maximum, reset)` described in the feature text, e.g. "You can use this
    /// feature twice".
    fn uses_in_text(&self, text: &str) -> Option<(i32, String)> {
        let text = text.to_lowercase().replace('’', "'");
        let after = |needle: &str| text.find(needle).map(|i| &text[i + needle.len()..]);

        let (max, rest) = if let Some(rest) = after("use this feature twice") {
            (2, rest)
        } else if let Some(rest) = after("a number of times equal to your ") {
            (self.amount_in_text(rest)?, rest)
        } else {
            let rest = after("once you use this feature, you can't")
                .or_else(|| after("can't do so again until"))
                .or_else(|| after("can't use it again until"))
                .or_else(|| after("can't use this feature again until"))?;
            (1, rest)
        };

        Some((max, reset_in_text(rest)?.into()))
    }

    // ── Spending and recovering uses ───────────────────────────────────────

    /// Change a counter kept on this computer by `delta` and save it.
    pub fn change_local_uses(&mut self, uses: &Uses, delta: i32) {
        let left = (uses.current + delta).clamp(0, uses.max);
        self.spent_uses
            .insert(uses.counter.clone(), uses.max - left);
        self.save_spent_uses();
    }

    /// Refill the counters kept on this computer after a rest.
    /// The server does the same to its counters: a long rest removes them all,
    /// a short rest only those that reset on a short rest.
    pub fn refill_local_uses(&mut self, long_rest: bool) {
        if long_rest {
            self.spent_uses.clear();
        } else {
            for uses in self
                .activatable_features()
                .into_iter()
                .filter_map(|f| f.uses)
                .filter(|u| u.reset.contains("Short"))
            {
                self.spent_uses.remove(&uses.counter);
            }
        }
        if let Some(pools) = &mut self.resource_pools {
            if long_rest {
                pools.clear();
            } else {
                pools.retain(|p| p.reset_on.as_deref() != Some("short_rest"));
            }
        }
        self.save_spent_uses();
    }

    pub(crate) fn save_spent_uses(&self) {
        if let Some(character) = &self.active_character {
            self.storage.save_spent_uses(character.id, &self.spent_uses);
        }
    }
}

/// The first kind of rest named in a lowercase text.
fn reset_in_text(text: &str) -> Option<&'static str> {
    [
        ("short or long rest", "Short or Long Rest"),
        ("short rest", "Short Rest"),
        ("long rest", "Long Rest"),
    ]
    .into_iter()
    .filter_map(|(needle, label)| text.find(needle).map(|i| (i, label)))
    .min_by_key(|(i, _)| *i)
    .map(|(_, label)| label)
}

/// How a feature with this text uses a pool that belongs to another feature.
fn share_of(pool: &SharedPool, text: &str) -> Option<SharedPool> {
    let text = text.to_lowercase();
    let dice = pool.label.to_lowercase();
    let die = dice.replace(" dice", " die");
    if !text.contains(&dice) && !text.contains(&die) {
        return None;
    }
    let gives_back = format!("regain a number of expended {dice} equal to half your maximum");
    let regain = match text.split_once(&gives_back) {
        Some((_, rest)) if rest.trim_start().starts_with("(rounded up)") => (pool.uses.max + 1) / 2,
        Some(_) => pool.uses.max / 2,
        None => 0,
    };
    Some(SharedPool {
        regain,
        ..pool.clone()
    })
}

fn push_features(rows: &mut Vec<ActionRow>, features: &[FeatureRow], activation: Activation) {
    rows.extend(
        features
            .iter()
            .filter(|f| f.activation == activation)
            .cloned()
            .map(ActionRow::Feature),
    );
}

/// The part of the action economy a feature text says it uses. When it names
/// more than one, the first mention wins, so each feature is listed once.
pub(crate) fn activation_in_text(text: &str) -> Option<Activation> {
    const PHRASES: &[(&str, Activation)] = &[
        ("as a bonus action", Activation::Bonus),
        ("take a bonus action", Activation::Bonus),
        ("use a bonus action", Activation::Bonus),
        ("use your bonus action", Activation::Bonus),
        ("as a reaction", Activation::Reaction),
        ("take a reaction", Activation::Reaction),
        ("use a reaction", Activation::Reaction),
        ("use your reaction", Activation::Reaction),
        ("as an action", Activation::Action),
        ("as a magic action", Activation::Action),
        ("take a magic action", Activation::Action),
        ("use an action", Activation::Action),
        ("use your action", Activation::Action),
    ];
    let text = clean_5etools_markup(text).to_lowercase();
    PHRASES
        .iter()
        .filter_map(|(phrase, activation)| text.find(phrase).map(|i| (i, *activation)))
        .min_by_key(|(i, _)| *i)
        .map(|(_, activation)| activation)
}

fn attack_from_entry(entry: ActionEntry, kind: &str, notes: String) -> AttackRow {
    AttackRow {
        name: entry.name,
        kind: kind.into(),
        range: entry.range.unwrap_or_else(|| "5 ft.".into()),
        hit_dc: entry.hit_bonus.unwrap_or_else(|| "--".into()),
        damage: entry.damage.unwrap_or_else(|| "--".into()),
        two_handed: None,
        spell_id: None,
        notes,
        description: entry
            .description
            .map(|d| clean_5etools_markup(&d))
            .unwrap_or_default(),
    }
}

fn weapon_notes(item: &Item) -> String {
    item.properties
        .iter()
        .flatten()
        .map(|p| property_name(parse_property_code(p)))
        .collect::<Vec<_>>()
        .join(", ")
}

// ── Reading 5e-tools spell data ─────────────────────────────────────────────

pub(crate) fn spell_unit(spell: &Spell) -> &str {
    spell
        .casting_time
        .as_ref()
        .and_then(|t| t.first())
        .and_then(|t| t.get("unit"))
        .and_then(Value::as_str)
        .unwrap_or("action")
}

pub(crate) fn is_ritual(spell: &Spell) -> bool {
    spell.ritual.unwrap_or(false)
}

fn level_label(level: i32) -> String {
    match level {
        0 => "Cantrip".into(),
        n => format!("{} Level", ordinal(n)),
    }
}

pub fn ordinal(n: i32) -> String {
    match n {
        1 => "1st".into(),
        2 => "2nd".into(),
        3 => "3rd".into(),
        n => format!("{n}th"),
    }
}

pub(crate) fn spell_text(spell: &Spell) -> String {
    spell
        .entries
        .iter()
        .flatten()
        .chain(&spell.entries_higher_lvl)
        .flat_map(clean_entry_to_lines)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every string inside a 5e-tools entry, tags included.
pub(crate) fn raw_strings(value: &Value, out: &mut String) {
    match value {
        Value::String(s) => {
            out.push_str(s);
            out.push(' ');
        }
        Value::Array(a) => a.iter().for_each(|v| raw_strings(v, out)),
        Value::Object(o) => o.values().for_each(|v| raw_strings(v, out)),
        _ => {}
    }
}

fn raw_spell_text(spell: &Spell) -> String {
    let mut raw = String::new();
    for entry in spell.entries.iter().flatten() {
        raw_strings(entry, &mut raw);
    }
    raw
}

fn is_spell_attack(spell: &Spell) -> bool {
    let text = raw_spell_text(spell).to_lowercase();
    [
        "spell attack",
        "ranged attack roll against",
        "melee attack roll against",
    ]
    .iter()
    .any(|p| text.contains(p))
}

fn ability_code(ability: &str) -> Option<&'static str> {
    Some(match ability.to_lowercase().as_str() {
        "strength" => "STR",
        "dexterity" => "DEX",
        "constitution" => "CON",
        "intelligence" => "INT",
        "wisdom" => "WIS",
        "charisma" => "CHA",
        _ => return None,
    })
}

/// The ability of the first "<Ability> saving throw" in the spell text.
fn spell_save_ability(spell: &Spell) -> Option<&'static str> {
    let text = clean_5etools_markup(&raw_spell_text(spell));
    text.match_indices(" saving throw")
        .find_map(|(i, _)| ability_code(text[..i].rsplit(' ').next()?))
}

/// How many beams a cantrip has at this level. The 2024 rules write "two beams
/// at level 5" and the older ones "two beams at 5th level".
fn beams(spell: &Spell, level: i32) -> usize {
    let mut text = raw_spell_text(spell);
    if let Some(entries) = &spell.entries_higher_lvl {
        raw_strings(entries, &mut text);
    }
    ["two", "three", "four"]
        .iter()
        .zip(2..)
        .filter(|(word, _)| {
            text.split_once(&format!("{word} beams at "))
                .and_then(|(_, rest)| {
                    let digits = rest.trim_start_matches("level ");
                    let end = digits.find(|c: char| !c.is_ascii_digit());
                    digits[..end.unwrap_or(digits.len())].parse().ok()
                })
                .is_some_and(|needed: i32| level >= needed)
        })
        .map(|(_, count)| count)
        .max()
        .unwrap_or(1)
}

/// Damage dice and type, e.g. "2d8 Cold". Cantrips use the dice for the
/// character's level. `None` when the spell deals no damage.
fn spell_damage(spell: &Spell, level: i32) -> Option<String> {
    const TAG: &str = "{@damage ";
    let raw = raw_spell_text(spell);
    let start = raw.find(TAG)? + TAG.len();
    // "deals an extra {@damage 1d4}" boosts another attack (Enlarge/Reduce).
    if raw[..start - TAG.len()].trim_end().ends_with("extra") {
        return None;
    }
    let end = start + raw[start..].find('}')?;
    let mut dice = raw[start..end].split('|').next()?.to_string();

    let tier = match level {
        17.. => 3,
        11.. => 2,
        5.. => 1,
        _ => 0,
    };
    if spell.level == 0 && tier > 0 {
        // "... levels 5 ({@damage 2d8}), 11 ({@damage 3d8}), and 17 (...)".
        // Older spells say this in their main text.
        let mut upgrade = raw.clone();
        if let Some(entries) = &spell.entries_higher_lvl {
            raw_strings(entries, &mut upgrade);
        }
        if let Some(better) = upgrade
            .split("({@damage ")
            .nth(tier)
            .and_then(|s| s.split(['}', '|']).next())
        {
            dice = better.to_string();
        }
    }

    const TYPES: &[&str] = &[
        "Acid",
        "Bludgeoning",
        "Cold",
        "Fire",
        "Force",
        "Lightning",
        "Necrotic",
        "Piercing",
        "Poison",
        "Psychic",
        "Radiant",
        "Slashing",
        "Thunder",
    ];
    let next_word = raw[end + 1..].split_whitespace().next().unwrap_or("");
    let kind = TYPES
        .iter()
        .find(|t| t.eq_ignore_ascii_case(next_word))
        .copied()
        .unwrap_or("(varies)");
    Some(format!("{dice} {kind}"))
}

fn spell_is_on_class_list(spell: &Spell, class: &str) -> bool {
    spell.classes.iter().flatten().any(|c| {
        c.as_str()
            .or_else(|| c.get("name").and_then(Value::as_str))
            .is_some_and(|name| name.eq_ignore_ascii_case(class))
    })
}

pub(crate) fn spell_range(spell: &Spell) -> String {
    let Some(range) = &spell.range else {
        return "--".into();
    };
    let shape = range.get("type").and_then(Value::as_str).unwrap_or("");
    let distance = range.get("distance");
    let kind = distance
        .and_then(|d| d.get("type"))
        .and_then(Value::as_str)
        .unwrap_or(shape);
    let amount = distance
        .and_then(|d| d.get("amount"))
        .and_then(Value::as_i64);
    match (amount, kind) {
        (Some(n), unit) => {
            let unit = if unit == "miles" { "mi." } else { "ft." };
            match shape {
                "point" | "" => format!("{n} {unit}"),
                shape => format!("{n} {unit} {shape}"),
            }
        }
        (None, "touch") => "Touch".into(),
        (None, "self") => "Self".into(),
        (None, "sight") => "Sight".into(),
        _ => "Special".into(),
    }
}

pub(crate) fn spell_components(spell: &Spell) -> String {
    let has = |key: &str| {
        spell
            .components
            .as_ref()
            .and_then(|c| c.get(key))
            .is_some_and(|v| v.as_bool() != Some(false) && !v.is_null())
    };
    let mut notes: Vec<&str> = Vec::new();
    for (key, label) in [("v", "V"), ("s", "S"), ("m", "M")] {
        if has(key) {
            notes.push(label);
        }
    }
    let mut notes = notes.join("/");
    if spell.concentration.unwrap_or(false) {
        notes.push_str(", Conc.");
    }
    notes
}

#[cfg(test)]
#[path = "actions_view_tests.rs"]
mod tests;
