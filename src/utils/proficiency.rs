//! Readable names for the proficiency values in the compendium.

use serde_json::Value;

/// What a class, background or lineage grants: fixed proficiencies, and the
/// choices it leaves to the player ("any 1 tool").
#[derive(Debug, Default, PartialEq)]
pub struct Granted {
    pub fixed: Vec<String>,
    pub choices: Vec<String>,
}

/// "light" -> "Light Armor", "shield" -> "Shields".
pub fn armor_name(raw: &str) -> String {
    match plain(raw).to_lowercase().as_str() {
        "light" => "Light Armor".to_string(),
        "medium" => "Medium Armor".to_string(),
        "heavy" => "Heavy Armor".to_string(),
        "shield" | "shields" => "Shields".to_string(),
        other => title_case(other),
    }
}

/// "simple" -> "Simple Weapons", "hand crossbow|phb" -> "Hand Crossbow".
pub fn weapon_name(raw: &str) -> String {
    match plain(raw).to_lowercase().as_str() {
        "simple" => "Simple Weapons".to_string(),
        "martial" => "Martial Weapons".to_string(),
        other => title_case(other),
    }
}

/// Names in a list of strings and/or `{"proficiency": "martial"}` objects.
pub fn names_in(value: Option<&Value>, name: fn(&str) -> String) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().or_else(|| v.get("proficiency")?.as_str()))
        .map(name)
        .collect()
}

/// Tools, skills or languages in the shapes the compendium uses: plain
/// strings, `{"thieves' tools": true}`, `{"anyTool": 1}`, `{"any": 2}` and
/// `{"choose": {"from": [..], "count": 1}}`.
pub fn granted(entries: &[Value]) -> Granted {
    let mut out = Granted::default();
    for entry in entries {
        if let Some(text) = entry.as_str() {
            let text = plain(text);
            // Free text such as "any two tools of your choice".
            if text.to_lowercase().contains("choice") || text.to_lowercase().starts_with("any ") {
                out.choices.push(text);
            } else {
                out.fixed.push(title_case(&text));
            }
            continue;
        }
        for (key, value) in entry.as_object().into_iter().flatten() {
            if key == "choose" {
                let options: Vec<String> = value["from"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(any_label)
                    .collect();
                let count = value["count"].as_i64().unwrap_or(1);
                out.choices
                    .push(format!("{count} of {}", options.join(", ")));
            } else if let Some(count) = value.as_i64() {
                out.choices.push(format!("{count} × {}", any_label(key)));
            } else if value.as_bool() == Some(true) {
                out.fixed.push(any_label(key));
            }
        }
    }
    out
}

/// Readable form of a wildcard key, or the key itself in title case.
fn any_label(key: &str) -> String {
    match key {
        "any" => "any".to_string(),
        "anyStandard" => "any standard language".to_string(),
        "anyTool" => "any tool".to_string(),
        "anyArtisansTool" => "any artisan's tools".to_string(),
        "anyMusicalInstrument" => "any musical instrument".to_string(),
        "anyGamingSet" => "any gaming set".to_string(),
        other => title_case(&plain(other)),
    }
}

/// Text without 5e-tools tags or a trailing `|source`.
fn plain(raw: &str) -> String {
    let text = crate::utils::clean_5etools_markup(raw);
    text.split('|')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// "vehicles (land)" -> "Vehicles (Land)", "sleight of hand" -> "Sleight of Hand".
pub fn title_case(text: &str) -> String {
    text.split(' ')
        .enumerate()
        .map(|(i, word)| {
            if i > 0 && matches!(word, "of" | "and" | "or" | "the" | "from") {
                return word.to_string();
            }
            match word.char_indices().find(|(_, c)| c.is_alphanumeric()) {
                Some((at, c)) => {
                    let rest = &word[at + c.len_utf8()..];
                    format!("{}{}{rest}", &word[..at], c.to_uppercase())
                }
                None => word.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_lose_their_markup_and_source() {
        assert_eq!(weapon_name("{@item dagger|phb|daggers}"), "Daggers");
        assert_eq!(weapon_name("hand crossbow|phb"), "Hand Crossbow");
        assert_eq!(weapon_name("simple"), "Simple Weapons");
        assert_eq!(armor_name("shield"), "Shields");
        assert_eq!(title_case("vehicles (land)"), "Vehicles (Land)");
        assert_eq!(title_case("sleight of hand"), "Sleight of Hand");
    }

    #[test]
    fn choices_are_kept_apart_from_fixed_proficiencies() {
        let got = granted(&[
            json!({"calligrapher's supplies": true, "anyTool": 1}),
            json!({"choose": {"from": ["thieves' tools", "anyGamingSet"]}}),
            json!("any two tools of your choice"),
        ]);
        assert_eq!(got.fixed, ["Calligrapher's Supplies"]);
        assert_eq!(
            got.choices,
            [
                "1 × any tool",
                "1 of Thieves' Tools, any gaming set",
                "any two tools of your choice"
            ]
        );
    }
}
