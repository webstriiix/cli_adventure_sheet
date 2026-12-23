//! Import a finished character from a JSON file.
//!
//! The file names everything by name + source slug, because database ids differ
//! between installations. [`parse`] reads and validates the file, and
//! [`prepare`] resolves the names against the compendium and builds a
//! [`SubmissionPlan`], the same kind of plan the builder runs. Both are pure:
//! no network, no file access. [`Core::prepare_import`] and
//! [`Core::run_import`] do the rest.

use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::Core;
use crate::builder::class_options::option_levels;
use crate::builder::submission::{
    Method, PlanStep, RunOutcome, SubmissionPlan, canonical_skill, execute_plan,
};
use crate::builder::submit::ApiPlanExecutor;
use crate::models::character::{CreateCharacterRequest, SkillGrant, SkillLevel, SkillSource};
use crate::models::compendium::{
    Background, Class, ClassDetailResponse, Feat, Item, OptionalFeature, Race, RaceLineage, Spell,
};
use crate::sheet::creature_size::{SIZES, parse_size};

pub const IMPORT_FORMAT: &str = "cli_adventure_sheet.character";
pub const IMPORT_VERSION: u32 = 1;

// ── File format ───────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ImportFile {
    format: String,
    version: u32,
    character: serde_json::Value,
}

/// A compendium entry, identified by name and source.
#[derive(Debug, Clone, Deserialize)]
pub struct NameRef {
    pub name: String,
    pub source_slug: String,
}

impl NameRef {
    fn matches(&self, name: &str, source: &str) -> bool {
        self.name.eq_ignore_ascii_case(name) && self.source_slug.eq_ignore_ascii_case(source)
    }
}

