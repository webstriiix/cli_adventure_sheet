//! How many temporary hit points a feature gives, worked out from the formula in
//! its text.

use crate::Core;
use crate::models::rules;

impl Core {
    /// "8 temp HP" or "1d10+5 temp HP". `None` when the text grants none, or
    /// counts something that is not on the sheet, such as a die just rolled.
    pub fn temp_hp_label(&self, text: &str) -> Option<String> {
        let text = text.to_lowercase();
        let (_, amount) = text.split_once("temporary hit points equal to ")?;
        let sentence = amount.split(['.', ',', ';', '\n']).next()?;
        let sentence = sentence.split(" if ").next()?;
        let (sum, note) = sentence.split_once(" (").unwrap_or((sentence, ""));

        let mut dice = Vec::new();
        let mut total = 0;
        for term in sum.replace(" plus ", " + ").split(" + ") {
            let term = term.trim();
            if is_dice(term) {
                dice.push(term.to_string());
            } else {
                total += self.term_value(term)?;
            }
        }
        if dice.is_empty() {
            let minimum = note
                .strip_prefix("minimum of ")
                .and_then(|rest| rest.split([' ', ')']).next()?.parse().ok())
                .unwrap_or(0);
            return Some(format!("{} temp HP", total.max(minimum)));
        }
        let dice = dice.join("+");
        Some(match total {
            0 => format!("{dice} temp HP"),
            _ => format!("{dice}{total:+} temp HP"),
        })
    }

    /// One part of the sum: "your charisma modifier", "half your warlock level".
    fn term_value(&self, term: &str) -> Option<i32> {
        if let Ok(number) = term.parse() {
            return Some(number);
        }
        if let Some(rest) = term.strip_prefix("half ") {
            return Some(self.term_value(rest)? / 2);
        }
        for twice in ["twice ", "2 × "] {
            if let Some(rest) = term.strip_prefix(twice) {
                return Some(self.term_value(rest)? * 2);
            }
        }
        let term = term.strip_prefix("your ")?;
        if term == "proficiency bonus" {
            return Some(self.proficiency());
        }
        if term == "level" {
            return Some(self.total_level());
        }
        if let Some(ability) = term.strip_suffix(" modifier") {
            let key = rules::ability_key(ability)?;
            return Some(self.active_character.as_ref()?.ability_modifier(key));
        }
        self.level_in_class(term.strip_suffix(" level")?)
    }

    /// The level in one class, which is not the character level of a multiclass.
    fn level_in_class(&self, class: &str) -> Option<i32> {
        if self.char_class_sections.is_empty() {
            return self
                .char_class_name
                .eq_ignore_ascii_case(class)
                .then(|| self.total_level());
        }
        self.char_class_sections
            .iter()
            .find(|s| s.class_name.eq_ignore_ascii_case(class))
            .map(|s| s.class_level)
    }
}

fn is_dice(term: &str) -> bool {
    term.split_once('d').is_some_and(|(count, sides)| {
        !sides.is_empty()
            && (count.to_string() + sides)
                .chars()
                .all(|c| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClassFeatureSection;
    use crate::models::character::Character;

    /// Warlock 5 / Fighter 3 with Charisma 17.
    fn app() -> Core {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.active_character = Some(Character {
            charisma: 17,
            wisdom: 6,
            constitution: 14,
            ..Default::default()
        });
        core.active_total_level = Some(8);
        core.active_proficiency_bonus = Some(3);
        core.char_class_sections = [("Warlock", 5), ("Fighter", 3)]
            .map(|(class, class_level)| ClassFeatureSection {
                class_name: class.into(),
                class_level,
                subclass_name: String::new(),
                features: Vec::new(),
                subclass_features: Vec::new(),
            })
            .to_vec();
        core
    }

    #[test]
    fn dark_ones_blessing_uses_the_warlock_level() {
        let text = "Beating an enemy is worth Temporary Hit Points equal to your Charisma \
                    modifier plus your Warlock level (minimum of 1 point). An ally may \
                    land the blow.";
        let mut core = app();
        assert_eq!(core.temp_hp_label(text).unwrap(), "8 temp HP");
        core.char_class_sections[0].class_level = 1;
        core.active_character.as_mut().unwrap().charisma = 1;
        assert_eq!(core.temp_hp_label(text).unwrap(), "1 temp HP");
    }

    #[test]
    fn other_wordings_are_counted_too() {
        let core = app();
        for (amount, expected) in [
            ("1d10 + your warlock level.", "1d10+5 temp HP"),
            ("half your warlock level. Roll", "2 temp HP"),
            (
                "your level + your Constitution modifier (minimum of 1",
                "10 temp HP",
            ),
            ("2 × your proficiency bonus.", "6 temp HP"),
            (
                "your Wisdom modifier (minimum of 0) if you have",
                "0 temp HP",
            ),
            ("1d8 + your Wisdom modifier (minimum of 1", "1d8-2 temp HP"),
            ("5 + your fighter level.", "8 temp HP"),
        ] {
            let text = format!("This gives temporary hit points equal to {amount}");
            assert_eq!(
                core.temp_hp_label(&text).as_deref(),
                Some(expected),
                "{amount}"
            );
        }
    }

    #[test]
    fn unknown_amounts_are_left_out() {
        let core = app();
        for text in [
            "This gives temporary hit points equal to the die you rolled.",
            "This gives temporary hit points equal to your druid level.",
            "You regain hit points equal to your level.",
        ] {
            assert_eq!(core.temp_hp_label(text), None, "{text}");
        }
    }
}
