//! Starting equipment for the character builder.
//!
//! The class and the background each offer one or more choices ("A", "B",
//! "C"). This module reads the 5etools `starting_equipment` data into
//! [`EquipGroup`]s, keeps the picked option per group, and resolves the result
//! into items, gold and notes for the submission.

use crate::Core;
use crate::models::compendium::Item;
use crate::utils::clean_5etools_markup;

/// `grant_choices` key prefix of the item picks made in the Equipment step.
pub const EQUIP_PICK_PREFIX: &str = "equip:";
/// `grant_choices` key of a tool proficiency the background lets you choose.
pub const BG_TOOL_KEY: &str = "tool:background";
/// Group index of the 2014 "take gold instead" choice.
const GOLD_GROUP: &str = "class:gold";

#[derive(Debug, Clone, PartialEq)]
pub enum EquipEntry {
    Item {
        name: String,
        source: String,
        qty: i32,
    },
    /// Money, in copper pieces.
    Money(i32),
    /// An item the player picks from a kind, such as any gaming set.
    Pick {
        key: String,
        label: String,
        kinds: Vec<String>,
        qty: i32,
    },
    /// Something without an item in the compendium, kept as a note.
    Special { text: String, qty: i32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct EquipOption {
    pub label: String,
    pub entries: Vec<EquipEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EquipGroup {
    /// Stable id, e.g. `class:0`.
    pub key: String,
    /// Class or background name.
    pub owner: String,
    /// Always at least one. A single option is granted without a choice.
    pub options: Vec<EquipOption>,
}

/// What the chosen equipment adds to the character.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EquipResult {
    /// (item id, quantity)
    pub items: Vec<(i32, i32)>,
    pub copper: i32,
    /// Things to write in the notes.
    pub notes: Vec<String>,
}

// ── Parsing ───────────────────────────────────────────────────────────────────

/// Groups for one `starting_equipment` value: a class object with
/// `defaultData`, or a background array.
pub fn parse_groups(prefix: &str, owner: &str, eq: &serde_json::Value) -> Vec<EquipGroup> {
    let choices = eq
        .get("defaultData")
        .and_then(|v| v.as_array())
        .or_else(|| eq.as_array());
    let Some(choices) = choices else {
        return parse_text_groups(prefix, owner, eq);
    };
    choices
        .iter()
        .enumerate()
        .filter_map(|(i, choice)| {
            let key = format!("{prefix}:{i}");
            let mut options: Vec<EquipOption> = choice
                .as_object()?
                .iter()
                .filter_map(|(label, entries)| {
                    let label = label.to_uppercase();
                    let entries = entries.as_array()?;
                    Some(EquipOption {
                        entries: entries
                            .iter()
                            .enumerate()
                            .flat_map(|(n, e)| parse_entry(e, &format!("{key}:{label}:{n}")))
                            .collect(),
                        label,
                    })
                })
                .collect();
            options.sort_by(|a, b| a.label.cmp(&b.label));
            (!options.is_empty()).then(|| EquipGroup {
                key,
                owner: owner.to_string(),
                options,
            })
        })
        .collect()
}

fn parse_entry(e: &serde_json::Value, path: &str) -> Vec<EquipEntry> {
    let qty = e.get("quantity").and_then(|v| v.as_i64()).unwrap_or(1) as i32;
    let mut out = Vec::new();
    let item = e
        .as_str()
        .or_else(|| e.get("item").and_then(|v| v.as_str()));
    if let Some(raw) = item {
        let mut parts = raw.split('|');
        let name = parts.next().unwrap_or(raw).trim().to_string();
        let source = parts.next().unwrap_or("").trim().to_string();
        out.push(match name.to_lowercase().as_str() {
            // The compendium has no plain "holy symbol": it is a kind of focus.
            "holy symbol" => pick(path, vec!["focusSpellcastingHoly".into()], qty),
            "druidic focus" => pick(path, vec!["focusSpellcastingDruidic".into()], qty),
            "arcane focus" => pick(path, vec!["focusSpellcastingArcane".into()], qty),
            _ => EquipEntry::Item { name, source, qty },
        });
    } else if let Some(kind) = e.get("equipmentType").and_then(|v| v.as_str()) {
        out.push(pick(path, vec![kind.to_string()], qty));
    } else if let Some(kinds) = e.get("equipmentTypes").and_then(|v| v.as_array()) {
        let kinds = kinds
            .iter()
            .filter_map(|k| k.as_str().map(str::to_string))
            .collect();
        out.push(pick(path, kinds, qty));
    } else if let Some(text) = e.get("special").and_then(|v| v.as_str()) {
        out.push(EquipEntry::Special {
            text: text.to_string(),
            qty,
        });
    }
    for key in ["value", "containsValue"] {
        if let Some(cp) = e.get(key).and_then(|v| v.as_i64()) {
            out.push(EquipEntry::Money(cp as i32));
        }
    }
    out
}

fn pick(path: &str, kinds: Vec<String>, qty: i32) -> EquipEntry {
    let label = kinds
        .iter()
        .map(|k| kind_label(k))
        .collect::<Vec<_>>()
        .join(" or ");
    EquipEntry::Pick {
        key: format!("{EQUIP_PICK_PREFIX}{path}"),
        label,
        kinds,
        qty,
    }
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "toolArtisan" => "Artisan's Tools",
        "instrumentMusical" => "Musical Instrument",
        "setGaming" => "Gaming Set",
        "focusSpellcastingArcane" => "Arcane Focus",
        "focusSpellcastingDruidic" => "Druidic Focus",
        "focusSpellcastingHoly" => "Holy Symbol",
        "weaponMartial" => "Martial Weapon",
        "weaponMartialMelee" => "Martial Melee Weapon",
        "weaponSimple" => "Simple Weapon",
        "weaponSimpleMelee" => "Simple Melee Weapon",
        _ => "Item",
    }
}

/// Homebrew classes such as the Tactician describe their equipment only in
/// words: "(a) a longsword or (b) a rapier".
fn parse_text_groups(prefix: &str, owner: &str, eq: &serde_json::Value) -> Vec<EquipGroup> {
    let lines = eq.get("default").and_then(|v| v.as_array());
    lines
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .enumerate()
        .map(|(i, line)| {
            let key = format!("{prefix}:{i}");
            let line = clean_5etools_markup(line);
            let mut options: Vec<EquipOption> = Vec::new();
            let mut rest = line.as_str();
            for letter in ['a', 'b', 'c', 'd'] {
                let Some(start) = rest.find(&format!("({letter})")) else {
                    break;
                };
                let body = &rest[start + 3..];
                let next = char::from(letter as u8 + 1);
                let end = body.find(&format!("({next})")).unwrap_or(body.len());
                let label = letter.to_uppercase().to_string();
                options.push(EquipOption {
                    entries: text_entries(&body[..end], &format!("{key}:{label}")),
                    label,
                });
                rest = &body[end..];
            }
            if options.is_empty() {
                options.push(EquipOption {
                    label: "_".into(),
                    entries: text_entries(&line, &format!("{key}:_")),
                });
            }
            EquipGroup {
                key,
                owner: owner.to_string(),
                options,
            }
        })
        .collect()
}

fn text_entries(text: &str, path: &str) -> Vec<EquipEntry> {
    let text = text.trim().trim_end_matches(" or").trim_end_matches(", or");
    text.replace(", and ", ", ")
        .replace(" and ", ", ")
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .enumerate()
        .flat_map(|(n, part)| {
            let name = ["a ", "an ", "one ", "A ", "An "]
                .iter()
                .find_map(|article| part.strip_prefix(article))
                .unwrap_or(part);
            let item = |name: &str| EquipEntry::Item {
                name: name.to_string(),
                source: "XPHB".into(),
                qty: 1,
            };
            if let Some(ammo) = name.strip_prefix("quiver of 20 ") {
                return vec![item("quiver"), item(&format!("{ammo} (20)"))];
            }
            if name.starts_with("set of tools") {
                return vec![pick(&format!("{path}:{n}"), vec!["toolArtisan".into()], 1)];
            }
            vec![item(name)]
        })
        .collect()
}

/// Gold taken instead of the class equipment under the 2014 rules, in copper.
/// Dice such as "5d4 × 10" use their average.
fn gold_alternative(eq: &serde_json::Value) -> Option<i32> {
    let text = clean_5etools_markup(eq.get("goldAlternative")?.as_str()?);
    let numbers: Vec<i32> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect();
    let gp = match (text.contains('d') && numbers.len() >= 2, numbers.as_slice()) {
        (true, [dice, sides, rest @ ..]) => {
            dice * (sides + 1) * rest.first().copied().unwrap_or(1) / 2
        }
        (_, [gp, ..]) => *gp,
        _ => return None,
    };
    Some(gp * 100)
}

// ── Items ─────────────────────────────────────────────────────────────────────

const SIMPLE_MELEE: [&str; 10] = [
    "club",
    "dagger",
    "greatclub",
    "handaxe",
    "javelin",
    "light hammer",
    "mace",
    "quarterstaff",
    "sickle",
    "spear",
];
const SIMPLE_RANGED: [&str; 4] = ["dart", "light crossbow", "shortbow", "sling"];

/// Ordinary items of a kind, from the 2024 book when `xphb`, else the 2014 one.
pub fn items_of_kind(items: &[Item], kinds: &[String], xphb: bool) -> Vec<String> {
    let book = if xphb { "XPHB" } else { "PHB" };
    let mut names: Vec<String> = items
        .iter()
        .filter(|i| i.source_slug.eq_ignore_ascii_case(book) && i.is_magic != Some(true))
        .filter(|i| kinds.iter().any(|k| is_kind(i, k)))
        .map(|i| i.name.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

fn is_kind(item: &Item, kind: &str) -> bool {
    let name = item.name.to_lowercase();
    let code = item.item_type.as_deref().unwrap_or("");
    let code = code.split('|').next().unwrap_or("");
    let melee_simple = SIMPLE_MELEE.contains(&name.as_str());
    let simple = melee_simple || SIMPLE_RANGED.contains(&name.as_str());
    match kind {
        "toolArtisan" => code == "AT",
        "instrumentMusical" => code == "INS",
        "toolAny" => matches!(code, "AT" | "INS" | "GS" | "T"),
        "setGaming" => code == "GS",
        "focusSpellcastingArcane" => {
            matches!(name.as_str(), "crystal" | "orb" | "rod" | "staff" | "wand")
        }
        "focusSpellcastingDruidic" => matches!(
            name.as_str(),
            "sprig of mistletoe" | "totem" | "wooden staff" | "yew wand"
        ),
        "focusSpellcastingHoly" => matches!(name.as_str(), "amulet" | "emblem" | "reliquary"),
        "weaponMartial" => matches!(code, "M" | "R") && !simple,
        "weaponMartialMelee" => code == "M" && !simple,
        "weaponSimple" => simple,
        "weaponSimpleMelee" => melee_simple,
        _ => false,
    }
}

/// Find an item by name, from the wanted book when it has one.
fn find_item<'a>(items: &'a [Item], name: &str, source: &str) -> Option<&'a Item> {
    let named = || items.iter().filter(|i| i.name.eq_ignore_ascii_case(name));
    named()
        .find(|i| i.source_slug.eq_ignore_ascii_case(source))
        .or_else(|| named().find(|i| i.source_slug.eq_ignore_ascii_case("XPHB")))
        .or_else(|| named().next())
}

pub fn format_money(cp: i32) -> String {
    match (cp / 100, cp % 100) {
        (gp, 0) => format!("{gp} GP"),
        (0, cp) => format!("{cp} CP"),
        (gp, cp) => format!("{gp} GP {cp} CP"),
    }
}

// ── Builder state ─────────────────────────────────────────────────────────────

impl Core {
    /// Every equipment choice of the class and the background.
    pub fn equipment_groups(&self) -> Vec<EquipGroup> {
        let b = &self.builder;
        let mut groups = Vec::new();
        if let Some(class) = b
            .class_id
            .and_then(|id| self.classes.iter().find(|c| c.id == id))
        {
            let eq = &class.starting_equipment;
            let mut took_gold = false;
            if let Some(cp) = gold_alternative(eq) {
                groups.push(EquipGroup {
                    key: GOLD_GROUP.into(),
                    owner: class.name.clone(),
                    options: vec![
                        EquipOption {
                            label: "Equipment".into(),
                            entries: Vec::new(),
                        },
                        EquipOption {
                            label: "Gold".into(),
                            entries: vec![EquipEntry::Money(cp)],
                        },
                    ],
                });
                took_gold = b.equipment_picks.get(GOLD_GROUP) == Some(&1);
            }
            if !took_gold {
                groups.extend(parse_groups("class", &class.name, eq));
            }
        }
        if let Some(bg) = b
            .bg_id
            .and_then(|id| self.backgrounds.iter().find(|x| x.id == id))
            && let Some(eq) = &bg.starting_equipment
        {
            groups.extend(parse_groups("background", &bg.name, eq));
        }
        groups
    }

