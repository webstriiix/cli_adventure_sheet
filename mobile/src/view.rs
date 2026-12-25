//! What is on screen, as plain values. The screens draw only this, so they never
//! wait for the thread that talks to the server.

use adventure_sheet_core::models::character::Character;
use adventure_sheet_core::models::rules::{self, SKILLS, format_modifier};
use adventure_sheet_core::sheet::dice::{RollKind, RollRequest, ability_roll, hit_die_roll};
use adventure_sheet_core::{Core, Wake};
use uuid::Uuid;

use crate::dice::Dice;
use crate::downloads::Shelf;
use crate::theme::Look;

mod tabs;

pub use tabs::*;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub screen: Screen,
    /// What the player is waiting for.
    pub busy: Option<&'static str>,
    /// What the last action did, or why it failed.
    pub message: String,
    /// Says that what is on screen is a saved copy.
    pub saved_copy: Option<String>,
    /// The server that is not up, if so.
    pub wake: Option<Wake>,
    /// The dice on the table.
    pub dice: Option<Dice>,
    /// The last results, newest first.
    pub roll_log: Vec<String>,
    pub look: Look,
    /// What can be downloaded.
    pub shelf: Shelf,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Screen {
    #[default]
    Starting,
    Server {
        address: String,
        /// Whether there is a server to go back to.
        can_cancel: bool,
    },
    Login {
        server: String,
        unencrypted: bool,
    },
    Characters {
        server: String,
        characters: Vec<Listed>,
    },
    Sheet(Box<Sheet>),
}

/// A character in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub id: Uuid,
    pub name: String,
    pub draft: bool,
    /// `None` when the server did not say.
    pub level: Option<i32>,
    pub hp: HitPoints,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitPoints {
    pub current: i32,
    pub max: i32,
    pub temporary: i32,
}

impl HitPoints {
    fn of(c: &Character) -> Self {
        Self {
            current: c.current_hp,
            max: c.max_hp,
            temporary: c.temp_hp,
        }
    }

    /// How full the bar is, from 0 to 100.
    pub fn percent(&self) -> i32 {
        (self.current * 100 / self.max.max(1)).clamp(0, 100)
    }

