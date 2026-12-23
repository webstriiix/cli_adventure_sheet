//! The tabs of the sheet next to the first one.

use adventure_sheet_core::models::character::{Character, CharacterSpell};
use adventure_sheet_core::models::compendium::Spell;
use adventure_sheet_core::models::rules::format_modifier;
use adventure_sheet_core::sheet::actions_view::{
    ActionRow, ActionsSubTab, AttackRow, FeatureRow, SpellRef,
};
use adventure_sheet_core::sheet::creature_size::pounds;
use adventure_sheet_core::sheet::details::{item_description, spell_description};
use adventure_sheet_core::sheet::dice::RollRequest;
use adventure_sheet_core::sheet::training::SourcedRows;
use adventure_sheet_core::utils::clean_entry_to_lines;
use adventure_sheet_core::utils::spell_info::{
    SpellCheck, short_casting_time, short_notes, short_range, spell_check, spell_effect,
};
use adventure_sheet_core::{ClassFeatureSection, Core};

// ── Actions ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Actions {
    pub groups: Vec<ActionGroup>,
    /// Everything with a counter, also what the groups leave out.
    pub limited: Vec<Rollable<FeatureRow>>,
}

/// A row with the roll it stands for, if it has dice.
#[derive(Debug, Clone, PartialEq)]
pub struct Rollable<T> {
    pub row: T,
    pub roll: Option<RollRequest>,
}

/// A spell among the actions, with its entry on the spell page if it has one.
pub type ListedSpell = (SpellRef, Option<SpellKey>);