    /// The chosen option of a group (the first one until the player changes it).
    pub fn chosen_equipment<'g>(&self, group: &'g EquipGroup) -> &'g EquipOption {
        let idx = self
            .builder
            .equipment_picks
            .get(&group.key)
            .copied()
            .unwrap_or(0);
        &group.options[idx.min(group.options.len() - 1)]
    }

    pub(crate) fn uses_2024_rules(&self) -> bool {
        self.builder
            .bg_id
            .and_then(|id| self.backgrounds.iter().find(|b| b.id == id))
            .is_none_or(|b| !b.source_slug.eq_ignore_ascii_case("PHB"))
    }

    /// The kind of tool the background lets the player become proficient with.
    pub fn background_tool_kind(&self) -> Option<&'static str> {
        let bg = self
            .builder
            .bg_id
            .and_then(|id| self.backgrounds.iter().find(|b| b.id == id))?;
        bg.tool_proficiencies
            .iter()
            .flatten()
            .filter_map(|t| t.as_object())
            .flat_map(|t| t.keys())
            .find_map(|key| match key.as_str() {
                "anyArtisansTool" => Some("toolArtisan"),
                "anyMusicalInstrument" => Some("instrumentMusical"),
                "anyGamingSet" => Some("setGaming"),
                _ => None,
            })
    }

    /// Item picks that still apply: (key, label, kinds). The background tool
    /// proficiency comes last.
    pub fn equipment_item_picks(&self) -> Vec<(String, String, Vec<String>)> {
        let mut picks = Vec::new();
        if !self.builder.equipment_skipped {
            for group in &self.equipment_groups() {
                for entry in &self.chosen_equipment(group).entries {
                    if let EquipEntry::Pick {
                        key, label, kinds, ..
                    } = entry
                    {
                        picks.push((key.clone(), label.clone(), kinds.clone()));
                    }
                }
            }
        }
        if let Some(kind) = self.background_tool_kind() {
            picks.push((
                BG_TOOL_KEY.to_string(),
                format!("{} proficiency", kind_label(kind)),
                vec![kind.to_string()],
            ));
        }
        picks
    }

    pub fn equipment_pick(&self, key: &str) -> Option<&str> {
        self.builder
            .grant_choices
            .get(key)
            .and_then(|v| v.first())
            .map(String::as_str)
    }

    /// Open the list of items for one pick.
    pub fn open_equipment_picker(&mut self, key: &str, label: &str, kinds: &[String]) {
        let options = items_of_kind(&self.all_items, kinds, self.uses_2024_rules());
        if options.is_empty() {
            self.status_msg = format!("No {label} found in the compendium.");
            return;
        }
        self.builder.active_grant_picker = Some(crate::models::grant_picker::GrantPicker {
            grant_key: Some(key.to_string()),
            choice_type: "equipment".into(),
            title: label.to_string(),
            required_count: 1,
            options,
            selected: Vec::new(),
            cursor: 0,
            search: String::new(),
        });
    }

    /// The background gives the tool it teaches, so one pick answers both until
    /// the player chooses a different tool for the other.
    pub fn mirror_tool_pick(&mut self, key: &str) {
        let picks = self.equipment_item_picks();
        let is_background = |k: &str| k == BG_TOOL_KEY || k.starts_with("equip:background:");
        let Some((_, _, kinds)) = picks.iter().find(|(k, ..)| k == key) else {
            return;
        };
        let Some(value) = self.builder.grant_choices.get(key).cloned() else {
            return;
        };
        for (other, _, other_kinds) in &picks {
            if is_background(key) && is_background(other) && other_kinds == kinds {
                self.builder
                    .grant_choices
                    .entry(other.clone())
                    .or_insert_with(|| value.clone());
            }
        }
    }

    /// Forget item picks that no longer fit, e.g. after changing background.
    pub fn prune_equipment_picks(&mut self) {
        let xphb = self.uses_2024_rules();
        let wanted = self.equipment_item_picks();
        let items = &self.all_items;
        self.builder.grant_choices.retain(|key, picked| {
            if !key.starts_with(EQUIP_PICK_PREFIX) && key != BG_TOOL_KEY {
                return true;
            }
            wanted.iter().any(|(k, _, kinds)| {
                k == key
                    && items_of_kind(items, kinds, xphb)
                        .iter()
                        .any(|name| picked.first() == Some(name))
            })
        });
    }

    /// Items, money and notes of the current choices.
    pub fn resolve_equipment(&self) -> EquipResult {
        let mut out = EquipResult::default();
        if self.builder.equipment_skipped {
            return out;
        }
        let book = if self.uses_2024_rules() {
            "XPHB"
        } else {
            "PHB"
        };
        for group in &self.equipment_groups() {
            for entry in &self.chosen_equipment(group).entries {
                let (name, source, qty) = match entry {
                    EquipEntry::Money(cp) => {
                        out.copper += cp;
                        continue;
                    }
                    EquipEntry::Item { name, source, qty } => {
                        (name.as_str(), source.as_str(), *qty)
                    }
                    EquipEntry::Special { text, qty } => (text.as_str(), book, *qty),
                    EquipEntry::Pick { key, qty, .. } => match self.equipment_pick(key) {
                        Some(name) => (name, book, *qty),
                        None => continue,
                    },
                };
                match find_item(&self.all_items, name, source) {
                    Some(item) => match out.items.iter_mut().find(|(id, _)| *id == item.id) {
                        Some((_, have)) => *have += qty,
                        None => out.items.push((item.id, qty)),
                    },
                    None if qty > 1 => out.notes.push(format!("{qty}x {name}")),
                    None => out.notes.push(name.to_string()),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn class_package_keeps_gold_spellbook_and_every_option() {
        let eq = json!({ "defaultData": [{
            "A": [{ "item": "dagger|xphb", "quantity": 2 }, { "special": "Spellbook" }, { "value": 500 }],
            "B": [{ "item": "robe|xphb" }],
            "C": [{ "value": 15500 }],
        }] });
        let groups = parse_groups("class", "Wizard", &eq);
        assert_eq!(groups.len(), 1);
        let labels: Vec<&str> = groups[0].options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, ["A", "B", "C"]);
        assert_eq!(
            groups[0].options[0].entries,
            [
                EquipEntry::Item {
                    name: "dagger".into(),
                    source: "xphb".into(),
                    qty: 2
                },
                EquipEntry::Special {
                    text: "Spellbook".into(),
                    qty: 1
                },
                EquipEntry::Money(500),
            ]
        );
        assert_eq!(groups[0].options[2].entries, [EquipEntry::Money(15500)]);
    }

    #[test]
    fn background_array_and_picks() {
        let eq = json!([
            { "_": [{ "equipmentType": "setGaming" }, { "containsValue": 1500, "item": "pouch|phb" }] },
            { "a": ["book|phb"], "b": [{ "special": "prayer wheel" }] },
        ]);
        let groups = parse_groups("background", "Test", &eq);
        assert_eq!(groups.len(), 2);
        let first = &groups[0].options[0].entries;
        assert!(matches!(&first[0], EquipEntry::Pick { key, label, .. }
            if key == "equip:background:0:_:0" && label == "Gaming Set"));
        assert_eq!(first[2], EquipEntry::Money(1500));
        assert_eq!(groups[1].options.len(), 2);
    }

    #[test]
    fn homebrew_text_equipment_is_split_into_options() {
        let eq = json!({ "default": [
            "(a) a longsword or (b) a rapier",
            "(a) a hand crossbow, a quiver of 20 bolts or (b) shortbow and quiver of 20 arrows",
            "(a) an explorer's pack, (b) a priest's pack, or (c) a scholar's pack",
            "Leather armor, one dagger, and one set of tools you know how to use",
        ], "goldAlternative": "100 GP" });
        let groups = parse_groups("class", "Tactician", &eq);
        let names = |g: usize, o: usize| -> Vec<String> {
            groups[g].options[o]
                .entries
                .iter()
                .map(|e| match e {
                    EquipEntry::Item { name, .. } => name.clone(),
                    EquipEntry::Pick { label, .. } => format!("<{label}>"),
                    other => format!("{other:?}"),
                })
                .collect()
        };
        assert_eq!(names(0, 0), ["longsword"]);
        assert_eq!(names(0, 1), ["rapier"]);
        assert_eq!(names(1, 0), ["hand crossbow", "quiver", "bolts (20)"]);
        assert_eq!(names(1, 1), ["shortbow", "quiver", "arrows (20)"]);
        assert_eq!(names(2, 2), ["scholar's pack"]);
        assert_eq!(
            names(3, 0),
            ["Leather armor", "dagger", "<Artisan's Tools>"]
        );
        assert_eq!(gold_alternative(&eq), Some(10_000));
    }

    #[test]
    fn dice_gold_uses_the_average() {
        let gold = |text: &str| gold_alternative(&json!({ "goldAlternative": text }));
        assert_eq!(
            gold("{@dice 5d4 × 10|5d4 × 10|Starting Gold}"),
            Some(12_500)
        );
        assert_eq!(gold("{@dice 5d4|5d4|Starting Gold}"), Some(1200));
        assert_eq!(gold_alternative(&json!({})), None);
    }
}
