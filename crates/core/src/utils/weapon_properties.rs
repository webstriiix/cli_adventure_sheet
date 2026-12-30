use crate::models::compendium::Item;

/// Parse weapon property code from backend format (e.g., "H|XPHB" -> "H")
pub fn parse_property_code(prop: &str) -> &str {
    prop.split('|').next().unwrap_or("")
}

/// Get human-readable property name
pub fn property_name(code: &str) -> String {
    match code.to_uppercase().as_str() {
        "A" => "Ammunition".to_string(),
        "F" => "Finesse".to_string(),
        "H" => "Heavy".to_string(),
        "L" => "Light".to_string(),
        "LD" => "Loading".to_string(),
        "R" => "Reach".to_string(),
        "RLD" => "Reload".to_string(),
        "T" => "Thrown".to_string(),
        "V" => "Versatile".to_string(),
        "2H" => "Two-Handed".to_string(),
        _ => code.to_string(),
    }
}

/// Get full property description
pub fn property_description(code: &str) -> &'static str {
    match code.to_uppercase().as_str() {
        "A" => {
            "Needs ammunition: each ranged attack uses one piece, and drawing it is part of the attack. One-handed weapons need a free hand to load. A minute of searching after a fight recovers half of what you used."
        }
        "F" => {
            "Choose Strength or Dexterity for the attack. The same modifier applies to the attack roll and the damage roll."
        }
        "H" => {
            "Attack rolls have Disadvantage below a score of 13: Strength for Melee weapons, Dexterity for Ranged weapons."
        }
        "L" => {
            "Attacking with it in the Attack action allows one extra attack as a Bonus Action with a different Light weapon. That attack's damage leaves out your ability modifier unless it is negative."
        }
        "LD" => "Fires once per action, Bonus Action or Reaction, even if you have more attacks.",
        "R" => "Your reach is 5 ft. longer with this weapon, including for Opportunity Attacks.",
        "RLD" => {
            "Fires the number of shots shown in the property, then must be reloaded before it fires again."
        }
        "T" => {
            "Can be thrown for a ranged attack. A Melee weapon keeps the ability modifier it uses in melee."
        }
        "V" => {
            "Works in one hand or two. The damage in parentheses is for melee attacks made with two hands."
        }
        "2H" => "Attacking with it takes both hands.",
        _ => "No description available.",
    }
}

/// Get all property descriptions for a weapon as formatted lines
pub fn format_all_properties(properties: &[String]) -> Vec<String> {
    let mut lines = Vec::new();

    for prop in properties {
        let code = parse_property_code(prop);
        let name = property_name(code);
        let desc = property_description(code);

        lines.push(format!("{}.", name));
        lines.push(format!("  {}", desc));
        lines.push(String::new());
    }

    lines
}

/// Damage die of a Versatile weapon held in two hands: `dmg2` from the server
/// when it sent one, otherwise the `dmg1` die one size larger. `None` when the
/// weapon is not Versatile or its dice have another shape.
pub fn two_handed_die(item: &Item) -> Option<&str> {
    const LARGER: &[(&str, &str)] = &[
        ("1d4", "1d6"),
        ("1d6", "1d8"),
        ("1d8", "1d10"),
        ("1d10", "1d12"),
    ];
    let versatile = item
        .properties
        .iter()
        .flatten()
        .any(|p| parse_property_code(p) == "V");
    if !versatile {
        return None;
    }
    let damage = item.damage.as_ref()?;
    if let Some(dmg2) = damage.get("dmg2").and_then(|v| v.as_str()) {
        let valid = matches!(dmg2, "1d4" | "1d6" | "1d8" | "1d10" | "1d12");
        return valid.then_some(dmg2);
    }
    let dmg1 = damage
        .get("dmg1")
        .and_then(|v| v.as_str())
        .or_else(|| damage.as_str())?;
    LARGER
        .iter()
        .find(|(one, _)| *one == dmg1)
        .map(|(_, two)| *two)
}