impl std::fmt::Display for NameRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.name, self.source_slug)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubclassRef {
    pub short_name: String,
    pub source_slug: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportClass {
    pub class: NameRef,
    #[serde(default)]
    pub subclass: Option<SubclassRef>,
    pub level: i32,
    #[serde(default)]
    pub is_primary: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportLineage {
    pub lineage_name: String,
    #[serde(default)]
    pub spellcasting_ability: Option<String>,
    #[serde(default)]
    pub chosen_cantrip_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Abilities {
    pub str: i32,
    pub dex: i32,
    pub con: i32,
    pub int: i32,
    pub wis: i32,
    pub cha: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HitPoints {
    pub max_hp: i32,
    pub current_hp: i32,
    #[serde(default)]
    pub temp_hp: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportHitDie {
    pub die_size: i32,
    #[serde(default)]
    pub expended: i32,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DeathSaves {
    #[serde(default)]
    pub successes: i32,
    #[serde(default)]
    pub failures: i32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Coins {
    pub cp: i32,
    pub sp: i32,
    pub ep: i32,
    pub gp: i32,
    pub pp: i32,
}

fn manual() -> SkillSource {
    SkillSource::Manual
}

fn proficiency() -> SkillLevel {
    SkillLevel::Proficiency
}

fn one() -> i32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportSkill {
    pub skill: String,
    #[serde(default = "proficiency")]
    pub level: SkillLevel,
    #[serde(default = "manual")]
    pub source: SkillSource,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportTool {
    pub name: String,
    #[serde(default = "manual")]
    pub source: SkillSource,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportWeapon {
    pub name: String,
    #[serde(default = "manual")]
    pub source: SkillSource,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportMastery {
    pub weapon: String,
}

/// A feat with the ability picked for it.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportFeat {
    #[serde(flatten)]
    pub feat: NameRef,
    #[serde(default)]
    pub chosen_ability: Option<String>,
}

/// A feat gained outside the background, e.g. from the species or a level.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportExtraFeat {
    #[serde(flatten)]
    pub feat: ImportFeat,
    /// `species`, `background`, `class` or `level`.
    #[serde(default)]
    pub source: Option<String>,
}

impl ImportExtraFeat {
    /// The names the builder saves feats under.
    fn source_type(&self) -> &'static str {
        match self.source.as_deref() {
            Some("species" | "race") => "race",
            Some("background") => "background",
            Some("class" | "subclass") => "class",
            _ => "level",
        }
    }
}

/// A class option: an Eldritch Invocation or a Metamagic option.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportOptionalFeature {
    #[serde(flatten)]
    pub feature: NameRef,
    pub class: String,
    /// The backend has no place for it, so it is only used to warn.
    #[serde(default)]
    pub chosen_spell: Option<String>,
}

/// Where a spell comes from. The names match the backend's `source_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpellSource {
    Class,
    Subclass,
    Feat,
    Species,
    Manual,
    /// Granted by a class option, such as an Eldritch Invocation.
    #[serde(rename = "optional_feature")]
    OptionalFeature,
}

impl SpellSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Class => "class",
            Self::Subclass => "subclass",
            Self::Feat => "feat",
            Self::Species => "species",
            Self::Manual => "manual",
            Self::OptionalFeature => "optional_feature",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportSpell {
    #[serde(flatten)]
    pub spell: NameRef,
    #[serde(default)]
    pub is_prepared: bool,
    /// Left out when the sheet does not say where the spell comes from.
    #[serde(default)]
    pub source: Option<SpellSource>,
    /// The class, subclass short name, feat or class option behind `source`.
    #[serde(default)]
    pub source_name: Option<String>,
    #[serde(default)]
    pub always_prepared: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportItem {
    pub item: NameRef,
    #[serde(default = "one")]
    pub quantity: i32,
    #[serde(default)]
    pub is_equipped: bool,
    #[serde(default)]
    pub is_attuned: bool,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportCharacter {
    pub name: String,
    #[serde(default)]
    pub experience_pts: i32,
    #[serde(default)]
    pub race: Option<NameRef>,
    #[serde(default)]
    pub race_lineage: Option<ImportLineage>,
    #[serde(default)]
    pub background: Option<NameRef>,
    #[serde(default)]
    pub background_feat: Option<ImportFeat>,
    #[serde(default)]
    pub feats: Vec<ImportExtraFeat>,
    #[serde(default)]
    pub optional_features: Vec<ImportOptionalFeature>,
    #[serde(default)]
    pub size: Option<String>,
    pub classes: Vec<ImportClass>,
    pub abilities: Abilities,
    pub hit_points: HitPoints,
    #[serde(default)]
    pub hit_dice: Vec<ImportHitDie>,
    #[serde(default)]
    pub death_saves: DeathSaves,
    #[serde(default)]
    pub inspiration: bool,
    #[serde(default)]
    pub coins: Coins,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub skills: Vec<ImportSkill>,
    #[serde(default)]
    pub tools: Vec<ImportTool>,
    #[serde(default)]
    pub spells: Vec<ImportSpell>,
    #[serde(default)]
    pub inventory: Vec<ImportItem>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub weapon_proficiencies: Vec<ImportWeapon>,
    #[serde(default)]
    pub weapon_masteries: Vec<ImportMastery>,
    /// Only counted, to tell the player they are not saved.
    #[serde(default)]
    asi_choices: Vec<serde_json::Value>,
}

/// Read and validate the file contents. Every problem found is returned, so
/// the player can fix them in one go.
pub fn parse(text: &str) -> Result<ImportCharacter, Vec<String>> {
    let file: ImportFile = serde_json::from_str(text)
        .map_err(|e| vec![format!("Not a character import file: {e}")])?;
    if file.format != IMPORT_FORMAT {
        return Err(vec![format!(
            "Unknown format \"{}\", expected \"{IMPORT_FORMAT}\"",
            file.format
        )]);
    }
    if file.version != IMPORT_VERSION {
        return Err(vec![format!(
            "Version {} is not supported, expected {IMPORT_VERSION}",
            file.version
        )]);
    }
    let character: ImportCharacter = serde_json::from_value(file.character)
        .map_err(|e| vec![format!("Invalid character data: {e}")])?;

    let errors = validate(&character);
    if errors.is_empty() {
        Ok(character)
    } else {
        Err(errors)
    }
}

fn validate(c: &ImportCharacter) -> Vec<String> {
    let mut errors = Vec::new();

    let name_len = c.name.trim().chars().count();
    if !(1..=100).contains(&name_len) {
        errors.push("name must be 1-100 characters".to_string());
    }

    if c.classes.iter().filter(|k| k.is_primary).count() != 1 {
        errors.push("exactly one class must have is_primary: true".to_string());
    }
    for k in &c.classes {
        if !(1..=20).contains(&k.level) {
            errors.push(format!("{} level must be 1-20", k.class.name));
        }
    }
    if c.classes.iter().map(|k| i64::from(k.level)).sum::<i64>() > 20 {
        errors.push("total level cannot exceed 20".to_string());
    }
    for (i, k) in c.classes.iter().enumerate() {
        if c.classes[..i]
            .iter()
            .any(|o| o.class.matches(&k.class.name, &k.class.source_slug))
        {
            errors.push(format!("{} is listed twice", k.class));
        }
    }

    let a = &c.abilities;
    for (label, score) in [
        ("str", a.str),
        ("dex", a.dex),
        ("con", a.con),
        ("int", a.int),
        ("wis", a.wis),
        ("cha", a.cha),
    ] {
        if !(1..=30).contains(&score) {
            errors.push(format!("{label} must be 1-30"));
        }
    }

    let hp = &c.hit_points;
    if hp.max_hp < 1 || hp.temp_hp < 0 || !(0..=hp.max_hp).contains(&hp.current_hp) {
        errors.push(
            "hit_points must have max_hp of 1 or more, current_hp from 0 to max_hp, and temp_hp of 0 or more"
                .to_string(),
        );
    }
    let coins = &c.coins;
    if [coins.cp, coins.sp, coins.ep, coins.gp, coins.pp]
        .iter()
        .any(|v| *v < 0)
    {
        errors.push("coins cannot be negative".to_string());
    }
    if c.experience_pts < 0 {
        errors.push("experience_pts cannot be negative".to_string());
    }
    if !(0..=3).contains(&c.death_saves.successes) || !(0..=3).contains(&c.death_saves.failures) {
        errors.push("death_saves must be 0-3".to_string());
    }
    for s in &c.skills {
        if canonical_skill(&s.skill).is_none() {
            errors.push(format!("unknown skill \"{}\"", s.skill));
        }
    }
    for i in &c.inventory {
        if i.quantity < 1 {
            errors.push(format!("{} quantity must be 1 or more", i.item.name));
        }
    }
    let background = c.background_feat.iter().map(|f| (f, "the background feat"));
    let extra = c.feats.iter().map(|f| (&f.feat, f.feat.feat.name.as_str()));
    for (feat, label) in background.chain(extra) {
        if let Some(ability) = feat.chosen_ability.as_deref()
            && !["str", "dex", "con", "int", "wis", "cha"].contains(&ability)
        {
            errors.push(format!("unknown ability \"{ability}\" for {label}"));
        }
    }
    if let Some(size) = &c.size
        && parse_size(size).is_none()
    {
        errors.push(format!(
            "unknown size \"{size}\", expected one of {}",
            SIZES.join(", ")
        ));
    }
    if c.race_lineage.is_some() && c.race.is_none() {
        errors.push("race_lineage needs a race".to_string());
    }
    errors
}

// ── Resolution + plan ─────────────────────────────────────────────────────────

/// The compendium data names are resolved against.
pub struct ImportCatalog<'a> {
    pub classes: &'a [Class],
    /// Details (with subclasses) of the classes used by the file.
    pub class_details: &'a [ClassDetailResponse],
    pub races: &'a [Race],
    /// Lineages of the character's race.
    pub lineages: &'a [RaceLineage],
    pub backgrounds: &'a [Background],
    pub feats: &'a [Feat],
    pub optional_features: &'a [OptionalFeature],
    pub spells: &'a [Spell],
    pub items: &'a [Item],
}

/// An import that is ready to run once the player confirms it.
#[derive(Debug, Clone)]
pub struct PreparedImport {
    pub name: String,
    pub plan: SubmissionPlan,
    /// Lines describing what will be created.
    pub summary: Vec<String>,
    /// Lines describing what will be left out.
    pub warnings: Vec<String>,
}

pub fn find_class<'a>(classes: &'a [Class], r: &NameRef) -> Option<&'a Class> {
    classes.iter().find(|c| r.matches(&c.name, &c.source_slug))
}

pub fn find_race<'a>(races: &'a [Race], r: &NameRef) -> Option<&'a Race> {
    races.iter().find(|x| r.matches(&x.name, &x.source_slug))
}

/// One spell row to add.
struct PlannedSpell {
    spell_id: i32,
    is_prepared: bool,
    always_prepared: bool,
    source: Option<SpellSource>,
    class_id: Option<i32>,
    feat_id: Option<i32>,
    option_id: Option<i32>,
}

impl PlannedSpell {
    /// The backend stores a spell without a source as `manual`.
    fn source_type(&self) -> SpellSource {
        self.source.unwrap_or(SpellSource::Manual)
    }

    fn body(&self) -> serde_json::Value {
        let mut body = json!({ "spell_id": self.spell_id, "is_prepared": self.is_prepared });
        if self.always_prepared {
            body["always_prepared"] = json!(true);
        }
        if let Some(source) = self.source {
            body["source_type"] = json!(source.as_str());
        }
        if let Some(id) = self.class_id {
            body["source_class_id"] = json!(id);
        }
        if let Some(id) = self.feat_id {
            body["source_feat_id"] = json!(id);
        }
        if let Some(id) = self.option_id {
            body["source_optional_feature_id"] = json!(id);
        }
        body
    }
}

/// Names of the spells the backend adds when the lineage is chosen, at the
/// character's total level.
fn granted_by_lineage(c: &ImportCharacter, catalog: &ImportCatalog<'_>) -> Vec<String> {
    let Some(chosen) = &c.race_lineage else {
        return Vec::new();
    };
    let level: i32 = c.classes.iter().map(|k| k.level).sum();
    let data = catalog
        .lineages
        .iter()
        .find(|x| x.lineage_name.eq_ignore_ascii_case(&chosen.lineage_name))
        .and_then(|x| x.spell_data.as_ref());
    let named = |key: &str| Some(data?.get(key)?.as_str()?.trim().to_string());

    let cantrip = chosen.chosen_cantrip_name.clone();
    [
        cantrip.or_else(|| named("cantrip")),
        (level >= 3).then(|| named("level_3_spell")).flatten(),
        (level >= 5).then(|| named("level_5_spell")).flatten(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Resolve every name and build the plan, or list everything that is missing.
///
/// A missing class, subclass, species, lineage, background or feat is an
/// error. Missing spells and items only produce a warning, because the player
/// can add those later from the sheet.
pub fn prepare(
    c: &ImportCharacter,
    catalog: &ImportCatalog<'_>,
) -> Result<PreparedImport, Vec<String>> {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    let race_id = c.race.as_ref().and_then(|r| {
        let id = find_race(catalog.races, r).map(|x| x.id);
        if id.is_none() {
            errors.push(format!("Species not found: {r}"));
        }
        id
    });
    let lineage_id = c.race_lineage.as_ref().and_then(|l| {
        let id = catalog
            .lineages
            .iter()
            .find(|x| x.lineage_name.eq_ignore_ascii_case(&l.lineage_name))
            .map(|x| x.id);
        // Without the species there is no lineage list to search.
        if id.is_none() && race_id.is_some() {
            errors.push(format!("Lineage not found: {}", l.lineage_name));
        }
        id
    });
    let background_id = c.background.as_ref().and_then(|r| {
        let id = catalog
            .backgrounds
            .iter()
            .find(|x| r.matches(&x.name, &x.source_slug))
            .map(|x| x.id);
        if id.is_none() {
            errors.push(format!("Background not found: {r}"));
        }
        id
    });
    let mut find_feat = |r: &NameRef| {
        let id = catalog
            .feats
            .iter()
            .find(|x| r.matches(&x.name, x.source_slug.as_deref().unwrap_or("")))
            .map(|x| x.id);
        if id.is_none() {
            errors.push(format!("Feat not found: {r}"));
        }
        id
    };
    let background_feat_id = c.background_feat.as_ref().and_then(|f| find_feat(&f.feat));
    let extra_feats: Vec<(i32, &ImportExtraFeat)> = c
        .feats
        .iter()
        .filter_map(|f| Some((find_feat(&f.feat.feat)?, f)))
        // Creating the character already adds the background's own feat.
        .filter(|(id, f)| f.source_type() != "background" || Some(*id) != background_feat_id)
        .collect();

    // Primary class first: it gives the level 1 hit points.
    let mut ordered: Vec<&ImportClass> = c.classes.iter().collect();
    ordered.sort_by_key(|k| !k.is_primary);
    let mut classes: Vec<(&ImportClass, i32, Option<i32>)> = Vec::new();
    for k in ordered {
        let Some(class) = find_class(catalog.classes, &k.class) else {
            errors.push(format!("Class not found: {}", k.class));
            continue;
        };
        let mut subclass_id = None;
        if let Some(s) = &k.subclass {
            let found = catalog
                .class_details
                .iter()
                .find(|d| d.class.id == class.id)
                .into_iter()
                .flat_map(|d| &d.subclasses)
                .map(|x| &x.subclass)
                .find(|x| {
                    x.short_name.eq_ignore_ascii_case(&s.short_name)
                        && x.source_slug.eq_ignore_ascii_case(&s.source_slug)
                });
            match found {
                None => errors.push(format!(
                    "Subclass not found: {} ({}) for {}",
                    s.short_name, s.source_slug, k.class.name
                )),
                Some(x) if k.level < x.unlock_level => errors.push(format!(
                    "{} needs {} level {}",
                    s.short_name, k.class.name, x.unlock_level
                )),
                Some(x) => subclass_id = Some(x.id),
            }
        }
        classes.push((k, class.id, subclass_id));
    }

    // Class options, grouped by class to work out when each was gained.
    let mut option_picks: Vec<(i32, Vec<&OptionalFeature>)> =
        classes.iter().map(|(_, id, _)| (*id, Vec::new())).collect();
    for o in &c.optional_features {
        let found = catalog
            .optional_features
            .iter()
            .find(|x| o.feature.matches(&x.name, &x.source_slug));
        let class = classes
            .iter()
            .position(|(k, _, _)| k.class.name.eq_ignore_ascii_case(&o.class));
        match (found, class) {
            (None, _) => errors.push(format!("Class option not found: {}", o.feature)),
            (_, None) => errors.push(format!(
                "{} belongs to {}, which the character does not have",
                o.feature.name, o.class
            )),
            (Some(f), Some(i)) if option_picks[i].1.iter().any(|x| x.id == f.id) => {
                errors.push(format!("{} is listed twice", o.feature));
            }
            (Some(f), Some(i)) => option_picks[i].1.push(f),
        }
    }

    // A sheet can list the same spell from two sources, and the backend keeps
    // one row per spell and source. Only a repeated pair is merged.
    let lineage_spells = granted_by_lineage(c, catalog);
    let mut spells: Vec<PlannedSpell> = Vec::new();
    let mut missing_spells = Vec::new();
    let mut repeated_spells = Vec::new();
    let mut unknown_sources = Vec::new();
    for s in &c.spells {
        if s.source == Some(SpellSource::Species)
            && lineage_spells
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&s.spell.name))
        {
            // Choosing the lineage adds this one.
            continue;
        }
        let Some(found) = catalog
            .spells
            .iter()
            .find(|x| s.spell.matches(&x.name, &x.source_slug))
        else {
            missing_spells.push(s.spell.to_string());
            continue;
        };
        let source_name = s.source_name.as_deref().unwrap_or("");
        let class_id = match s.source {
            Some(SpellSource::Class) => classes
                .iter()
                .find(|(k, _, _)| k.class.name.eq_ignore_ascii_case(source_name)),
            Some(SpellSource::Subclass) => classes.iter().find(|(k, _, _)| {
                k.subclass
                    .as_ref()
                    .is_some_and(|x| x.short_name.eq_ignore_ascii_case(source_name))
            }),
            _ => None,
        }
        .map(|(_, id, _)| *id);
        let feat_id = (s.source == Some(SpellSource::Feat))
            .then_some(c.background_feat.as_ref())
            .flatten()
            .filter(|f| f.feat.name.eq_ignore_ascii_case(source_name))
            .and(background_feat_id)
            .or_else(|| {
                extra_feats
                    .iter()
                    .filter(|_| s.source == Some(SpellSource::Feat))
                    .find(|(_, f)| f.feat.feat.name.eq_ignore_ascii_case(source_name))
                    .map(|(id, _)| *id)
            });
        let option_id = (s.source == Some(SpellSource::OptionalFeature))
            .then(|| {
                option_picks
                    .iter()
                    .flat_map(|(_, picks)| picks)
                    .find(|f| f.name.eq_ignore_ascii_case(source_name))
                    .map(|f| f.id)
            })
            .flatten();
        let needs_origin = !matches!(
            s.source,
            None | Some(SpellSource::Species | SpellSource::Manual)
        );
        if needs_origin && class_id.is_none() && feat_id.is_none() && option_id.is_none() {
            unknown_sources.push(s.spell.name.clone());
        }
        let source = match s.source {
            // The backend refuses an option the character does not have.
            Some(SpellSource::OptionalFeature) if option_id.is_none() => None,
            other => other,
        };
        match spells.iter_mut().find(|p| {
            p.spell_id == found.id
                && p.source_type() == source.unwrap_or(SpellSource::Manual)
                && p.class_id == class_id
                && p.feat_id == feat_id
                && p.option_id == option_id
        }) {
            Some(p) => {
                p.is_prepared |= s.is_prepared;
                p.always_prepared |= s.always_prepared;
                repeated_spells.push(s.spell.name.clone());
            }
            None => spells.push(PlannedSpell {
                spell_id: found.id,
                is_prepared: s.is_prepared,
                always_prepared: s.always_prepared,
                source,
                class_id,
                feat_id,
                option_id,
            }),
        }
    }

    let mut items: Vec<(i32, &ImportItem)> = Vec::new();
    let mut missing_items = Vec::new();
    for i in &c.inventory {
        let found = catalog
            .items
            .iter()
            .find(|x| i.item.matches(&x.name, &x.source_slug));
        match found {
            None => missing_items.push(i.item.to_string()),
            Some(x) => items.push((x.id, i)),
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    for (label, names) in [
        ("Spells not in the compendium, left out", &missing_spells),
        ("Items not in the compendium, left out", &missing_items),
        ("Listed more than once, saved once", &repeated_spells),
        ("Spells with an unknown source_name", &unknown_sources),
    ] {
        if !names.is_empty() {
            warnings.push(format!("{label}: {}", names.join(", ")));
        }
    }
    if !c.asi_choices.is_empty() {
        warnings.push(
            "Past ability score choices are not recorded: the scores in the file are used as is"
                .to_string(),
        );
    }

    for o in &c.optional_features {
        // The sheet applies Agonizing Blast to Eldritch Blast by itself.
        if let Some(spell) = &o.chosen_spell
            && !spell.eq_ignore_ascii_case("Eldritch Blast")
        {
            warnings.push(format!(
                "The spell chosen for {} is not recorded: {spell}",
                o.feature.name
            ));
        }
    }

    let mut steps = Vec::new();
    let a = &c.abilities;
    let name = c.name.trim().to_string();

    // ── 1. Create with the primary class ──
    for (index, (k, class_id, subclass_id)) in classes.iter().enumerate() {
        if index == 0 {
            let skills: Vec<SkillGrant> = c
                .skills
                .iter()
                .filter_map(|s| {
                    canonical_skill(&s.skill).map(|skill| SkillGrant {
                        skill: skill.to_string(),
                        level: s.level,
                        source: s.source,
                        grant_key: None,
                    })
                })
                .collect();
            let create = CreateCharacterRequest {
                name: name.clone(),
                class_id: *class_id,
                race_id,
                subrace_id: None,
                background_id,
                strength: a.str,
                dexterity: a.dex,
                constitution: a.con,
                intelligence: a.int,
                wisdom: a.wis,
                charisma: a.cha,
                bonus_feat_id: None,
                background_feat_id,
                languages: (!c.languages.is_empty()).then(|| c.languages.clone()),
                skills: (!skills.is_empty()).then_some(skills),
                // Coins and notes are saved together at the end.
                gp: None,
                notes: None,
                size: c.size.as_deref().and_then(parse_size).map(String::from),
            };
            let mut step = PlanStep::new(
                "create character",
                Method::Post,
                "/characters",
                serde_json::to_value(&create).unwrap_or_default(),
            );
            step.creates_character = true;
            steps.push(step);
        } else {
            // The sheet already exists elsewhere, so its multiclass choice is
            // taken as is instead of being checked again.
            steps.push(PlanStep::new(
                format!("add class {}", k.class.name),
                Method::Post,
                "/characters/{id}/classes",
                json!({ "class_id": class_id, "ignore_prerequisites": true }),
            ));
        }

        // ── 2. Set the level and subclass ──
        // HP comes from the file (step 6), so there is no need to level up one
        // level at a time.
        steps.push(PlanStep::new(
            format!("set {} level {}", k.class.name, k.level),
            Method::Patch,
            format!("/characters/{{id}}/classes/{class_id}"),
            json!({ "level": k.level, "subclass_id": subclass_id }),
        ));
    }

    // Creating the character adds the background feat without an ability, and
    // no endpoint edits a feat. Replace it, so that it is not listed twice.
    if let Some(feat_id) = background_feat_id
        && let Some(ability) = c
            .background_feat
            .as_ref()
            .and_then(|f| f.chosen_ability.as_ref())
    {
        steps.push(PlanStep::new(
            "replace background feat",
            Method::Delete,
            format!("/characters/{{id}}/feats/{feat_id}"),
            json!({}),
        ));
        steps.push(PlanStep::new(
            "set background feat ability",
            Method::Post,
            "/characters/{id}/feats",
            json!({
                "feat_id": feat_id,
                "chosen_ability": ability,
                "source_type": "background",
            }),
        ));
    }

    for (feat_id, f) in &extra_feats {
        steps.push(PlanStep::new(
            format!("add feat {}", f.feat.feat.name),
            Method::Post,
            "/characters/{id}/feats",
            json!({
                "feat_id": feat_id,
                "chosen_ability": f.feat.chosen_ability,
                "source_type": f.source_type(),
            }),
        ));
    }

    // The request replaces the whole set, so every class goes in at once.
    let options: Vec<_> = option_picks
        .iter()
        .flat_map(|(class_id, picks)| {
            let class = catalog.classes.iter().find(|x| x.id == *class_id);
            let level = classes
                .iter()
                .find(|(_, id, _)| id == class_id)
                .map_or(1, |(k, _, _)| k.level);
            let levels = class.map_or_else(
                || vec![level; picks.len()],
                |class| option_levels(class, level, picks),
            );
            picks.iter().zip(levels).map(move |(f, gained)| {
                json!({
                    "optional_feature_id": f.id,
                    "class_id": class_id,
                    "gained_at_level": gained,
                })
            })
        })
        .collect();
    if !options.is_empty() {
        steps.push(PlanStep::new(
            "set class options",
            Method::Put,
            "/characters/{id}/optional-features",
            json!({ "features": options }),
        ));
    }

    // ── 3. Spells and the lineage, which adds its own spells ──
    for s in &spells {
        steps.push(PlanStep::new(
            format!("add spell {}", s.spell_id),
            Method::Post,
            "/characters/{id}/spells",
            s.body(),
        ));
    }
    if let (Some(l), Some(id)) = (&c.race_lineage, lineage_id) {
        steps.push(PlanStep::new(
            "set race lineage",
            Method::Post,
            "/characters/{id}/race-lineage",
            json!({
                "race_lineage_id": id,
                "spellcasting_ability": l.spellcasting_ability,
                "chosen_cantrip_name": l.chosen_cantrip_name,
            }),
        ));
    }

    // ── 4. Inventory ──
    for (item_id, i) in &items {
        steps.push(PlanStep::new(
            format!("add item {}", i.item.name),
            Method::Post,
            "/characters/{id}/inventory",
            json!({
                "item_id": item_id,
                "quantity": i.quantity,
                "is_equipped": i.is_equipped,
                "is_attuned": i.is_attuned,
                "notes": i.notes,
            }),
        ));
    }

    // ── 5. Tools and weapons ──
    for t in &c.tools {
        steps.push(PlanStep::new(
            format!("add tool {}", t.name),
            Method::Post,
            "/characters/{id}/proficiencies",
            json!({ "category": "tool", "name": t.name, "source": t.source }),
        ));
    }

    for w in &c.weapon_proficiencies {
        steps.push(PlanStep::new(
            format!("add weapon {}", w.name),
            Method::Post,
            "/characters/{id}/proficiencies",
            json!({ "category": "weapon", "name": w.name, "source": w.source }),
        ));
    }
    if !c.weapon_masteries.is_empty() {
        // `mastery_name` holds the weapon, not the mastery property.
        let masteries: Vec<_> = c
            .weapon_masteries
            .iter()
            .map(|m| json!({ "mastery_name": m.weapon, "source_level": 1 }))
            .collect();
        steps.push(PlanStep::new(
            "set weapon masteries",
            Method::Put,
            "/characters/{id}/weapon-masteries",
            json!({ "masteries": masteries }),
        ));
    }

    // ── 6. HP, coins, notes ──
    // No class_id here: with it, the backend would reset the primary class to
    // the level implied by XP.
    let (hp, coins) = (&c.hit_points, &c.coins);
    steps.push(PlanStep::new(
        "save hit points, coins and notes",
        Method::Put,
        "/characters/{id}",
        json!({
            "name": name,
            "experience_pts": c.experience_pts,
            "race_id": race_id,
            "background_id": background_id,
            "str": a.str, "dex": a.dex, "con": a.con,
            "int": a.int, "wis": a.wis, "cha": a.cha,
            "max_hp": hp.max_hp,
            "current_hp": hp.current_hp,
            "temp_hp": hp.temp_hp,
            "inspiration": c.inspiration,
            "death_saves_successes": c.death_saves.successes,
            "death_saves_failures": c.death_saves.failures,
            "cp": coins.cp, "sp": coins.sp, "ep": coins.ep,
            "gp": coins.gp, "pp": coins.pp,
            "notes": c.notes,
        }),
    ));

    // ── 7. Spent hit dice ──
    for d in c.hit_dice.iter().filter(|d| d.expended > 0) {
        steps.push(PlanStep::new(
            format!("set spent d{}", d.die_size),
            Method::Patch,
            format!("/characters/{{id}}/hit-dice/{}", d.die_size),
            json!({ "expended": d.expended }),
        ));
    }

    let class_line = classes
        .iter()
        .map(|(k, _, _)| match &k.subclass {
            Some(s) => format!("{} {} ({})", k.class.name, k.level, s.short_name),
            None => format!("{} {}", k.class.name, k.level),
        })
        .collect::<Vec<_>>()
        .join(" / ");
    let origin_line = [
        c.race_lineage
            .as_ref()
            .map(|l| l.lineage_name.as_str())
            .or(c.race.as_ref().map(|r| r.name.as_str())),
        c.background.as_ref().map(|b| b.name.as_str()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let from_lineage = c
        .spells
        .iter()
        .filter(|s| {
            s.source == Some(SpellSource::Species)
                && lineage_spells
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&s.spell.name))
        })
        .count();
    let mut summary = vec![format!("{name}: {class_line}")];
    if !origin_line.is_empty() {
        summary.push(origin_line);
    }
    summary.push(format!(
        "HP {}/{}, {} spells, {} items, {} skills",
        hp.current_hp,
        hp.max_hp,
        spells.len() + from_lineage,
        items.len(),
        c.skills.len()
    ));
    if !c.optional_features.is_empty() {
        let names: Vec<_> = c
            .optional_features
            .iter()
            .map(|o| o.feature.name.as_str())
            .collect();
        summary.push(format!("Class options: {}", names.join(", ")));
    }

    Ok(PreparedImport {
        name,
        plan: SubmissionPlan {
            steps,
            skipped: warnings.clone(),
        },
        summary,
        warnings,
    })
}

// ── Running an import ─────────────────────────────────────────────────────────

impl Core {
    /// Read an import file and look up what it names on the server. Nothing is
    /// created yet; the errors are ready to show to the player.
    pub fn prepare_import(&mut self, text: &str) -> Result<PreparedImport, Vec<String>> {
        let character = parse(text)?;

        // Ids must come from the server the character is created on, never from
        // the offline cache.
        self.fetch_compendium_data();
        if self.is_offline {
            return Err(vec![
                "Cannot load the compendium. Check that the server is running.".to_string(),
            ]);
        }
        resolve(self, &character)
    }

    /// Create the character of a prepared import. Its id is `None` when the
    /// server's answer had no usable one.
    pub fn run_import(&mut self, prepared: &PreparedImport) -> Result<Option<Uuid>, Vec<String>> {
        let outcome = execute_plan(
            &prepared.plan,
            &mut ApiPlanExecutor {
                rt: &self.rt,
                client: &self.client,
            },
        );

        match outcome {
            RunOutcome::Success { character_id } => {
                tracing::info!("character imported: {character_id}");
                Ok(character_id.parse().ok())
            }
            RunOutcome::Failed {
                character_id,
                step_name,
                error,
                ..
            } => {
                let message = error.display(&step_name);
                tracing::error!("import failed: {message}");
                // Only the character this import just created is removed, so a
                // retry does not leave a half-filled copy behind.
                let cleanup = match character_id.map(|id| id.parse()) {
                    None => "Nothing was created.".to_string(),
                    Some(Ok(id)) => match self.rt.block_on(self.client.delete_character(id)) {
                        Ok(()) => "The unfinished character was removed.".to_string(),
                        Err(e) => format!("The unfinished character could not be removed: {e}"),
                    },
                    Some(Err(_)) => "The unfinished character could not be removed.".to_string(),
                };
                Err(vec![message, cleanup])
            }
        }
    }
}

fn resolve(core: &Core, c: &ImportCharacter) -> Result<PreparedImport, Vec<String>> {
    let mut class_details = Vec::new();
    for k in c.classes.iter().filter(|k| k.subclass.is_some()) {
        // An unknown class is reported by `prepare`.
        if let Some(class) = find_class(&core.classes, &k.class) {
            let detail = core
                .rt
                .block_on(
                    core.client
                        .get_class_detail(&class.name, &class.source_slug),
                )
                .map_err(|e| vec![format!("Cannot load class {}: {e}", class.name)])?;
            class_details.push(detail);
        }
    }

    let race = c.race.as_ref().and_then(|r| find_race(&core.races, r));
    let lineages = match (race, &c.race_lineage) {
        (Some(race), Some(_)) => core
            .rt
            .block_on(core.client.get_race_lineages(race.id))
            .map_err(|e| vec![format!("Cannot load lineages of {}: {e}", race.name)])?,
        _ => Vec::new(),
    };

    prepare(
        c,
        &ImportCatalog {
            classes: &core.classes,
            class_details: &class_details,
            races: &core.races,
            lineages: &lineages,
            backgrounds: &core.backgrounds,
            feats: &core.all_feats,
            optional_features: &core.optional_features,
            spells: &core.all_spells,
            items: &core.all_items,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn file(character: Value) -> String {
        json!({ "format": IMPORT_FORMAT, "version": IMPORT_VERSION, "character": character })
            .to_string()
    }

    fn sample() -> Value {
        json!({
            "name": "Biru",
            "race": { "name": "Elf", "source_slug": "XPHB" },
            "race_lineage": { "lineage_name": "High Elf", "spellcasting_ability": "int",
                              "chosen_cantrip_name": "Prestidigitation" },
            "background": { "name": "Sage", "source_slug": "XPHB" },
            "background_feat": { "name": "Magic Initiate", "source_slug": "XPHB",
                                 "chosen_ability": "int" },
            "classes": [
                { "class": { "name": "Tactician", "source_slug": "TacticianR20" },
                  "subclass": { "short_name": "Scholar", "source_slug": "TacticianR20" },
                  "level": 3, "is_primary": false },
                { "class": { "name": "Wizard", "source_slug": "XPHB" },
                  "subclass": { "short_name": "Evoker", "source_slug": "XPHB" },
                  "level": 5, "is_primary": true }
            ],
            "abilities": { "str": 9, "dex": 16, "con": 19, "int": 20, "wis": 14, "cha": 16 },
            "hit_points": { "max_hp": 69, "current_hp": 60 },
            "hit_dice": [{ "die_size": 6, "expended": 2 }, { "die_size": 8 }],
            "coins": { "gp": 13 },
            "skills": [{ "skill": "Sleight_of_Hand", "level": "expertise", "source": "background" },
                       { "skill": "arcana" }],
            "tools": [{ "name": "Alchemist's Supplies" }],
            "weapon_proficiencies": [{ "name": "Rapier" }],
            "weapon_masteries": [{ "weapon": "Dagger", "mastery": "Nick" }],
            "spells": [
                { "name": "Shield", "source_slug": "XPHB", "is_prepared": false, "level": 1 },
                { "name": "Alarm", "source_slug": "XPHB", "is_prepared": false },
                { "name": "alarm", "source_slug": "XPHB", "is_prepared": true, "source": null },
                { "name": "Alarm", "source_slug": "XPHB", "source": "subclass",
                  "source_name": "Scholar" },
                { "name": "Detect Magic", "source_slug": "XPHB", "source": "species",
                  "source_name": "High Elf" },
                { "name": "Detect Magic", "source_slug": "XPHB", "source": null }
            ],
            "inventory": [{ "item": { "name": "Robe", "source_slug": "XPHB" } }]
        })
    }

    fn class(id: i32, name: &str, source: &str) -> Class {
        serde_json::from_value(json!({
            "id": id, "name": name, "source_slug": source, "hit_die": 8,
            "skill_choices": null, "starting_equipment": null
        }))
        .unwrap()
    }

    fn detail(class: &Class, subclass_id: i32, short_name: &str) -> ClassDetailResponse {
        serde_json::from_value(json!({
            "class": class, "features": [],
            "subclasses": [{ "features": [], "subclass": {
                "id": subclass_id, "name": short_name, "short_name": short_name,
                "source_slug": class.source_slug, "class_name": class.name,
                "class_source": class.source_slug, "unlock_level": 3 } }]
        }))
        .unwrap()
    }

    fn spell(id: i32, name: &str, source: &str) -> Spell {
        serde_json::from_value(json!({
            "id": id, "name": name, "source_id": 1, "source_slug": source,
            "level": 1, "school": "A"
        }))
        .unwrap()
    }

    struct Data {
        classes: Vec<Class>,
        details: Vec<ClassDetailResponse>,
        races: Vec<Race>,
        lineages: Vec<RaceLineage>,
        backgrounds: Vec<Background>,
        feats: Vec<Feat>,
        optional_features: Vec<OptionalFeature>,
        spells: Vec<Spell>,
        items: Vec<Item>,
    }

    impl Data {
        fn new() -> Self {
            let classes = vec![
                class(1, "Wizard", "PHB"),
                class(2, "Wizard", "XPHB"),
                class(3, "Tactician", "TacticianR20"),
            ];
            Self {
                details: vec![
                    detail(&classes[1], 20, "Evoker"),
                    detail(&classes[2], 30, "Scholar"),
                ],
                classes,
                races: serde_json::from_value(json!([{ "id": 4, "name": "Elf", "source_id": 1,
                    "source_slug": "XPHB", "size": [], "speed": 30, "ability_bonuses": [],
                    "trait_tags": [] }]))
                .unwrap(),
                lineages: serde_json::from_value(json!([{ "id": 5, "race_id": 4, "source_id": 1,
                    "lineage_name": "High Elf", "lineage_type": "elven_lineage",
                    "spell_data": { "cantrip": "Prestidigitation", "level_3_spell": "Detect Magic",
                                    "level_5_spell": "Misty Step" } }]))
                .unwrap(),
                backgrounds: serde_json::from_value(json!([{ "id": 6, "name": "Sage",
                    "source_id": 1, "source_slug": "XPHB" }]))
                .unwrap(),
                feats: serde_json::from_value(json!([{ "id": 7, "name": "Magic Initiate",
                    "source_id": 1, "source_slug": "XPHB", "entries": [], "has_uses": false }]))
                .unwrap(),
                optional_features: Vec::new(),
                spells: vec![
                    spell(10, "Shield", "PHB"),
                    spell(11, "Shield", "XPHB"),
                    spell(12, "Alarm", "XPHB"),
                    spell(14, "Detect Magic", "XPHB"),
                ],
                items: serde_json::from_value(json!([{ "id": 13, "name": "Robe",
                    "source_id": 1, "source_slug": "XPHB" }]))
                .unwrap(),
            }
        }

        fn catalog(&self) -> ImportCatalog<'_> {
            ImportCatalog {
                classes: &self.classes,
                class_details: &self.details,
                races: &self.races,
                lineages: &self.lineages,
                backgrounds: &self.backgrounds,
                feats: &self.feats,
                optional_features: &self.optional_features,
                spells: &self.spells,
                items: &self.items,
            }
        }
    }

    fn step<'a>(p: &'a PreparedImport, name: &str) -> &'a PlanStep {
        p.plan
            .steps
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no step {name:?}"))
    }

    fn position(p: &PreparedImport, name: &str) -> usize {
        p.plan.steps.iter().position(|s| s.name == name).unwrap()
    }

    #[test]
    fn plan_creates_primary_class_first_and_keeps_every_level() {
        let data = Data::new();
        let p = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap();

        // Tactician is listed first in the file, but Wizard is primary.
        let create = &p.plan.steps[0];
        assert!(create.creates_character);
        assert_eq!(create.body["class_id"], 2);
        assert_eq!(create.body["race_id"], 4);
        assert_eq!(create.body["background_feat_id"], 7);
        assert_eq!(create.body["skills"][0]["skill"], "sleight of hand");
        assert_eq!(create.body["skills"][0]["level"], "expertise");
        assert_eq!(create.body["skills"][1]["source"], "manual");

        let wizard = step(&p, "set Wizard level 5");
        assert_eq!(wizard.path, "/characters/{id}/classes/2");
        assert_eq!(wizard.body, json!({ "level": 5, "subclass_id": 20 }));
        let tactician = step(&p, "set Tactician level 3");
        assert_eq!(tactician.path, "/characters/{id}/classes/3");
        assert_eq!(tactician.body, json!({ "level": 3, "subclass_id": 30 }));
        assert!(position(&p, "add class Tactician") < position(&p, "set Tactician level 3"));
    }

    #[test]
    fn final_put_has_hp_and_coins_but_never_class_id() {
        let data = Data::new();
        let p = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap();
        let put = step(&p, "save hit points, coins and notes");
        assert_eq!(put.method, Method::Put);
        assert_eq!(put.body["max_hp"], 69);
        assert_eq!(put.body["current_hp"], 60);
        assert_eq!(put.body["gp"], 13);
        // With class_id the backend resets the class to the level implied by XP.
        assert!(put.body.get("class_id").is_none());
        assert_eq!(step(&p, "set spent d6").body, json!({ "expended": 2 }));
        assert!(!p.plan.steps.iter().any(|s| s.name == "set spent d8"));
    }

    #[test]
    fn spells_keep_one_row_per_source() {
        let data = Data::new();
        let p = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap();
        let sent = |id: i32| -> Vec<&Value> {
            p.plan
                .steps
                .iter()
                .filter(|s| s.path.ends_with("/spells") && s.body["spell_id"] == id)
                .map(|s| &s.body)
                .collect()
        };

        // The two Alarms without a source are one row, the Scholar's is another.
        assert_eq!(
            sent(12),
            [
                &json!({ "spell_id": 12, "is_prepared": true }),
                &json!({ "spell_id": 12, "is_prepared": false,
                         "source_type": "subclass", "source_class_id": 3 }),
            ]
        );
        // The lineage adds its own Detect Magic, so only the other one is sent.
        assert_eq!(sent(14), [&json!({ "spell_id": 14, "is_prepared": false })]);
        // The XPHB Shield, not the PHB one.
        assert!(sent(10).is_empty());
        assert_eq!(sent(11).len(), 1);
        assert!(p.warnings.iter().any(|w| w.ends_with("saved once: alarm")));
        assert!(p.summary[2].contains("5 spells"), "{}", p.summary[2]);
    }

    #[test]
    fn species_spells_the_lineage_does_not_grant_are_sent() {
        let data = Data::new();
        let mut c = sample();
        c.as_object_mut().unwrap().remove("race_lineage");
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        assert!(
            p.plan
                .steps
                .iter()
                .any(|s| s.body["spell_id"] == 14 && s.body["source_type"] == "species")
        );
    }

    #[test]
    fn unknown_spell_source_name_is_reported() {
        let data = Data::new();
        let mut c = sample();
        c["spells"][3]["source_name"] = json!("Schola");
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        assert!(
            p.warnings
                .iter()
                .any(|w| w.contains("unknown source_name: Alarm"))
        );
    }

    #[test]
    fn weapons_and_masteries_are_saved() {
        let data = Data::new();
        let p = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap();
        assert_eq!(
            step(&p, "add weapon Rapier").body,
            json!({ "category": "weapon", "name": "Rapier", "source": "manual" })
        );
        let masteries = step(&p, "set weapon masteries");
        assert_eq!(masteries.method, Method::Put);
        assert_eq!(
            masteries.body,
            json!({ "masteries": [{ "mastery_name": "Dagger", "source_level": 1 }] })
        );
        assert!(!p.warnings.iter().any(|w| w.contains("masteries")));
    }

    #[test]
    fn background_feat_is_replaced_to_store_its_ability() {
        let data = Data::new();
        let p = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap();
        let removed = step(&p, "replace background feat");
        assert_eq!(removed.method, Method::Delete);
        assert_eq!(removed.path, "/characters/{id}/feats/7");
        assert_eq!(
            step(&p, "set background feat ability").body,
            json!({ "feat_id": 7, "chosen_ability": "int", "source_type": "background" })
        );
        assert!(
            position(&p, "replace background feat") < position(&p, "set background feat ability")
        );

        let mut c = sample();
        c["background_feat"]["chosen_ability"] = json!(null);
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        assert!(!p.plan.steps.iter().any(|s| s.path.contains("/feats")));
    }

    #[test]
    fn missing_core_references_are_all_reported() {
        let mut data = Data::new();
        data.classes.remove(2);
        data.backgrounds.clear();
        data.details[0].subclasses.clear();
        let errors = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap_err();
        assert_eq!(
            errors,
            [
                "Background not found: Sage (XPHB)",
                "Subclass not found: Evoker (XPHB) for Wizard",
                "Class not found: Tactician (TacticianR20)",
            ]
        );
    }

    #[test]
    fn missing_spells_and_items_only_warn() {
        let mut data = Data::new();
        data.spells.clear();
        data.items.clear();
        let p = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap();
        assert!(p.warnings.iter().any(|w| w.contains("Shield (XPHB)")));
        assert!(p.warnings.iter().any(|w| w.contains("Robe (XPHB)")));
        assert!(!p.plan.steps.iter().any(|s| s.path.ends_with("/spells")));
    }

    #[test]
    fn subclass_below_its_unlock_level_is_an_error() {
        let data = Data::new();
        let mut c = sample();
        c["classes"][0]["level"] = json!(2);
        let errors = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap_err();
        assert_eq!(errors, ["Scholar needs Tactician level 3"]);
    }

    #[test]
    fn parse_rejects_other_files() {
        assert!(parse("not json").unwrap_err()[0].contains("Not a character import file"));
        assert!(parse(r#"{"class":[]}"#).is_err());
        let other = json!({ "format": "x", "version": 1, "character": {} }).to_string();
        assert!(parse(&other).unwrap_err()[0].contains("Unknown format"));
        let newer = json!({ "format": IMPORT_FORMAT, "version": 2, "character": {} }).to_string();
        assert!(parse(&newer).unwrap_err()[0].contains("Version 2"));
    }

    #[test]
    fn parse_reports_every_invalid_value() {
        let mut c = sample();
        c["name"] = json!("  ");
        c["classes"][0]["is_primary"] = json!(true);
        c["classes"][0]["level"] = json!(16);
        c["abilities"]["int"] = json!(31);
        c["hit_points"]["current_hp"] = json!(70);
        c["coins"]["gp"] = json!(-1);
        c["skills"][0]["skill"] = json!("cooking");
        c["inventory"][0]["quantity"] = json!(0);
        assert_eq!(parse(&file(c)).unwrap_err().len(), 8);
    }

    /// A single-class character with class options and no lineage.
    fn warlock() -> (Data, Value) {
        let mut data = Data::new();
        let mut warlock = class(9, "Warlock", "XPHB");
        warlock.class_table = serde_json::from_value(json!([{
            "colLabels": ["Invocations"],
            "rows": [[1], [3], [3], [3], [5]]
        }]))
        .unwrap();
        data.details.push(detail(&warlock, 90, "Fiend"));
        data.classes.push(warlock);
        data.races.extend(
            serde_json::from_value::<Vec<Race>>(json!([{ "id": 84, "name": "Human",
                "source_id": 1, "source_slug": "XPHB", "size": ["S", "M"], "speed": 30,
                "ability_bonuses": [], "trait_tags": [] }]))
            .unwrap(),
        );
        for (id, name) in [(8, "Alert"), (9, "Savage Attacker")] {
            data.feats.push(
                serde_json::from_value(json!({ "id": id, "name": name, "source_id": 1,
                    "source_slug": "XPHB", "entries": [], "has_uses": false }))
                .unwrap(),
            );
        }
        for (id, name, source, level) in [
            (1, "Armor of Shadows", "PHB", 0),
            (2, "Armor of Shadows", "XPHB", 0),
            (3, "Agonizing Blast", "XPHB", 2),
            (4, "Eldritch Smite", "XPHB", 5),
        ] {
            data.optional_features.push(
                serde_json::from_value(json!({ "id": id, "name": name, "source_slug": source,
                    "feature_type": "EI", "entries": [],
                    "prerequisite": [{ "level": { "level": level } }] }))
                .unwrap(),
            );
        }
        let option =
            |name: &str| json!({ "name": name, "source_slug": "XPHB", "class": "Warlock" });
        let c = json!({
            "name": "Hexer",
            "race": { "name": "Human", "source_slug": "XPHB" },
            "size": "Medium",
            "background_feat": { "name": "Savage Attacker", "source_slug": "XPHB" },
            "feats": [{ "name": "Alert", "source_slug": "XPHB", "source": "species" },
                      { "name": "Savage Attacker", "source_slug": "XPHB",
                        "source": "background" }],
            "classes": [{ "class": { "name": "Warlock", "source_slug": "XPHB" },
                          "subclass": { "short_name": "Fiend", "source_slug": "XPHB" },
                          "level": 5, "is_primary": true }],
            "abilities": { "str": 15, "dex": 17, "con": 15, "int": 13, "wis": 12, "cha": 17 },
            "optional_features": [option("Eldritch Smite"), option("Agonizing Blast"),
                                  option("Armor of Shadows")],
            "hit_points": { "max_hp": 38, "current_hp": 38 },
            "spells": [
                { "name": "Shield", "source_slug": "XPHB", "is_prepared": true,
                  "source": "subclass", "source_name": "Fiend", "always_prepared": true },
                { "name": "Alarm", "source_slug": "XPHB", "is_prepared": true,
                  "source": "optional_feature", "source_name": "Armor of Shadows",
                  "always_prepared": true }
            ],
            "inventory": [{ "item": { "name": "Robe", "source_slug": "XPHB" } },
                          { "item": { "name": "Robe", "source_slug": "XPHB" } }]
        });
        (data, c)
    }

    #[test]
    fn class_options_are_saved_with_the_level_they_fit() {
        let (data, c) = warlock();
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        let options = step(&p, "set class options");
        assert_eq!(options.method, Method::Put);
        assert_eq!(options.path, "/characters/{id}/optional-features");
        assert_eq!(
            options.body["features"],
            json!([
                { "optional_feature_id": 4, "class_id": 9, "gained_at_level": 5 },
                { "optional_feature_id": 3, "class_id": 9, "gained_at_level": 2 },
                { "optional_feature_id": 2, "class_id": 9, "gained_at_level": 1 },
            ])
        );
        assert!(position(&p, "set Warlock level 5") < position(&p, "set class options"));
        assert!(
            !p.plan
                .steps
                .iter()
                .any(|s| s.path.ends_with("/race-lineage"))
        );
    }

    #[test]
    fn extra_feats_are_added_once_beside_the_background_feat() {
        let (data, c) = warlock();
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        assert_eq!(p.plan.steps[0].body["background_feat_id"], 9);
        let feats: Vec<_> = p
            .plan
            .steps
            .iter()
            .filter(|s| s.path.contains("/feats"))
            .map(|s| &s.body)
            .collect();
        assert_eq!(
            feats,
            [&json!({ "feat_id": 8, "chosen_ability": null, "source_type": "race" })]
        );
    }

    #[test]
    fn spells_are_saved_under_the_subclass_or_option_that_grants_them() {
        let (data, c) = warlock();
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        assert_eq!(
            step(&p, "add spell 11").body,
            json!({ "spell_id": 11, "is_prepared": true, "always_prepared": true,
                    "source_type": "subclass", "source_class_id": 9 })
        );
        assert_eq!(
            step(&p, "add spell 12").body,
            json!({ "spell_id": 12, "is_prepared": true, "always_prepared": true,
                    "source_type": "optional_feature", "source_optional_feature_id": 2 })
        );
        assert!(position(&p, "set class options") < position(&p, "add spell 12"));
        let robes = p.plan.steps.iter().filter(|s| s.name == "add item Robe");
        assert_eq!(robes.count(), 2);
    }

    #[test]
    fn choices_the_backend_cannot_store_are_reported() {
        let (data, mut c) = warlock();
        c["optional_features"][1]["chosen_spell"] = json!("Fire Bolt");
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
        assert!(p.warnings[0].contains("not recorded: Fire Bolt"));
    }

    #[test]
    fn the_size_is_saved_and_checked() {
        let (data, mut c) = warlock();
        let p = prepare(&parse(&file(c.clone())).unwrap(), &data.catalog()).unwrap();
        assert_eq!(p.plan.steps[0].body["size"], "Medium");
        c["size"] = json!("Enormous");
        let errors = parse(&file(c)).unwrap_err();
        assert!(errors[0].contains("unknown size \"Enormous\""));
    }

    #[test]
    fn a_spell_of_an_option_that_is_not_listed_is_saved_as_manual() {
        let (data, mut c) = warlock();
        c["spells"][1]["source_name"] = json!("Misty Visions");
        let p = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap();
        assert!(step(&p, "add spell 12").body.get("source_type").is_none());
        assert!(p.warnings.iter().any(|w| w.contains("unknown source_name")));
    }

    #[test]
    fn unknown_class_options_and_feats_are_errors() {
        let (data, mut c) = warlock();
        c["optional_features"][0]["name"] = json!("Eldritch Smit");
        c["optional_features"][1]["class"] = json!("Wizard");
        c["feats"][0]["name"] = json!("Alrt");
        let errors = prepare(&parse(&file(c)).unwrap(), &data.catalog()).unwrap_err();
        assert_eq!(
            errors,
            [
                "Feat not found: Alrt (XPHB)",
                "Class option not found: Eldritch Smit (XPHB)",
                "Agonizing Blast belongs to Wizard, which the character does not have",
            ]
        );
    }
}
