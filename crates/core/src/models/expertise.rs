//! Expertise-granting class features.
//!
//! A class feature can grant Expertise in a skill the character already has
//! proficiency in. The backend accepts this at creation time through the same
//! `skills` array (`level: "expertise"`), so no extra PATCH is needed
//! (`API_DOCUMENTATION.md`, `POST /characters` → `skills`).
//!
//! Only the Wizard Scholar feature is wired up today. The [`ExpertiseGrant`]
//! table below is the extension point: add an entry per feature and the picker,
//! planner and tests pick it up without touching call sites.

use crate::builder::submission::canonical_skill;

/// One class feature that lets the player pick a skill for Expertise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpertiseGrant {
    /// Class name as the API reports it (case-insensitive match).
    pub class_name: &'static str,
    /// Class level at which the feature unlocks.
    pub level: i32,
    /// Feature name, shown as the slot title.
    pub feature_name: &'static str,
    /// Skills the feature allows, canonical lowercase. Empty = any skill the
    /// character is already proficient in.
    pub allowed: &'static [&'static str],
    /// How many skills the feature lets the player upgrade.
    pub choose: usize,
}

/// Every expertise-granting feature the CLI knows about.
///
/// Only Wizard/Scholar is active. The commented entries record the intended
/// mapping for later work; adding one here is the whole change.
pub const EXPERTISE_GRANTS: &[ExpertiseGrant] = &[
    ExpertiseGrant {
        class_name: "Wizard",
        level: 2,
        feature_name: "Scholar",
        // `class-wizard.json` → Scholar: "Choose one of the following skills in
        // which you have proficiency: Arcana, History, Investigation, Medicine,
        // Nature, or Religion."
        allowed: &[
            "arcana",
            "history",
            "investigation",
            "medicine",
            "nature",
            "religion",
        ],
        choose: 1,
    },
    // Not implemented yet — listed so the mapping is recorded:
    //   Rogue L1   "Expertise"        allowed: [] (any proficient), choose 2
    //   Bard  L2   "Expertise"        allowed: [] (any proficient), choose 2
    //   Cleric L3  "Knowledge Domain" allowed: [] (any proficient), choose 2
    //   Ranger L2  "Deft Explorer"    allowed: [] (any proficient), choose 1
    //   Fighter L3/L10 "Tactician"    allowed: [] (any proficient), choose 1 each
];

/// Resolve the grant that applies to a class at a level, if any.
pub fn grant_for(class_name: &str, level: i32) -> Option<&'static ExpertiseGrant> {
    EXPERTISE_GRANTS
        .iter()
        .find(|g| g.class_name.eq_ignore_ascii_case(class_name) && level >= g.level)
}

/// Skills the player may choose: allowed list ∩ already proficient.
///
/// `proficient` holds display names from any source (class slots, species,
/// feats). Names are canonicalised first so casing and separators never matter.
/// An empty `allowed` list means "any proficient skill".
pub fn eligible_skills(grant: &ExpertiseGrant, proficient: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in proficient {
        let Some(lower) = canonical_skill(name) else {
            continue;
        };
        let permitted = grant.allowed.is_empty() || grant.allowed.contains(&lower);
        if permitted && !out.iter().any(|s| s == lower) {
            out.push(lower.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proficient() -> Vec<String> {
        vec![
            "Arcana".into(),
            "Investigation".into(),
            "Stealth".into(), // proficient but not a Scholar skill
        ]
    }

    #[test]
    fn scholar_only_offers_proficient_allowed_skills() {
        let grant = grant_for("Wizard", 2).expect("Scholar at level 2");
        let got = eligible_skills(grant, &proficient());
        assert_eq!(got, vec!["arcana", "investigation"]);
        assert!(!got.contains(&"stealth".to_string()), "not a Scholar skill");
    }

    #[test]
    fn empty_intersection_when_nothing_allowed_is_proficient() {
        let grant = grant_for("Wizard", 2).unwrap();
        let got = eligible_skills(grant, &["Stealth".into()]);
        assert!(got.is_empty(), "no allowed skill is proficient");
    }

    #[test]
    fn unproficient_allowed_skill_is_never_offered() {
        let grant = grant_for("Wizard", 2).unwrap();
        // Arcana is allowed but NOT proficient -> must not appear.
        let got = eligible_skills(grant, &["History".into()]);
        assert_eq!(got, vec!["history"]);
    }

    #[test]
    fn grant_is_inert_below_its_level() {
        assert!(grant_for("Wizard", 1).is_none());
        assert!(grant_for("Rogue", 2).is_none(), "Rogue not implemented yet");
    }
}
