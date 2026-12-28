//! The character's looks and story, which are lines of the notes.

/// Labels the character builder and importer write into the notes, and a few
/// that only have a place on the printed sheet.
const CHARACTERISTICS: [&str; 20] = [
    "Alignment",
    "Pronouns",
    "Gender",
    "Age",
    "Height",
    "Weight",
    "Eyes",
    "Skin",
    "Hair",
    "Size",
    "Faith",
    "Appearance",
    "Personality",
    "Personality Traits",
    "Ideal",
    "Bond",
    "Flaw",
    "Backstory",
    "Allies",
    "Player",
];

/// The label and the value of a `Label: value` line.
fn characteristic(line: &str) -> Option<(&'static str, &str)> {
    let (label, value) = line.split_once(':')?;
    let label = label.trim().trim_end_matches('s');
    let known = CHARACTERISTICS
        .iter()
        .find(|known| known.trim_end_matches('s').eq_ignore_ascii_case(label))?;
    let value = value.trim();
    (!value.is_empty()).then_some((*known, value))
}

/// `Label: value` lines in the notes, in the order they were written.
pub fn characteristics(notes: &str) -> Vec<(&'static str, &str)> {
    notes.lines().filter_map(characteristic).collect()
}

/// The notes without those lines.
pub fn other_notes(notes: &str) -> String {
    let lines: Vec<&str> = notes
        .lines()
        .filter(|line| characteristic(line).is_none())
        .collect();
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characteristics_come_from_labelled_note_lines() {
        let notes = "[SKILLS:arcana]\nAlignment: Neutral Good\nBonds: My library: all of it\nFlaw:\nSession 3: met a dragon";
        assert_eq!(
            characteristics(notes),
            [
                ("Alignment", "Neutral Good"),
                ("Bond", "My library: all of it")
            ]
        );
        assert_eq!(
            other_notes(notes),
            "[SKILLS:arcana]\nFlaw:\nSession 3: met a dragon"
        );
    }
}
