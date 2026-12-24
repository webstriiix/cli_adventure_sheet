//! Creatures to put on the table, until they come from the characters of an account.

use adventure_table::{Ability, Dice, Kind, Save, Sheet, Side};

fn ability(name: &str, kind: Kind, damage: Dice) -> Ability {
    Ability {
        name: name.into(),
        kind,
        damage,
        uses: None,
    }
}

fn melee(name: &str, to_hit: i32, damage: Dice) -> Ability {
    ability(name, Kind::Melee { reach: 5, to_hit }, damage)
}

fn ranged(name: &str, range: u32, to_hit: i32, damage: Dice) -> Ability {
    ability(name, Kind::Ranged { range, to_hit }, damage)
}

/// The adventurers, one of each.
pub fn party() -> Vec<Sheet> {
    let one =
        |name: &str, look: &str, max_hp, ac, initiative, saves: (i32, i32), abilities| Sheet {
            name: name.into(),
            look: look.into(),
            side: Side::Party,
            max_hp,
            ac,
            speed: 30,
            initiative,
            dexterity_save: saves.0,
            constitution_save: saves.1,
            abilities,
        };
    vec![
        one(
            "Knight",
            "Knight",
            28,
            18,
            1,
            (1, 4),
            vec![melee("Longsword", 5, Dice::new(1, 8, 5))],
        ),
        one(
            "Barbarian",
            "Barbarian",
            32,
            14,
            2,
            (2, 5),
            vec![melee("Greataxe", 5, Dice::new(1, 12, 5))],
        ),
        one(
            "Rogue",
            "Rogue_Hooded",
            22,
            15,
            4,
            (6, 1),
            vec![
                melee("Daggers", 6, Dice::new(2, 4, 4)),
                ranged("Crossbow", 80, 6, Dice::new(1, 8, 4)),
            ],
        ),
        one(
            "Mage",
            "Mage",
            18,
            13,
            2,
            (2, 2),
            vec![
                ranged("Fire Bolt", 120, 6, Dice::new(1, 10, 0)),
                Ability {
                    uses: Some(2),
                    ..ability(
                        "Shatter",
                        Kind::Burst {
                            range: 60,
                            radius: 10,
                            save: Save::Constitution,
                            dc: 14,
                        },
                        Dice::new(3, 8, 0),
                    )
                },
            ],
        ),
    ]
}

/// The kinds of foes that the GM can place.
pub fn foes() -> Vec<Sheet> {
    let one = |name: &str, look: &str, max_hp, ac, initiative, abilities| Sheet {
        name: name.into(),
        look: look.into(),
        side: Side::Foes,
        max_hp,
        ac,
        speed: 30,
        initiative,
        dexterity_save: initiative,
        constitution_save: 2,
        abilities,
    };
    vec![
        one(
            "Skeleton",
            "Skeleton_Minion",
            13,
            13,
            2,
            vec![melee("Blade", 4, Dice::new(1, 6, 2))],
        ),
        one(
            "Bone Archer",
            "Skeleton_Rogue",
            13,
            13,
            3,
            vec![ranged("Crossbow", 80, 4, Dice::new(1, 6, 2))],
        ),
        one(
            "Bone Guard",
            "Skeleton_Warrior",
            26,
            15,
            1,
            vec![melee("Battleaxe", 5, Dice::new(1, 8, 3))],
        ),
        one(
            "Bone Mage",
            "Skeleton_Mage",
            18,
            12,
            2,
            vec![ranged("Dark Bolt", 60, 5, Dice::new(2, 6, 0))],
        ),
    ]
}

/// Those that already stand on the table, one per start square of the map.
pub fn first_foes() -> Vec<Sheet> {
    let kinds = foes();
    [3, 1, 1, 0, 2, 0, 0]
        .iter()
        .map(|kind| kinds[*kind].clone())
        .collect()
}

/// Everything in the list of the GM: the party, then the foes.
pub fn everyone() -> Vec<Sheet> {
    party().into_iter().chain(foes()).collect()
}
