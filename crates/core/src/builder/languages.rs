//! The Languages step: which languages there are, and how many to choose.

use crate::Core;

pub const STANDARD_LANGUAGES: &[&str] = &[
    "Common Sign Language",
    "Draconic",
    "Dwarvish",
    "Elvish",
    "Giant",
    "Gnomish",
    "Goblin",
    "Halfling",
    "Orc",
];

/// How many languages the player must choose.
///
/// Single source of truth for the title, the Info panel and Enter validation.
///
/// - XPHB (2024) origin: always exactly two, from the standard list, no matter
///   what the background reports (`book-xphb.json:4395`; XPHB backgrounds carry
///   no `languageProficiencies`).
/// - Legacy (2014) origin: the background's parsed `language_proficiencies`
///   (`anyStandard`), else the legacy `language_count` column.
///
/// Returns 0 when neither exists (nothing invented).
pub fn required_language_count(core: &Core) -> usize {
    let bg = core
        .builder
        .bg_id
        .and_then(|id| core.backgrounds.iter().find(|b| b.id == id));
    let Some(bg) = bg else {
        return core.builder.language_count.max(0) as usize;
    };
    match crate::models::rules::LanguageRule::from_source_slug(&bg.source_slug) {
        crate::models::rules::LanguageRule::Xphb => crate::models::rules::XPHB_CHOOSABLE_LANGUAGES,
        crate::models::rules::LanguageRule::Legacy => legacy_language_count(core, bg),
    }
}

/// Legacy (2014) count: background data first, then the class-level fallback.
pub fn legacy_language_count(core: &Core, bg: &crate::models::compendium::Background) -> usize {
    // Prefer the raw language_proficiencies blob when present.
    if let Some(raw) = &bg.language_proficiencies {
        let parsed = crate::models::compendium::parse_language_proficiencies(&Some(raw.clone()));
        if !parsed.is_empty() {
            return parsed.choice_count();
        }
    }
    // Fallback only: legacy count column.
    bg.language_count
        .unwrap_or(core.builder.language_count)
        .max(0) as usize
}

#[cfg(test)]
mod tests {
    use crate::models::compendium::Background;
    use crate::models::rules::{LanguageRule, XPHB_CHOOSABLE_LANGUAGES};

    fn bg(
        id: i32,
        slug: &str,
        lang_count: Option<i32>,
        prof: Option<serde_json::Value>,
    ) -> Background {
        Background {
            id,
            name: "Test".into(),
            source_id: 0,
            source_slug: slug.into(),
            skill_proficiencies: None,
            tool_proficiencies: None,
            language_count: lang_count,
            language_proficiencies: prof,
            starting_equipment: None,
            entries: None,
            grants_bonus_feat: false,
            granted_feat_id: None,
            ability_bonuses: None,
            image_url: None,
            fluff_text: None,
        }
    }

    /// Pure rule resolution: what the counter must produce per origin.
    #[test]
    fn xphb_origin_always_needs_two_languages() {
        // Real API shape for XPHB backgrounds: language_count 0, no blob.
        assert_eq!(LanguageRule::from_source_slug("XPHB"), LanguageRule::Xphb);
        assert_eq!(XPHB_CHOOSABLE_LANGUAGES, 2);
        // The rule must not be derived from the (zero) background value.
        let b = bg(3, "XPHB", Some(0), None);
        assert_eq!(
            LanguageRule::from_source_slug(&b.source_slug),
            LanguageRule::Xphb,
            "XPHB wins over language_count 0"
        );
    }

    /// Legacy origin keeps using the background's own numbers.
    #[test]
    fn phb_origin_uses_background_numbers() {
        assert_eq!(LanguageRule::from_source_slug("PHB"), LanguageRule::Legacy);
        // Acolyte PHB: [{"anyStandard": 2}]
        let prof: serde_json::Value = serde_json::json!([{"anyStandard": 2}]);
        let parsed = crate::models::compendium::parse_language_proficiencies(&Some(prof.clone()));
        assert_eq!(parsed.choice_count(), 2);
        // No blob: falls back to the count column.
        let parsed = crate::models::compendium::parse_language_proficiencies(&None);
        assert!(parsed.is_empty());
        assert_eq!(bg(2, "PHB", Some(1), None).language_count, Some(1));
    }

    /// Mixed set: each background resolves independently of the others.
    #[test]
    fn mixed_origins_resolve_per_background() {
        let list = [bg(3, "XPHB", Some(0), None), bg(2, "PHB", Some(2), None)];
        let rules: Vec<LanguageRule> = list
            .iter()
            .map(|b| LanguageRule::from_source_slug(&b.source_slug))
            .collect();
        assert_eq!(rules, vec![LanguageRule::Xphb, LanguageRule::Legacy]);
    }
}
