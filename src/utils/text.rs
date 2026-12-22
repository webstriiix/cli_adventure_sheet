//! Unified 5e-tools text handling: tag stripping + recursive entry flattening.

/// Readable replacements for bare tags that carry no display text (`{@initiative}`).
fn bare_tag_label(tag: &str) -> &str {
    match tag {
        "initiative" => "initiative roll",
        "dice" => "roll",
        "hit" => "attack roll",
        "damage" => "damage roll",
        "d20" => "d20",
        other => other,
    }
}

/// Strip 5e-tools `{@tag content|source}` markup, keeping only readable text.
///
/// A tag body is `@tag rest-of-tag`, where the tag keyword ends at the first
/// space. The display text is derived from `rest-of-tag` as follows:
///
/// * `{@sense Darkvision|XPHB}`          -> `Darkvision`  (2 parts: text|source)
/// * `{@spell misty step|phb|teleport}`  -> `teleport`   (3+ parts: text|source|display)
/// * `{@creature Goblin}`                -> `Goblin`      (no source)
/// * `{@initiative}`                     -> `initiative roll` (no body at all)
///
/// Text outside of `{@...}` is passed through unchanged, so plain strings are
/// returned as-is.
pub fn clean_5etools_markup(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' && chars.peek() == Some(&'@') {
            // Consume everything up to the matching '}' (or end of input).
            let mut inner = String::new();
            for ch in chars.by_ref() {
                if ch == '}' {
                    break;
                }
                inner.push(ch);
            }

            // `inner` is "@tag rest" (the '@' is already consumed by peek).
            let without_at = inner.trim_start_matches('@');
            let Some(space_idx) = without_at.find(' ') else {
                // Bare tag such as `{@initiative}` — no display text.
                out.push_str(bare_tag_label(without_at.trim()));
                continue;
            };

            let body = without_at[space_idx + 1..].trim();
            if body.is_empty() {
                out.push_str(bare_tag_label(without_at[..space_idx].trim()));
                continue;
            }

            // 5e-tools allows `{@tag text|source|displayText}`. When a third
            // segment is present it is an explicit display override and wins;
            // otherwise the first segment is the text and the rest is metadata.
            // Two tags order their segments differently: `{@filter text|page|
            // criteria...}` and `{@dice roll|displayText|name}`.
            let mut segments = body.split('|').map(str::trim);
            let display = match (segments.next(), segments.next(), segments.next()) {
                (Some(first), _, _) if &without_at[..space_idx] == "filter" => first,
                (Some(first), Some(shown), _)
                    if matches!(&without_at[..space_idx], "dice" | "damage") =>
                {
                    if shown.is_empty() { first } else { shown }
                }
                (Some(_first), Some(_source), Some(third)) => third,
                (Some(first), None, _) => first,
                (Some(first), Some(_second), None) => first,
                (None, _, _) => body,
            };

            let display = display.trim();
            if !display.is_empty() {
                out.push_str(display);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Recursively flatten a 5e-tools JSON entry into readable text lines.
///
/// Handles plain strings, arrays, and the object entry types used by the data
/// dump: `entries`/`inset`/`inline`/`section`, `list`, `item`, `options`,
/// `table`, `quote`, `abilityDc`, `abilityAttackMod`, plus a generic fallback
/// that walks `entries` / `items` / `name` for unknown types.
pub fn clean_entry_to_lines(entry: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_entry_to_lines(entry, &mut out);
    out
}

fn collect_entry_to_lines(entry: &serde_json::Value, out: &mut Vec<String>) {
    match entry {
        serde_json::Value::String(s) => {
            let cleaned = clean_5etools_markup(s);
            if !cleaned.trim().is_empty() {
                out.push(cleaned);
            }
        }
        serde_json::Value::Array(arr) => {
            for e in arr {
                collect_entry_to_lines(e, out);
            }
        }
        serde_json::Value::Object(o) => {
            let entry_type = o.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match entry_type {
                "entries" | "inset" | "inlineBlock" | "inline" | "section" => {
                    if let Some(name) = o.get("name").and_then(|v| v.as_str()) {
                        out.push(format!("{}:", clean_5etools_markup(name)));
                    }
                    collect_from_key(o, "entries", out);
                }
                "list" => {
                    if let Some(items) = o.get("items").and_then(|v| v.as_array()) {
                        for item in items {
                            let mut sub = Vec::new();
                            collect_entry_to_lines(item, &mut sub);
                            for s in sub {
                                out.push(format!("• {}", s));
                            }
                        }
                    }
                }
                "item" => {
                    let name = o
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(clean_5etools_markup)
                        .unwrap_or_default();
                    if let Some(entry_val) = o.get("entry") {
                        let mut sub = Vec::new();
                        collect_entry_to_lines(entry_val, &mut sub);
                        if name.is_empty() {
                            out.extend(sub);
                        } else {
                            out.push(format!("{}: {}", name, sub.join(" ")));
                        }
                    } else if o.get("entries").and_then(|v| v.as_array()).is_some() {
                        if !name.is_empty() {
                            out.push(format!("{}:", name));
                        }
                        collect_from_key(o, "entries", out);
                    } else if !name.is_empty() {
                        out.push(name);
                    }
                }
                "options" => collect_from_key(o, "entries", out),
                "table" => {
                    if let Some(caption) = o.get("caption").and_then(|v| v.as_str()) {
                        out.push(format!("[{}]", clean_5etools_markup(caption)));
                    }
                    if let Some(rows) = o.get("rows").and_then(|v| v.as_array()) {
                        for row in rows {
                            if let Some(cells) = row.as_array() {
                                let cell_texts: Vec<String> = cells
                                    .iter()
                                    .map(|c| {
                                        let mut sub = Vec::new();
                                        collect_entry_to_lines(c, &mut sub);
                                        sub.join(" ")
                                    })
                                    .collect();
                                out.push(cell_texts.join("  |  "));
                            }
                        }
                    }
                }
                "quote" => {
                    if let Some(arr) = o.get("entries").and_then(|v| v.as_array()) {
                        for e in arr {
                            let mut sub = Vec::new();
                            collect_entry_to_lines(e, &mut sub);
                            for s in sub {
                                out.push(format!("\"{}\"", s));
                            }
                        }
                    }
                }
                "abilityDc" => {
                    out.push(format!(
                        "{} = 8 + proficiency bonus + {} modifier",
                        attr_formula_name(o, "Save DC"),
                        attr_names(o)
                    ));
                }
                "abilityAttackMod" => {
                    out.push(format!(
                        "{} = proficiency bonus + {} modifier",
                        attr_formula_name(o, "Attack modifier"),
                        attr_names(o)
                    ));
                }
                _ => {
                    // Generic fallback: walk whichever container this object has.
                    if o.get("entries").and_then(|v| v.as_array()).is_some() {
                        if let Some(name) = o.get("name").and_then(|v| v.as_str()) {
                            out.push(format!("{}:", clean_5etools_markup(name)));
                        }
                        collect_from_key(o, "entries", out);
                    } else if o.get("items").and_then(|v| v.as_array()).is_some() {
                        collect_from_key(o, "items", out);
                    } else if let Some(name) = o.get("name").and_then(|v| v.as_str()) {
                        out.push(format!("  - {}", clean_5etools_markup(name)));
                    }
                }
            }
        }
        _ => {}
    }
}

fn collect_from_key(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    out: &mut Vec<String>,
) {
    if let Some(arr) = obj.get(key).and_then(|v| v.as_array()) {
        for e in arr {
            collect_entry_to_lines(e, out);
        }
    }
}

fn attr_formula_name(obj: &serde_json::Map<String, serde_json::Value>, default: &str) -> String {
    obj.get("name")
        .and_then(|v| v.as_str())
        .map(clean_5etools_markup)
        .unwrap_or_else(|| default.to_string())
}

fn attr_names(obj: &serde_json::Map<String, serde_json::Value>) -> String {
    obj.get("attributes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.as_str().map(str::to_uppercase))
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_and_dice_tags_show_their_own_text() {
        assert_eq!(
            clean_5etools_markup("{@filter Prepared Spells|spells|level=!0|class=Wizard}"),
            "Prepared Spells"
        );
        assert_eq!(
            clean_5etools_markup("{@dice 5d4 × 10|5d4 × 10|Starting Gold}"),
            "5d4 × 10"
        );
        assert_eq!(clean_5etools_markup("{@damage 2d6}"), "2d6");
    }

    #[test]
    fn strips_sense_tag() {
        assert_eq!(
            clean_5etools_markup("{@sense Darkvision|XPHB}"),
            "Darkvision"
        );
    }

    #[test]
    fn strips_variantrule_tag() {
        assert_eq!(
            clean_5etools_markup("{@variantrule Long Rest|XPHB}"),
            "Long Rest"
        );
    }

    #[test]
    fn strips_condition_tag() {
        assert_eq!(clean_5etools_markup("{@condition Charmed|XPHB}"), "Charmed");
    }

    #[test]
    fn strips_skill_tag() {
        assert_eq!(clean_5etools_markup("{@skill Insight|XPHB}"), "Insight");
    }

    #[test]
    fn strips_spell_tag_with_source() {
        assert_eq!(clean_5etools_markup("{@spell Fire Bolt|XPHB}"), "Fire Bolt");
    }

    #[test]
    fn third_segment_overrides_display_text() {
        assert_eq!(
            clean_5etools_markup("{@spell misty step|phb|teleport}"),
            "teleport"
        );
    }

    #[test]
    fn strips_tag_without_source() {
        assert_eq!(clean_5etools_markup("{@creature Goblin}"), "Goblin");
    }

    #[test]
    fn strips_style_tags() {
        assert_eq!(clean_5etools_markup("{@b bold text}"), "bold text");
        assert_eq!(clean_5etools_markup("{@i italic text}"), "italic text");
    }

    #[test]
    fn strips_roll_tags() {
        assert_eq!(clean_5etools_markup("{@dice 1d20+2}"), "1d20+2");
        assert_eq!(clean_5etools_markup("{@damage 2d6}"), "2d6");
        assert_eq!(clean_5etools_markup("{@hit +5}"), "+5");
    }

    #[test]
    fn bare_tags_get_readable_labels() {
        assert_eq!(clean_5etools_markup("{@initiative}"), "initiative roll");
        assert_eq!(clean_5etools_markup("{@d20}"), "d20");
    }

    #[test]
    fn filter_tag_falls_back_to_body() {
        assert_eq!(clean_5etools_markup("{@filter foo|bar}"), "foo");
    }

    #[test]
    fn plain_text_is_unchanged() {
        let s = "You have Darkvision out to 60 feet.";
        assert_eq!(clean_5etools_markup(s), s);
    }

    #[test]
    fn multiple_tags_in_one_sentence() {
        assert_eq!(
            clean_5etools_markup(
                "Cast {@spell Fire Bolt|XPHB} with {@action ...} on a {@creature goblin}"
            ),
            "Cast Fire Bolt with ... on a goblin"
        );
    }

    #[test]
    fn entry_flattens_nested_sections_and_lists() {
        let json = serde_json::json!([
            {
                "type": "entries",
                "name": "{@spell Magic Missile|XPHB}",
                "entries": [
                    "You cast three darts.",
                    {
                        "type": "list",
                        "items": ["{@condition Blinded|XPHB}", "Always on."]
                    }
                ]
            }
        ]);
        let lines = clean_entry_to_lines(&json);
        assert_eq!(
            lines,
            vec![
                "Magic Missile:",
                "You cast three darts.",
                "• Blinded",
                "• Always on."
            ]
        );
    }

    #[test]
    fn entry_handles_table_rows() {
        let json = serde_json::json!({
            "type": "table",
            "caption": "Rolls",
            "rows": [["d6", "1-3"], ["{@hit +5}", "4-6"]]
        });
        assert_eq!(
            clean_entry_to_lines(&json),
            vec!["[Rolls]", "d6  |  1-3", "+5  |  4-6"]
        );
    }
}