    /// The same limits as in the terminal app.
    pub fn health(&self) -> &'static str {
        if self.current <= self.max / 4 {
            "low"
        } else if self.current <= self.max / 2 {
            "half"
        } else {
            "good"
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Training {
    None,
    Proficient,
    Expertise,
}

impl Training {
    fn new(proficient: bool, expertise: bool) -> Self {
        match (proficient, expertise) {
            (_, true) => Self::Expertise,
            (true, _) => Self::Proficient,
            _ => Self::None,
        }
    }
}

/// A bonus with its name, such as a skill or a saving throw.
#[derive(Debug, Clone, PartialEq)]
pub struct Bonus {
    pub name: &'static str,
    pub ability: &'static str,
    pub bonus: String,
    pub training: Training,
    pub roll: Option<RollRequest>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ability {
    pub name: &'static str,
    pub score: i32,
    pub modifier: String,
    pub roll: RollRequest,
}

/// Hit dice of one size.
#[derive(Debug, Clone, PartialEq)]
pub struct HitDice {
    pub die: i32,
    pub left: i32,
    pub total: i32,
    pub roll: RollRequest,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub level: i32,
    pub species: String,
    pub classes: String,
    /// The first class in lower case, such as "wizard".
    pub main_class: String,
    pub background_name: String,
    pub hp: HitPoints,
    pub inspiration: bool,
    /// Successes and failures.
    pub death_saves: (u8, u8),
    pub armor_class: i32,
    pub initiative: String,
    pub initiative_advantage: bool,
    pub initiative_roll: RollRequest,
    pub death_save_roll: RollRequest,
    pub speed: i32,
    pub proficiency_bonus: String,
    pub hit_dice: Vec<HitDice>,
    pub abilities: Vec<Ability>,
    pub saves: Vec<Bonus>,
    pub senses: Vec<(&'static str, i32)>,
    pub skills: Vec<Bonus>,
    pub conditions: Vec<String>,
    pub actions: Actions,
    /// `None` when the character knows no spells and has no slots.
    pub spells: Option<Spells>,
    pub inventory: Inventory,
    pub features: Vec<FeatureGroup>,
    pub training: Vec<Section>,
    pub background: Vec<Section>,
    pub notes: String,
}

pub fn list(core: &Core) -> Vec<Listed> {
    core.characters
        .iter()
        .map(|c| {
            let draft = c.name.strip_prefix("[DRAFT]").map(str::trim);
            Listed {
                id: c.id,
                name: match draft {
                    Some("") => "Untitled".into(),
                    Some(name) => name.into(),
                    None => c.name.clone(),
                },
                draft: draft.is_some(),
                level: core.character_levels.get(&c.id).copied(),
                hp: HitPoints::of(c),
            }
        })
        .collect()
}

/// The open character, if there is one.
pub fn sheet(core: &Core) -> Option<Sheet> {
    let c = core.active_character.as_ref()?;
    let level = core
        .active_total_level
        .unwrap_or_else(|| rules::level_from_xp(c.experience_pts));
    let proficiency_bonus = core
        .active_proficiency_bonus
        .unwrap_or_else(|| rules::proficiency_bonus(level));
    let initiative = core.initiative();
    let scores = [
        ("STR", c.strength),
        ("DEX", c.dexterity),
        ("CON", c.constitution),
        ("INT", c.intelligence),
        ("WIS", c.wisdom),
        ("CHA", c.charisma),
    ];

    Some(Sheet {
        name: c.name.clone(),
        level,
        species: if core.char_subrace_name.is_empty() {
            core.char_race_name.clone()
        } else {
            format!("{} ({})", core.char_race_name, core.char_subrace_name)
        },
        classes: core.all_classes_display(),
        main_class: core
            .classes_taken()
            .first()
            .map(|(class, _)| class.name.to_lowercase())
            .unwrap_or_default(),
        background_name: core.char_bg_name.clone(),
        hp: HitPoints::of(c),
        inspiration: c.inspiration,
        death_saves: (core.death_saves_success, core.death_saves_fail),
        armor_class: core.calc_ac(rules::ability_modifier(c.dexterity)),
        initiative: format_modifier(initiative.modifier),
        initiative_advantage: initiative.advantage,
        initiative_roll: core.initiative_roll(),
        death_save_roll: RollRequest::new("Death save", RollKind::DeathSave),
        speed: core.speed(),
        proficiency_bonus: format_modifier(proficiency_bonus),
        hit_dice: core
            .hit_dice()
            .into_iter()
            .map(|(die, total, used)| HitDice {
                die,
                left: total - used,
                total,
                roll: hit_die_roll(c, die),
            })
            .collect(),
        abilities: scores
            .map(|(name, score)| Ability {
                name,
                score,
                modifier: format_modifier(rules::ability_modifier(score)),
                roll: ability_roll(c, name),
            })
            .to_vec(),
        saves: scores
            .map(|(name, _)| {
                let (proficient, expertise, total) = core.saving_throw(c, name);
                Bonus {
                    name,
                    ability: name,
                    bonus: format_modifier(total),
                    training: Training::new(proficient, expertise),
                    roll: Some(core.save_roll(c, name)),
                }
            })
            .to_vec(),
        senses: [
            ("Perception", "WIS"),
            ("Insight", "WIS"),
            ("Investigation", "INT"),
        ]
        .map(|(skill, ability)| (skill, core.passive_score(c, skill, ability)))
        .to_vec(),
        skills: SKILLS
            .iter()
            .enumerate()
            .map(|(i, &(name, ability, _))| {
                let (proficient, expertise, total) = core.skill_check(c, name, ability);
                Bonus {
                    name,
                    ability,
                    bonus: format_modifier(total),
                    training: Training::new(proficient, expertise),
                    roll: core.skill_roll(i),
                }
            })
            .collect(),
        conditions: core.conditions.clone(),
        actions: tabs::actions(core),
        spells: tabs::spells(core),
        inventory: tabs::inventory(core, c),
        features: tabs::features(core),
        training: tabs::training(core),
        background: tabs::background(core),
        notes: core.notes_text(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use adventure_sheet_core::sheet::test_sheets;

    #[test]
    fn a_sheet_shows_the_numbers_of_the_library() {
        let mut core = test_sheets::biru();
        core.char_chosen_skills = vec!["Arcana".into()];
        core.char_expertise_skills = vec!["History".into()];
        let sheet = sheet(&core).unwrap();

        assert_eq!(sheet.name, "Biru");
        assert_eq!(sheet.level, 8);
        assert_eq!(sheet.proficiency_bonus, "+3");
        assert_eq!(sheet.armor_class, 13);
        assert_eq!(sheet.initiative, "+3");
        let intelligence = &sheet.abilities[3];
        assert_eq!((intelligence.score, &*intelligence.modifier), (20, "+5"));

        let skill = |name| {
            let skill = sheet.skills.iter().find(|s| s.name == name).unwrap();
            (&*skill.bonus, skill.training)
        };
        assert_eq!(sheet.skills.len(), 18);
        assert_eq!(skill("Arcana"), ("+8", Training::Proficient));
        assert_eq!(skill("History"), ("+11", Training::Expertise));
        assert_eq!(skill("Athletics"), ("-1", Training::None));
    }

    #[test]
    fn a_draft_shows_without_its_mark() {
        let mut core = test_sheets::wizard();
        let named = |name: &str| Character {
            name: name.into(),
            ..Default::default()
        };
        core.characters = vec![named("[DRAFT] Tobin"), named("[DRAFT]"), named("Mira")];
        let shown: Vec<_> = list(&core).into_iter().map(|c| (c.name, c.draft)).collect();
        assert_eq!(
            shown,
            [
                ("Tobin".into(), true),
                ("Untitled".into(), true),
                ("Mira".into(), false)
            ]
        );
    }

    #[test]
    fn the_bar_stays_within_its_ends() {
        let hp = |current, max| HitPoints {
            current,
            max,
            temporary: 0,
        };
        assert_eq!(hp(10, 0).percent(), 100);
        assert_eq!(hp(-3, 10).percent(), 0);
        assert_eq!(hp(5, 20).health(), "low");
        assert_eq!(hp(10, 20).health(), "half");
        assert_eq!(hp(11, 20).health(), "good");
    }
}
