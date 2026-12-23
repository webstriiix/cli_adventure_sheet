//! The full text of a spell or an item.

/// Everything the compendium says about a spell.
pub fn spell_description(spell: &crate::models::compendium::Spell) -> String {
    // Build description from spell data
    let mut parts: Vec<String> = Vec::new();

    // Spell metadata
    let level_str = if spell.level == 0 {
        "Cantrip".to_string()
    } else {
        format!("Level {}", spell.level)
    };
    let school = match spell.school.as_str() {
        "A" => "Abjuration",
        "C" => "Conjuration",
        "D" => "Divination",
        "E" => "Enchantment",
        "V" => "Evocation",
        "I" => "Illusion",
        "N" => "Necromancy",
        "T" => "Transmutation",
        _ => &spell.school,
    };
    parts.push(format!("{} — {}", level_str, school));

    // Casting time
    if let Some(ct) = &spell.casting_time {
        let ct_str: Vec<String> = ct
            .iter()
            .map(|v| {
                let num = v.get("number").and_then(|n| n.as_i64()).unwrap_or(1);
                let unit = v.get("unit").and_then(|u| u.as_str()).unwrap_or("action");
                format!("{} {}", num, unit)
            })
            .collect();
        if !ct_str.is_empty() {
            parts.push(format!("Casting Time: {}", ct_str.join(", ")));
        }
    }

    // Range
    if let Some(range) = &spell.range {
        let range_str = if let Some(dist) = range.get("distance") {
            let amount = dist.get("amount").and_then(|a| a.as_i64());
            let rtype = dist.get("type").and_then(|t| t.as_str()).unwrap_or("");
            match amount {
                Some(a) => format!("{} {}", a, rtype),
                None => rtype.to_string(),
            }
        } else {
            range
                .get("type")
                .and_then(|t| t.as_str())
                .unwrap_or("Self")
                .to_string()
        };
        parts.push(format!("Range: {}", range_str));
    } else {
        parts.push("Range: Self".to_string());
    }

    // Components
    if let Some(comp) = &spell.components {
        let mut comp_parts: Vec<String> = Vec::new();
        if comp.get("v").and_then(|v| v.as_bool()).unwrap_or(false) {
            comp_parts.push("V".to_string());
        }
        if comp.get("s").and_then(|v| v.as_bool()).unwrap_or(false) {
            comp_parts.push("S".to_string());
        }
        if let Some(m) = comp.get("m") {
            if let Some(s) = m.as_str() {
                comp_parts.push(format!("M ({})", s));
            } else if m.as_bool().unwrap_or(false) {
                comp_parts.push("M".to_string());
            }
        }
        if !comp_parts.is_empty() {
            parts.push(format!("Components: {}", comp_parts.join(", ")));
        }
    }

    // Duration
    if let Some(dur) = &spell.duration {
        let dur_str: Vec<String> = dur
            .iter()
            .map(|v| {
                let dtype = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match dtype {
                    "instant" => "Instantaneous".to_string(),
                    "timed" => {
                        let amount = v
                            .get("duration")
                            .and_then(|d| d.get("amount"))
                            .and_then(|a| a.as_i64())
                            .unwrap_or(0);
                        let unit = v
                            .get("duration")
                            .and_then(|d| d.get("type"))
                            .and_then(|t| t.as_str())
                            .unwrap_or("");
                        let conc = if v
                            .get("concentration")
                            .and_then(|c| c.as_bool())
                            .unwrap_or(false)
                        {
                            "Concentration, "
                        } else {
                            ""
                        };
                        format!("{}{} {}", conc, amount, unit)
                    }
                    "permanent" => "Until dispelled".to_string(),
                    "special" => "Special".to_string(),
                    _ => dtype.to_string(),
                }
            })
            .collect();
        if !dur_str.is_empty() {
            parts.push(format!("Duration: {}", dur_str.join(", ")));
        }
    }

    // Concentration / Ritual tags
    let mut tags: Vec<&str> = Vec::new();
    if spell.concentration.unwrap_or(false) {
        tags.push("Concentration");
    }
    if spell.ritual.unwrap_or(false) {
        tags.push("Ritual");
    }
    if !tags.is_empty() {
        parts.push(tags.join(", "));
    }

    parts.push(String::new()); // blank line before description

    // Entries (spell description)
    if let Some(entries) = &spell.entries {
        for entry in entries {
            match entry {
                serde_json::Value::String(s) => {
                    parts.push(crate::utils::clean_5etools_markup(s));
                }
                other => {
                    parts.extend(crate::utils::clean_entry_to_lines(other));
                }
            }
        }
    }

    // Higher level entries
    if let Some(higher) = &spell.entries_higher_lvl
        && let Some(arr) = higher.as_array()
    {
        for entry in arr {
            if let Some(entries_inner) = entry.get("entries").and_then(|e| e.as_array()) {
                parts.push(String::new());
                parts.push("At Higher Levels:".to_string());
                for e in entries_inner {
                    if let Some(s) = e.as_str() {
                        parts.push(crate::utils::clean_5etools_markup(s));
                    }
                }
            }
        }
    }

    parts.join("\n")
}

