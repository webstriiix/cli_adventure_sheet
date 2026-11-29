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
        "LD" => {
            "Fires once per action, Bonus Action or Reaction, even if you have more attacks."
        }
        "R" => {
            "Your reach is 5 ft. longer with this weapon, including for Opportunity Attacks."
        }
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
