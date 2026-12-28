//! Which screen, tab, popup or field of the app is active.

use crate::widgets::text_input::TextInputState;
use adventure_sheet_core::import::PreparedImport;
use adventure_sheet_core::sheet::combat::HpChange;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Screen {
    Server,
    Login,
    CharacterList,
    CharacterBuilder,
    CharacterSheet,
    EditCharacter,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AuthMode {
    Login,
    Signup,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SheetTab {
    CoreStats,
    Skills,
    Actions,
    Inventory,
    Spells,
    Features,
    Proficiency,
    Background,
    Notes,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PickerMode {
    None,
    SpellPicker,
    ItemPicker,
    FeatPicker,
    AsiFeatChoice, // ASI or feat at a level-up milestone
    WeaponMasteryPicker,
    ConditionPicker, // Toggle active conditions
    SubclassPicker,  // Pick a subclass for the active or a multiclass
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EditSection {
    Fields,        // text fields (name, xp, hp, abilities)
    Race,          // race picker list
    Class,         // class picker list
    Subclass,      // subclass picker list
    Background,    // background picker list
    Multiclass,    // multiclass manager
    LevelUpChoice, // ASI / subclass prompt triggered by XP change
}

/// Sub-state within the multiclass manager panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MulticlassSection {
    List, // browsing current multiclass entries (d to remove)
    Add,  // class picker for adding a new multiclass
}

impl SheetTab {
    pub const ALL: [SheetTab; 9] = [
        SheetTab::CoreStats,
        SheetTab::Skills,
        SheetTab::Actions,
        SheetTab::Inventory,
        SheetTab::Spells,
        SheetTab::Features,
        SheetTab::Proficiency,
        SheetTab::Background,
        SheetTab::Notes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SheetTab::CoreStats => "Core Stats",
            SheetTab::Skills => "Skills",
            SheetTab::Actions => "Actions",
            SheetTab::Inventory => "Inventory",
            SheetTab::Spells => "Spells",
            SheetTab::Features => "Features & Traits",
            SheetTab::Proficiency => "Prof. & Training",
            SheetTab::Background => "Background",
            SheetTab::Notes => "Notes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeaturesSubTab {
    All,
    ClassFeatures,
    SpeciesTraits,
    Feats,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AsiMode {
    PlusOneTwo, // +1/+1 to two abilities
}

/// State of the "resume or discard the local builder draft?" prompt.
#[derive(Debug, Clone, PartialEq)]
pub enum DraftResumePrompt {
    /// Draft file exists and is loadable → offer Resume / Discard.
    Found,
    /// Draft file exists but is unusable (corrupt or unknown version) →
    /// show the reason and offer only Discard.
    Unusable(String),
}

/// State of the "import a character from a JSON file" popup.
#[derive(Debug, Clone)]
pub enum ImportPrompt {
    /// Typing the file path. `errors` explains why the last attempt failed.
    Path {
        input: TextInputState,
        errors: Vec<String>,
    },
    /// The file was read and every reference was found: waiting for the
    /// player to confirm before anything is created.
    Review(Box<PreparedImport>),
}

/// What the open character can be saved as.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExportKind {
    Pdf,
    TableFile,
}

impl ExportKind {
    pub const ALL: [ExportKind; 2] = [ExportKind::Pdf, ExportKind::TableFile];

    pub fn key(self) -> char {
        match self {
            ExportKind::Pdf => 'p',
            ExportKind::TableFile => 'j',
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ExportKind::Pdf => "PDF character sheet, to print",
            ExportKind::TableFile => "JSON for Adventure Table",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HpKind {
    Damage,
    Heal,
    Temporary,
}

impl HpKind {
    pub const ALL: [HpKind; 3] = [HpKind::Damage, HpKind::Heal, HpKind::Temporary];

    pub fn next(self) -> Self {
        match self {
            HpKind::Damage => HpKind::Heal,
            HpKind::Heal => HpKind::Temporary,
            HpKind::Temporary => HpKind::Damage,
        }
    }
}

/// The popup that asks how much damage or healing there was.
#[derive(Debug, Clone, Copy)]
pub struct HpPrompt {
    pub kind: HpKind,
    pub amount: i32,
}

impl HpPrompt {
    pub fn change(self) -> HpChange {
        match self.kind {
            HpKind::Damage => HpChange::Damage(self.amount),
            HpKind::Heal => HpChange::Heal(self.amount),
            HpKind::Temporary => HpChange::Temporary(self.amount),
        }
    }
}