/// What can be done with one kind of action.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionGroup {
    pub kind: ActionsSubTab,
    pub title: String,
    pub attacks: Vec<Rollable<AttackRow>>,
    /// The standard actions with their rules.
    pub basic: Vec<(&'static str, String)>,
    pub spells: Vec<(&'static str, Vec<ListedSpell>)>,
    pub features: Vec<Rollable<FeatureRow>>,
}

pub(super) fn actions(core: &Core) -> Actions {
    let feature = |row: FeatureRow| Rollable {
        roll: core.feature_roll(&row),
        row,
    };
    let kinds = [
        ActionsSubTab::Action,
        ActionsSubTab::BonusAction,
        ActionsSubTab::Reaction,
        ActionsSubTab::Other,
    ];
    let groups = kinds
        .into_iter()
        .map(|kind| {
            let mut group = ActionGroup {
                kind,
                title: String::new(),
                attacks: Vec::new(),
                basic: Vec::new(),
                spells: Vec::new(),
                features: Vec::new(),
            };
            for row in core.action_rows(kind) {
                match row {
                    ActionRow::Group(title) => group.title = title.to_lowercase(),
                    ActionRow::AttackHeader => {}
                    ActionRow::Attack(row) => group.attacks.push(Rollable {
                        roll: core.attack_roll(&row).ok(),
                        row,
                    }),
                    ActionRow::Basic(names) => group.basic.extend(
                        names
                            .iter()
                            .map(|&name| (name, core.basic_action_text(name))),
                    ),
                    ActionRow::Spells { title, spells } => {
                        let known = spells.into_iter().map(|spell| {
                            let key = spell_key(core, &spell.name);
                            (spell, key)
                        });
                        group.spells.push((title, known.collect()));
                    }
                    ActionRow::Feature(row) => group.features.push(feature(row)),
                }
            }
            group
        })
        .collect();
    let limited = core
        .action_rows(ActionsSubTab::LimitedUse)
        .into_iter()
        .filter_map(|row| match row {
            ActionRow::Feature(row) => Some(feature(row)),
            _ => None,
        })
        .collect();
    Actions { groups, limited }
}

/// The entry of a spell the character knows.
fn spell_key(core: &Core, name: &str) -> Option<SpellKey> {
    let spell = core.all_spells.iter().find(|s| s.name == name)?;
    let entry = core.char_spells.iter().find(|e| e.spell_id == spell.id)?;
    Some(SpellKey {
        spell: spell.id,
        entry: entry.id,
    })
}

// ── Spells ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Spells {
    /// Modifier, attack, save DC and how many are prepared.
    pub stats: Vec<(&'static str, String)>,
    pub slots: Vec<Slots>,
    /// (ability, what casts with it)
    pub sources: Vec<(String, String)>,
    /// Sorted by level, 0 for cantrips.
    pub known: Vec<KnownSpell>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slots {
    pub level: usize,
    pub max: i32,
    pub used: i32,
    /// Warlock slots, which are counted apart.
    pub pact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Prepared {
    /// Cantrips need no preparing.
    Cantrip,
    Always,
    Yes,
    No,
}

/// Which entry of a spell. A spell known from two sources has two.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpellKey {
    pub spell: i32,
    pub entry: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KnownSpell {
    pub key: SpellKey,
    pub name: String,
    pub level: i32,
    pub prepared: Prepared,
    /// `None` when the spell needs no concentration.
    pub concentrating: Option<bool>,
    /// Casting time, range, duration and components.
    pub summary: String,
    pub source: String,
    /// "+8" or "DEX 16".
    pub hit_dc: Option<String>,
    pub effect: Option<String>,
    pub roll: Option<RollRequest>,
    pub text: String,
}

pub(super) fn spells(core: &Core) -> Option<Spells> {
    let mut slots: Vec<Slots> = (0..9)
        .map(|i| {
            let max = i32::from(core.spell_slots_max_for_slot(i));
            Slots {
                level: i + 1,
                max,
                used: i32::from(core.spell_slots_used[i]).min(max),
                pact: false,
            }
        })
        .filter(|slots| slots.max > 0)
        .collect();
    slots.extend(core.pact_magic().map(|pact| Slots {
        level: pact.slot_level.max(1) as usize,
        max: pact.max,
        used: pact.expended.clamp(0, pact.max.max(0)),
        pact: true,
    }));
    if slots.is_empty() && core.char_spells.is_empty() {
        return None;
    }
    let level = core.active_total_level.unwrap_or(1);
    let known = core
        .char_spells_filtered(None)
        .into_iter()
        .filter_map(|entry| {
            let spell = core.all_spells.iter().find(|s| s.id == entry.spell_id)?;
            Some(known_spell(core, entry, spell, level))
        })
        .collect();
    Some(Spells {
        stats: spell_stats(core),
        slots,
        sources: spell_sources(core),
        known,
    })
}

fn known_spell(core: &Core, entry: &CharacterSpell, spell: &Spell, level: i32) -> KnownSpell {
    let stats = core.spell_cast_stats(entry);
    KnownSpell {
        key: SpellKey {
            spell: spell.id,
            entry: entry.id,
        },
        name: spell.name.clone(),
        level: spell.level,
        prepared: if spell.level == 0 {
            Prepared::Cantrip
        } else if core.is_always_prepared(entry) {
            Prepared::Always
        } else if entry.is_prepared {
            Prepared::Yes
        } else {
            Prepared::No
        },
        concentrating: spell
            .concentration
            .unwrap_or(false)
            .then_some(core.concentrating_on == Some(spell.id)),
        summary: [
            short_casting_time(spell),
            short_range(spell),
            short_notes(spell),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · "),
        source: core.spell_source_label(entry),
        hit_dc: match (spell_check(spell), stats) {
            (Some(SpellCheck::Attack), Some((attack, _))) => Some(format_modifier(attack)),
            (Some(SpellCheck::Save(ability)), Some((_, dc))) => Some(format!("{ability} {dc}")),
            (Some(SpellCheck::Save(ability)), None) => Some(ability.to_string()),
            _ => None,
        },
        effect: spell_effect(spell, level).map(|effect| core.cantrip_bonus(spell, effect)),
        roll: core.spell_roll(entry).ok(),
        text: spell_description(spell),
    }
}

fn spell_stats(core: &Core) -> Vec<(&'static str, String)> {
    let classes = core.spellcasting_classes();
    if classes.is_empty() {
        return Vec::new();
    }
    // One value when every class agrees, else one per class: "+8 / +5".
    let join = |mut values: Vec<String>| {
        values.dedup();
        values.join(" / ")
    };
    let count = core.prepared_spell_count();
    vec![
        (
            "Modifier",
            join(classes.iter().map(|c| format_modifier(c.1)).collect()),
        ),
        (
            "Attack",
            join(classes.iter().map(|c| format_modifier(c.2)).collect()),
        ),
        (
            "Save DC",
            join(classes.iter().map(|c| c.3.to_string()).collect()),
        ),
        (
            "Prepared",
            match core.prepared_spell_limit() {
                Some(limit) => format!("{count}/{limit}"),
                None => count.to_string(),
            },
        ),
    ]
}

fn spell_sources(core: &Core) -> Vec<(String, String)> {
    let mut groups: Vec<(String, String)> = Vec::new();
    for (name, ability) in core.spellcasting_sources() {
        let ability = ability.map_or("Ability not set".into(), str::to_uppercase);
        match groups.iter_mut().find(|(known, _)| *known == ability) {
            Some((_, names)) => {
                names.push_str(", ");
                names.push_str(&name);
            }
            None => groups.push((ability, name)),
        }
    }
    groups
}

// ── Inventory ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Inventory {
    /// In the order of [`Core::adjust_currency`].
    pub coins: [(&'static str, i32); 5],
    pub carried: String,
    pub too_heavy: bool,
    pub items: Vec<OwnedItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnedItem {
    pub id: i32,
    pub name: String,
    pub quantity: i32,
    pub weight: Option<String>,
    pub equipped: bool,
    pub attuned: bool,
    pub needs_attunement: bool,
    pub text: String,
}

pub(super) fn inventory(core: &Core, c: &Character) -> Inventory {
    let carried = core.carried_weight();
    let limits = core.carry_limits();
    Inventory {
        coins: [
            ("PP", c.pp),
            ("GP", c.gp),
            ("EP", c.ep),
            ("SP", c.sp),
            ("CP", c.cp),
        ],
        carried: match &limits {
            Some(limits) => format!("{} / {} lb", pounds(carried), pounds(limits.carry)),
            None => format!("{} lb", pounds(carried)),
        },
        too_heavy: limits.is_some_and(|limits| carried > limits.carry),
        items: core
            .char_inventory
            .iter()
            .map(|owned| {
                let item = core.all_items.iter().find(|i| i.id == owned.item_id);
                OwnedItem {
                    id: owned.id,
                    name: core.item_name(owned.item_id),
                    quantity: owned.quantity,
                    weight: core
                        .item_weight(owned.item_id)
                        .map(|w| format!("{} lb", pounds(w * f64::from(owned.quantity)))),
                    equipped: owned.is_equipped,
                    attuned: owned.is_attuned,
                    needs_attunement: item.is_some_and(|i| i.requires_attune.unwrap_or(false)),
                    text: item.map(item_description).unwrap_or_default(),
                }
            })
            .collect(),
    }
}

// ── Features and traits ─────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct FeatureGroup {
    pub title: String,
    pub features: Vec<SheetFeature>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetFeature {
    pub name: String,
    /// Where or when it was gained, such as "Level 3".
    pub note: String,
    /// "8 temp HP" for a feature that gives a computed amount.
    pub temp_hp: Option<String>,
    pub text: String,
}

fn text_of<'a>(entries: impl IntoIterator<Item = &'a serde_json::Value>) -> String {
    entries
        .into_iter()
        .flat_map(clean_entry_to_lines)
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn features(core: &Core) -> Vec<FeatureGroup> {
    let feature = |name: String, note: String, text: String| SheetFeature {
        temp_hp: core.temp_hp_label(&text),
        name,
        note,
        text,
    };

    // Without sections there is one class, with its features in these lists.
    let one_class;
    let sections = if core.char_class_sections.is_empty() {
        one_class = [ClassFeatureSection {
            class_name: core.char_class_name.clone(),
            class_level: core.active_total_level.unwrap_or(1),
            subclass_name: core.char_subclass_name.clone(),
            features: core.char_class_features.clone(),
            subclass_features: core.char_subclass_features.clone(),
        }];
        &one_class[..]
    } else {
        &core.char_class_sections
    };
    let mut groups: Vec<FeatureGroup> = sections
        .iter()
        .map(|section| {
            let mut gained: Vec<(i32, SheetFeature)> = Vec::new();
            for f in &section.features {
                let text = text_of(f.entries.iter().flatten());
                let note = format!("Level {}", f.level);
                gained.push((f.level, feature(f.name.clone(), note, text)));
            }
            for f in &section.subclass_features {
                let text = text_of(f.entries.iter().flatten());
                let note = match section.subclass_name.as_str() {
                    "" => format!("Level {}", f.level),
                    subclass => format!("{subclass} · Level {}", f.level),
                };
                gained.push((f.level, feature(f.name.clone(), note, text)));
            }
            gained.sort_by_key(|(level, _)| *level);
            FeatureGroup {
                title: format!("{} {}", section.class_name, section.class_level),
                features: gained.into_iter().map(|(_, feature)| feature).collect(),
            }
        })
        .collect();

    let mut traits: Vec<SheetFeature> = Vec::new();
    if let Some(lineage) = &core.char_race_lineage {
        let level = core.active_total_level.unwrap_or(1);
        let mut lines: Vec<String> = Vec::new();
        if let Some(ability) = &lineage.spellcasting_ability {
            lines.push(format!("Spellcasting ability: {}", ability.to_uppercase()));
        }
        for at in [1, 3, 5] {
            if let Some(spell) = lineage.spell_at(at) {
                let locked = if level < i32::from(at) {
                    " (not yet)"
                } else {
                    ""
                };
                lines.push(format!("Level {at}: {spell}{locked}"));
            }
        }
        traits.push(feature(
            lineage.lineage_name.clone(),
            "Lineage".into(),
            lines.join("\n"),
        ));
    }
    traits.extend(
        core.char_race_traits
            .iter()
            .map(|(name, text)| feature(name.clone(), String::new(), text.clone())),
    );
    groups.push(FeatureGroup {
        title: match core.char_race_name.as_str() {
            "" => "Species".into(),
            species => format!("Species: {species}"),
        },
        features: traits,
    });

    groups.push(FeatureGroup {
        title: "Feats".into(),
        features: core
            .char_feats
            .iter()
            .map(|owned| {
                let source = match owned.source_type.as_str() {
                    "background" => "Background",
                    "race" | "species" => "Species",
                    "level" => "Level-up",
                    other => other,
                };
                let level = owned.gained_at_level.map(|level| format!("Level {level}"));
                let note = [Some(source.to_string()), level]
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let entries = core
                    .all_feats
                    .iter()
                    .find(|f| f.id == owned.feat_id)
                    .and_then(|f| f.entries.as_array());
                let text = text_of(entries.into_iter().flatten());
                feature(core.feat_name(owned.feat_id), note, text)
            })
            .collect(),
    });
    groups.retain(|group| !group.features.is_empty());
    groups
}

// ── Training and background ─────────────────────────────────────────────────

/// A titled part of a page that is only read.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    /// Labels with their values.
    pub rows: Vec<(String, String)>,
    pub text: Vec<String>,
}

impl Section {
    fn rows(title: &str, rows: Vec<(String, String)>) -> Self {
        Self {
            title: title.into(),
            rows,
            text: Vec::new(),
        }
    }

    fn text(title: &str, text: Vec<String>) -> Self {
        Self {
            title: title.into(),
            rows: Vec::new(),
            text,
        }
    }

    fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.text.is_empty()
    }
}

pub(super) fn training(core: &Core) -> Vec<Section> {
    let joined = |rows: SourcedRows| -> Vec<(String, String)> {
        rows.into_iter()
            .map(|(source, items)| (source, items.join(", ")))
            .collect()
    };
    let training = core.training();
    let mut tools = joined(training.tools);
    tools.extend(
        training
            .open_tool_choices
            .into_iter()
            .map(|(source, choice)| (source, format!("choose {choice}"))),
    );
    let mut sections = vec![
        Section::rows("Armor", joined(training.armor)),
        Section::rows("Weapons", joined(training.weapons)),
        Section::text("Weapon mastery", training.masteries),
        Section::rows("Tools", tools),
        Section::text("Languages", vec![training.languages.join(", ")]),
    ];
    for section in &mut sections {
        if section.is_empty() {
            section.text.push("None".into());
        }
    }
    sections
}

pub(super) fn background(core: &Core) -> Vec<Section> {
    let mut sections = Vec::new();
    if let Some(background) = core.background() {
        sections.push(Section::text(&background.name, background.description()));
        sections.push(Section::rows("Grants", core.background_grants(background)));
        for (title, lines) in background.features() {
            sections.push(Section::text(&title, lines));
        }
    }
    let traits = core
        .characteristics()
        .into_iter()
        .map(|(label, value)| (label.to_string(), value))
        .collect();
    sections.push(Section::rows("Characteristics", traits));
    sections.retain(|section| !section.is_empty());
    sections
}

#[cfg(test)]
mod tests {
    use super::*;
    use adventure_sheet_core::sheet::test_sheets;

    #[test]
    fn actions_are_grouped_by_kind() {
        let actions = actions(&test_sheets::biru());
        let names = |kind| -> Vec<String> {
            let group = actions.groups.iter().find(|g| g.kind == kind).unwrap();
            let attacks = group.attacks.iter().map(|a| a.row.name.clone());
            let spells = group.spells.iter().flat_map(|(_, spells)| spells);
            attacks
                .chain(spells.map(|(s, _)| s.name.clone()))
                .chain(group.features.iter().map(|f| f.row.name.clone()))
                .collect()
        };
        assert!(names(ActionsSubTab::Action).contains(&"Fireball".to_string()));
        assert!(names(ActionsSubTab::BonusAction).contains(&"Misty Step".to_string()));
        assert!(names(ActionsSubTab::Reaction).contains(&"Perfect Plan".to_string()));
        assert!(actions.limited.iter().all(|f| f.row.uses.is_some()));
        let dash = &actions.groups[0].basic[1];
        assert_eq!((dash.0, &*dash.1), ("Dash", "Dash rules from XPHB"));
    }

    #[test]
    fn spells_come_with_their_numbers() {
        let spells = spells(&test_sheets::wizard()).unwrap();
        let spell = |name| spells.known.iter().find(|s| s.name == name).unwrap();
        assert_eq!(spell("Fireball").hit_dc.as_deref(), Some("DEX 16"));
        assert_eq!(spell("Fireball").prepared, Prepared::Yes);
        assert_eq!(spell("Fire Bolt").hit_dc.as_deref(), Some("+8"));
        assert_eq!(spell("Fire Bolt").prepared, Prepared::Cantrip);
        assert_eq!(spell("Detect Magic").prepared, Prepared::No);
        assert_eq!(spell("Detect Magic").concentrating, Some(false));
        assert_eq!(spells.known[0].level, 0);
        let roll = |name| {
            spell(name)
                .roll
                .as_ref()
                .map(|r| (r.title.as_str(), r.label()))
        };
        assert_eq!(
            roll("Fireball"),
            Some(("Fireball damage", "8d6 fire".into()))
        );
        assert_eq!(
            roll("Fire Bolt"),
            Some(("Fire Bolt attack", "1d20+8".into()))
        );
        assert_eq!(roll("Detect Magic"), None);
    }

    #[test]
    fn a_character_without_spells_has_no_spell_page() {
        let mut core = test_sheets::wizard();
        core.char_spells.clear();
        core.char_class_name = "Fighter".into();
        core.char_caster_progression.clear();
        assert_eq!(spells(&core), None);
    }

    #[test]
    fn features_are_listed_per_source() {
        let groups = features(&test_sheets::biru());
        let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, ["Wizard 5", "Tactician 3", "Species", "Feats"]);
        assert_eq!(groups[3].features[0].name, "Magic Initiate");
        assert!(!groups[0].features[1].text.contains("{@"));
    }
}