/// Everything the compendium says about an item.
pub fn item_description(item: &crate::models::compendium::Item) -> String {
    let mut parts = Vec::new();

    let itype = item.item_type.as_deref().unwrap_or("misc");
    let rarity = item.rarity.as_deref().unwrap_or("none");
    let magic_tag = if item.is_magic.unwrap_or(false) {
        " ✦ Magic"
    } else {
        ""
    };
    parts.push(format!(
        "Type: {}  |  Rarity: {}{}",
        itype, rarity, magic_tag
    ));

    let weight_str = item
        .weight
        .as_deref()
        .map(|w| format!("{}lb", w))
        .unwrap_or_else(|| "—".to_string());
    let value_str = match item.value_cp {
        Some(cp) if cp >= 100 => format!("{} gp", cp / 100),
        Some(cp) if cp >= 10 => format!("{} sp", cp / 10),
        Some(cp) => format!("{} cp", cp),
        None => "—".to_string(),
    };
    parts.push(format!("Weight: {}  |  Value: {}", weight_str, value_str));

    // Properties with full descriptions
    if let Some(props) = &item.properties
        && !props.is_empty()
    {
        parts.push(String::new());
        parts.push("Properties:".to_string());
        for prop in props {
            let code = crate::utils::weapon_properties::parse_property_code(prop);
            let name = crate::utils::weapon_properties::property_name(code);
            let desc = crate::utils::weapon_properties::property_description(code);
            parts.push(format!("{}. {}", name, desc));
        }
    }

    // Mastery with full descriptions
    let mut mastery_details = Vec::new();
    if let Some(masteries) = &item.mastery {
        for mastery in masteries {
            let code = crate::utils::weapon_properties::parse_property_code(mastery);
            let mut name = crate::utils::weapon_mastery::get_mastery_property(code);
            let mut desc = crate::utils::weapon_mastery::get_mastery_description(name);
            if name == "—" {
                let desc_direct = crate::utils::weapon_mastery::get_mastery_description(code);
                if desc_direct != "No description available." {
                    name = code;
                    desc = desc_direct;
                }
            }
            if name != "—" {
                mastery_details.push((name, desc));
            }
        }
    }
    if mastery_details.is_empty() {
        let itype_full = item.item_type.as_deref().unwrap_or("");
        let itype = itype_full.split('|').next().unwrap_or("");
        if itype == "M" || itype == "R" {
            let name = crate::utils::weapon_mastery::get_mastery_property(&item.name);
            let desc = crate::utils::weapon_mastery::get_mastery_description(name);
            if name != "—" {
                mastery_details.push((name, desc));
            }
        }
    }
    if !mastery_details.is_empty() {
        parts.push(String::new());
        parts.push("Mastery:".to_string());
        for (name, desc) in mastery_details {
            parts.push(format!("{}: {}", name, desc));
        }
    }

    if item.requires_attune.unwrap_or(false) {
        parts.push("⚠ Requires Attunement".to_string());
    }
    let needs_equip = matches!(itype, "HA" | "MA" | "LA" | "S" | "M" | "R" | "A" | "MNT");
    if needs_equip {
        parts.push("⚔ Must be equipped to use".to_string());
    }

    if let Some(entries) = &item.entries
        && let Some(arr) = entries.as_array()
    {
        for entry in arr {
            if let Some(s) = entry.as_str() {
                parts.push(s.to_string());
            }
        }
    }

    parts.join("\n")
}
