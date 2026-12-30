//! What each condition does, in short sentences written for this app. The text
//! differs between the 2014 and the 2024 rules where they differ.

use crate::Core;

/// One bullet per line of the text.
fn bullets(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| format!("• {line}")).collect()
}

/// The lines of one edition: `rules_2024` when `uses_2024` is true, else `rules_2014`.
fn edition<'a>(
    uses_2024: bool,
    rules_2014: &'a [&'a str],
    rules_2024: &'a [&'a str],
) -> &'a [&'a str] {
    if uses_2024 { rules_2024 } else { rules_2014 }
}

impl Core {
    /// What the condition does, one bullet per line, in the rules of the
    /// character's edition. A line holds one sentence, or two when the second
    /// cannot stand alone. Empty for a name that is not a condition.
    pub fn condition_description(&self, condition: &str) -> String {
        let uses_2024 = self.sheet_uses_2024_rules();
        let mut lines: Vec<String> = match condition {
            "Blinded" => bullets(&[
                "You cannot see.",
                "Any check that needs sight fails.",
                "Your attack rolls have disadvantage.",
                "Attack rolls against you have advantage.",
            ]),
            "Charmed" => bullets(&[
                "You cannot attack the one who charmed you, or aim harmful abilities or magic at them.",
                "They have advantage on checks to influence you.",
            ]),
            "Deafened" => bullets(&["You cannot hear.", "Any check that needs hearing fails."]),
            "Exhaustion" => {
                let mut lines = if uses_2024 {
                    Vec::new()
                } else {
                    vec!["Each level adds to the ones before it.".to_string()]
                };
                let rules = edition(
                    uses_2024,
                    &[
                        "Level 1: disadvantage on ability checks.",
                        "Level 2: speed is halved.",
                        "Level 3: disadvantage on attack rolls and saves.",
                        "Level 4: maximum HP is halved.",
                        "Level 5: speed is 0.",
                        "Level 6: death.",
                        "A long rest takes one level off.",
                    ],
                    &[
                        "Each level takes 2 off every d20 roll.",
                        "Each level takes 5 feet off your speed.",
                        "Level 6: death.",
                        "A long rest takes one level off.",
                    ],
                );
                lines.extend(bullets(rules));
                if self.exhaustion > 0 {
                    lines.push(String::new());
                    lines.push(format!(
                        "• Now at level {}: {}",
                        self.exhaustion,
                        self.exhaustion_effects()
                    ));
                }
                lines
            }
            "Frightened" => bullets(&[
                "While you can see what scares you, your ability checks and attack rolls have disadvantage.",
                "You cannot choose to move closer to it.",
            ]),
            "Grappled" => {
                let mut lines = bullets(&["Your speed is 0, and nothing can raise it."]);
                if uses_2024 {
                    lines.extend(bullets(&[
                        "Your attack rolls against anyone but the grappler have disadvantage.",
                        "The grappler can drag or carry you. Each foot costs them 1 extra foot, unless you are Tiny or two or more sizes smaller.",
                    ]));
                }
                lines.extend(bullets(&[
                    "It ends when the grappler is incapacitated, or when you are moved out of their reach.",
                ]));
                lines
            }
            "Incapacitated" => bullets(edition(
                uses_2024,
                &[
                    "You cannot take actions or reactions.",
                    "Your concentration ends.",
                ],
                &[
                    "You cannot take actions, bonus actions, or reactions.",
                    "Your concentration ends.",
                    "You cannot speak.",
                    "If you roll initiative like this, the roll has disadvantage.",
                ],
            )),
            "Invisible" => bullets(edition(
                uses_2024,
                &[
                    "Others need magic or a special sense to see you.",
                    "Noise and tracks can still give you away.",
                    "Your attack rolls have advantage.",
                    "Attack rolls against you have disadvantage.",
                ],
                &[
                    "Effects that must see their target do not work on you, unless their user can see you.",
                    "If you roll initiative like this, the roll has advantage.",
                    "Your attack rolls have advantage, and attack rolls against you have disadvantage. Neither counts with a creature that can see you.",
                ],
            )),
            "Paralyzed" => {
                let mut lines = bullets(edition(
                    uses_2024,
                    &["You are incapacitated, and cannot move or speak."],
                    &["You are incapacitated, and your speed is 0."],
                ));
                lines.extend(bullets(&[
                    "Your Strength and Dexterity saves fail.",
                    "Attack rolls against you have advantage.",
                    "A hit from within 5 feet is a critical hit.",
                ]));
                lines
            }
            "Petrified" => {
                let mut lines = bullets(&[
                    "You and your nonmagical gear are turned to stone or something as solid.",
                    "You weigh ten times as much and do not age.",
                ]);
                lines.extend(bullets(edition(
                    uses_2024,
                    &["You are incapacitated, cannot move or speak, and do not notice what is around you."],
                    &["You are incapacitated, and your speed is 0."],
                )));
                lines.extend(bullets(&[
                    "Your Strength and Dexterity saves fail.",
                    "Attack rolls against you have advantage.",
                    "You have resistance to all damage.",
                ]));
                lines.extend(bullets(edition(
                    uses_2024,
                    &[
                        "You are immune to poison and disease.",
                        "Any already in your body is paused.",
                    ],
                    &["You cannot be poisoned."],
                )));
                lines
            }
            "Poisoned" => bullets(&["Your attack rolls and ability checks have disadvantage."]),
            "Prone" => bullets(&[
                "You can only crawl, which costs 1 extra foot for each foot, until you stand up.",
                "Standing up costs half your speed. You cannot do it while your speed is 0.",
                "Your attack rolls have disadvantage.",
                "Attack rolls against you have advantage from within 5 feet, and disadvantage from farther away.",
            ]),
            "Restrained" => bullets(&[
                "Your speed is 0, and nothing can raise it.",
                "Your attack rolls and Dexterity saves have disadvantage.",
                "Attack rolls against you have advantage.",
            ]),
            "Stunned" => {
                let mut lines = bullets(edition(
                    uses_2024,
                    &["You are incapacitated, cannot move, and can barely speak."],
                    &["You are incapacitated."],
                ));
                lines.extend(bullets(&[
                    "Your Strength and Dexterity saves fail.",
                    "Attack rolls against you have advantage.",
                ]));
                lines
            }
            "Unconscious" => {
                let mut lines =
                    bullets(&["You are incapacitated and do not notice what is around you."]);
                lines.extend(bullets(edition(
                    uses_2024,
                    &["You cannot move or speak."],
                    &["Your speed is 0."],
                )));
                lines.extend(bullets(&["You drop what you hold and fall prone."]));
                if uses_2024 {
                    lines.extend(bullets(&["When it ends, you are still prone."]));
                }
                lines.extend(bullets(&[
                    "Your Strength and Dexterity saves fail.",
                    "Attack rolls against you have advantage.",
                    "A hit from within 5 feet is a critical hit.",
                ]));
                lines
            }
            _ => return String::new(),
        };
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::character::Character;

    /// A character whose primary class is from the 2014 (`PHB`) or 2024 (`XPHB`) book.
    fn core_in(source: &str) -> Core {
        let mut core = Core::new(
            crate::client::ApiClient::new(),
            tokio::runtime::Runtime::new().unwrap().handle().clone(),
        );
        core.classes = vec![
            serde_json::from_value(serde_json::json!({
                "id": 1, "name": "Fighter", "source_slug": source, "hit_die": 10,
                "skill_choices": null, "starting_equipment": null,
            }))
            .unwrap(),
        ];
        core.active_class_id = 1;
        core.active_character = Some(Character::default());
        core
    }

    #[test]
    fn every_condition_has_a_text_in_both_editions() {
        for source in ["PHB", "XPHB"] {
            let core = core_in(source);
            for name in crate::sheet::combat::ALL_CONDITIONS {
                assert!(
                    !core.condition_description(name).is_empty(),
                    "{name} {source}"
                );
            }
        }
    }

    #[test]
    fn an_unknown_name_has_no_text() {
        assert_eq!(core_in("XPHB").condition_description("Hungry"), "");
    }

    #[test]
    fn the_editions_differ_where_the_rules_differ_only() {
        for name in ["Grappled", "Incapacitated", "Invisible", "Exhaustion"] {
            assert_ne!(
                core_in("PHB").condition_description(name),
                core_in("XPHB").condition_description(name),
                "{name}"
            );
        }
        assert_eq!(
            core_in("PHB").condition_description("Poisoned"),
            core_in("XPHB").condition_description("Poisoned")
        );
    }

    #[test]
    fn each_line_is_a_bullet_except_the_first_exhaustion_line() {
        let text = core_in("PHB").condition_description("Blinded");
        assert!(text.lines().all(|l| l.starts_with("• ")));
        let text = core_in("PHB").condition_description("Exhaustion");
        assert_eq!(
            text.lines().next(),
            Some("Each level adds to the ones before it.")
        );
    }

    #[test]
    fn exhaustion_names_its_level_only_above_zero() {
        let mut core = core_in("PHB");
        core.exhaustion = 3;
        assert!(
            core.condition_description("Exhaustion")
                .contains("Now at level 3:")
        );
        core.exhaustion = 0;
        assert!(
            !core
                .condition_description("Exhaustion")
                .contains("Now at level")
        );
    }
}
