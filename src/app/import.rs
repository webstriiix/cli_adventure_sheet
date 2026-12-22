//! Import a finished character from a JSON file.
//!
//! The file names everything by name + source slug, because database ids differ
//! between installations. [`parse`] reads and validates the file, and
//! [`prepare`] resolves the names against the compendium and builds a
//! [`SubmissionPlan`], the same kind of plan the builder runs. Both are pure:
//! no network, no file access.

use serde::Deserialize;
use serde_json::json;

use crate::app::submission::{Method, PlanStep, SubmissionPlan, canonical_skill};
use crate::models::character::{CreateCharacterRequest, SkillGrant, SkillLevel, SkillSource};
use crate::models::compendium::{
    Background, Class, ClassDetailResponse, Feat, Item, Race, RaceLineage, Spell,
};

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
pub struct ImportSpell {
    #[serde(flatten)]
    pub spell: NameRef,
    #[serde(default)]
    pub is_prepared: bool,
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
    pub background_feat: Option<NameRef>,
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
    /// Only counted, to tell the player they are not saved.
    #[serde(default)]
    weapon_masteries: Vec<serde_json::Value>,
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
    let background_feat_id = c.background_feat.as_ref().and_then(|r| {
        let id = catalog
            .feats
            .iter()
            .find(|x| r.matches(&x.name, x.source_slug.as_deref().unwrap_or("")))
            .map(|x| x.id);
        if id.is_none() {
            errors.push(format!("Feat not found: {r}"));
        }
        id
    });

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

    // The backend stores a spell once per character, but a sheet can list the
    // same spell from two sources.
    let mut spells: Vec<(i32, bool)> = Vec::new();
    let mut missing_spells = Vec::new();
    let mut repeated_spells = Vec::new();
    for s in &c.spells {
        let found = catalog
            .spells
            .iter()
            .find(|x| s.spell.matches(&x.name, &x.source_slug));
        match found {
            None => missing_spells.push(s.spell.to_string()),
            Some(x) => match spells.iter_mut().find(|(id, _)| *id == x.id) {
                Some((_, prepared)) => {
                    *prepared |= s.is_prepared;
                    repeated_spells.push(s.spell.name.clone());
                }
                None => spells.push((x.id, s.is_prepared)),
            },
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
    ] {
        if !names.is_empty() {
            warnings.push(format!("{label}: {}", names.join(", ")));
        }
    }
    if !c.weapon_masteries.is_empty() {
        warnings.push("Weapon masteries are not saved: the backend cannot store them".to_string());
    }
    if !c.asi_choices.is_empty() {
        warnings.push(
            "Past ability score choices are not recorded: the scores in the file are used as is"
                .to_string(),
        );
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

    // ── 3. Spells, then the lineage ──
    // The lineage grants spells of its own and tolerates ones the character
    // already has. Adding a spell twice is an error, so spells go first.
    for (spell_id, is_prepared) in &spells {
        steps.push(PlanStep::new(
            format!("add spell {spell_id}"),
            Method::Post,
            "/characters/{id}/spells",
            json!({ "spell_id": spell_id, "is_prepared": is_prepared }),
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

    // ── 5. Tools ──
    for t in &c.tools {
        steps.push(PlanStep::new(
            format!("add tool {}", t.name),
            Method::Post,
            "/characters/{id}/proficiencies",
            json!({ "category": "tool", "name": t.name, "source": t.source }),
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
    let mut summary = vec![format!("{name}: {class_line}")];
    if !origin_line.is_empty() {
        summary.push(origin_line);
    }
    summary.push(format!(
        "HP {}/{}, {} spells, {} items, {} skills",
        hp.current_hp,
        hp.max_hp,
        spells.len(),
        items.len(),
        c.skills.len()
    ));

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
            "background_feat": { "name": "Magic Initiate", "source_slug": "XPHB" },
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
            "weapon_masteries": [{ "weapon": "Dagger" }],
            "spells": [
                { "name": "Shield", "source_slug": "XPHB", "is_prepared": false, "level": 1 },
                { "name": "Alarm", "source_slug": "XPHB", "is_prepared": false },
                { "name": "alarm", "source_slug": "XPHB", "is_prepared": true }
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
                    "lineage_name": "High Elf", "lineage_type": "elven_lineage" }]))
                .unwrap(),
                backgrounds: serde_json::from_value(json!([{ "id": 6, "name": "Sage",
                    "source_id": 1, "source_slug": "XPHB" }]))
                .unwrap(),
                feats: serde_json::from_value(json!([{ "id": 7, "name": "Magic Initiate",
                    "source_id": 1, "source_slug": "XPHB", "entries": [], "has_uses": false }]))
                .unwrap(),
                spells: vec![
                    spell(10, "Shield", "PHB"),
                    spell(11, "Shield", "XPHB"),
                    spell(12, "Alarm", "XPHB"),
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
    fn repeated_spell_is_sent_once_and_before_the_lineage() {
        let data = Data::new();
        let p = prepare(&parse(&file(sample())).unwrap(), &data.catalog()).unwrap();
        let alarms: Vec<_> = p
            .plan
            .steps
            .iter()
            .filter(|s| s.body["spell_id"] == 12)
            .collect();
        assert_eq!(alarms.len(), 1);
        assert_eq!(alarms[0].body["is_prepared"], true);
        // The XPHB Shield, not the PHB one.
        assert!(!p.plan.steps.iter().any(|s| s.body["spell_id"] == 10));
        assert!(position(&p, "add spell 12") < position(&p, "set race lineage"));
        assert!(p.warnings.iter().any(|w| w.contains("saved once: alarm")));
        assert!(p.warnings.iter().any(|w| w.contains("Weapon masteries")));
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
}
