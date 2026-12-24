use serde::{Deserialize, Serialize};

use crate::Square;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct UnitId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Party,
    Foes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dice {
    pub count: u32,
    pub sides: u32,
    pub plus: i32,
}

impl Dice {
    pub const fn new(count: u32, sides: u32, plus: i32) -> Self {
        Self { count, sides, plus }
    }
}

impl std::fmt::Display for Dice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}d{}", self.count, self.sides)?;
        if self.plus != 0 {
            write!(f, "{:+}", self.plus)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Save {
    Dexterity,
    Constitution,
}

/// How an ability finds its targets. Distances are in feet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Melee {
        reach: u32,
        to_hit: i32,
    },
    Ranged {
        range: u32,
        to_hit: i32,
    },
    /// Hits everyone around a square, friends too. A successful save halves the
    /// damage.
    Burst {
        range: u32,
        radius: u32,
        save: Save,
        dc: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ability {
    pub name: String,
    pub kind: Kind,
    pub damage: Dice,
    /// How often it can still be used; `None` is without limit.
    pub uses: Option<u32>,
}

impl Ability {
    pub fn range(&self) -> u32 {
        match self.kind {
            Kind::Melee { reach, .. } => reach,
            Kind::Ranged { range, .. } | Kind::Burst { range, .. } => range,
        }
    }
}

/// What a creature is, apart from where it stands and how it fares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    pub name: String,
    /// The model that an app draws for it.
    pub look: String,
    pub side: Side,
    pub max_hp: i32,
    pub ac: i32,
    /// In feet.
    pub speed: u32,
    pub initiative: i32,
    pub dexterity_save: i32,
    pub constitution_save: i32,
    pub abilities: Vec<Ability>,
}

impl Sheet {
    pub fn save(&self, save: Save) -> i32 {
        match save {
            Save::Dexterity => self.dexterity_save,
            Save::Constitution => self.constitution_save,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub id: UnitId,
    pub sheet: Sheet,
    pub at: Square,
    pub hp: i32,
    /// Whether it has made its opportunity attack since its last turn.
    pub reacted: bool,
}

impl Unit {
    pub fn is_up(&self) -> bool {
        self.hp > 0
    }
}