/// Damage of a weapon with the ability modifier applied, e.g. "1d6+3 Piercing".
/// The damage die is replaced when `die` is given.
pub fn weapon_damage_with_die(item: &Item, die: Option<&str>, ability_mod: i32) -> String {
    let damage = item.damage.as_ref();
    let dice = die
        .or_else(|| damage.and_then(|d| d.get("dmg1").and_then(|v| v.as_str()).or(d.as_str())))
        .unwrap_or("--");
    let kind = match damage
        .and_then(|d| d.get("dmgType"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
    {
        "B" => " Bludgeoning",
        "P" => " Piercing",
        "S" => " Slashing",
        "R" => " Radiant",
        "N" => " Necrotic",
        "F" => " Fire",
        "C" => " Cold",
        "L" => " Lightning",
        "O" => " Force",
        _ => "",
    };
    match ability_mod {
        _ if dice == "--" => dice.to_string(),
        0 => format!("{dice}{kind}"),
        m => format!("{dice}{m:+}{kind}"),
    }
}

/// Reach or normal/long range of a weapon. The API does not send ranges, so
/// they come from the 2024 weapon table, matched on the base weapon's name to
/// cover variants such as "+1 Longbow".
pub fn weapon_range(item: &Item) -> String {
    const RANGES: &[(&str, &str)] = &[
        ("hand crossbow", "30/120"),
        ("heavy crossbow", "100/400"),
        ("light crossbow", "80/320"),
        ("crossbow", "80/320"),
        ("light hammer", "20/60"),
        ("handaxe", "20/60"),
        ("blowgun", "25/100"),
        ("longbow", "150/600"),
        ("shortbow", "80/320"),
        ("javelin", "30/120"),
        ("trident", "20/60"),
        ("musket", "40/120"),
        ("dagger", "20/60"),
        ("pistol", "30/90"),
        ("sling", "30/120"),
        ("spear", "20/60"),
        ("dart", "20/60"),
    ];
    let has = |wanted: &str| {
        item.properties
            .iter()
            .flatten()
            .any(|p| parse_property_code(p).eq_ignore_ascii_case(wanted))
    };
    let name = item.name.to_lowercase();
    let ranged = parse_property_code(item.item_type.as_deref().unwrap_or("")) == "R";
    let distance = (ranged || has("T"))
        .then(|| RANGES.iter().find(|(weapon, _)| name.contains(weapon)))
        .flatten()
        .map(|(_, range)| *range);
    let reach = if has("R") { "10" } else { "5" };
    match (ranged, distance) {
        (true, Some(range)) => format!("{range} ft."),
        (true, None) => "Ranged".into(),
        (false, Some(range)) => format!("{reach} ft. ({range})"),
        (false, None) => format!("{reach} ft."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn weapon(dmg1: &str, dmg2: Option<&str>, properties: &[&str]) -> Item {
        let mut damage = json!({"dmg1": dmg1, "dmgType": "S"});
        if let Some(dmg2) = dmg2 {
            damage["dmg2"] = json!(dmg2);
        }
        serde_json::from_value(json!({
            "id": 1,
            "name": "Test Weapon",
            "source_id": 1,
            "type": "M|XPHB",
            "damage": damage,
            "properties": properties,
        }))
        .unwrap()
    }

    #[test]
    fn versatile_die_without_dmg2_goes_up_one_size() {
        for (dmg1, expected) in [
            ("1d4", "1d6"),
            ("1d6", "1d8"),
            ("1d8", "1d10"),
            ("1d10", "1d12"),
        ] {
            let item = weapon(dmg1, None, &["V|XPHB"]);
            assert_eq!(two_handed_die(&item), Some(expected), "{dmg1}");
        }
        let item = weapon("1d12", None, &["V|XPHB"]);
        assert_eq!(two_handed_die(&item), None);
    }

    #[test]
    fn versatile_die_prefers_the_servers_dmg2() {
        let item = weapon("1d8", Some("1d10"), &["V|XPHB"]);
        assert_eq!(two_handed_die(&item), Some("1d10"));
    }

    #[test]
    fn other_dice_shapes_have_no_two_handed_choice() {
        for (dmg1, dmg2) in [("2d6", None), ("1d8+1", None), ("1d8", Some("2d6"))] {
            let item = weapon(dmg1, dmg2, &["V|XPHB"]);
            assert_eq!(two_handed_die(&item), None, "{dmg1} {dmg2:?}");
        }
    }

    #[test]
    fn a_weapon_without_versatile_has_no_two_handed_choice() {
        let item = weapon("1d8", Some("1d10"), &["F|XPHB"]);
        assert_eq!(two_handed_die(&item), None);
    }
}
