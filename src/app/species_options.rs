//! Choices of species: the size, and for species without a lineage list also
//! the Human's extra skill and Origin feat. Picks live in
//! `builder.grant_choices`.

use crate::app::App;
use crate::app::creature_size::race_sizes;
use crate::models::compendium::{Feat, Race};
use crate::models::grant_picker::GrantPicker;
use crate::ui::builder::{step_class, step_race};

const KEY_PREFIX: &str = "species:";
pub const SKILL_KEY: &str = "species:skills";
pub const FEAT_KEY: &str = "species:feat";
pub const SIZE_KEY: &str = "species:size";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeciesChoice {
    pub key: &'static str,
    pub label: &'static str,
    pub count: usize,
    pub options: Vec<String>,
    /// Picks that are still valid.
    pub picks: Vec<String>,
}

impl SpeciesChoice {
    pub fn is_complete(&self) -> bool {
        self.picks.len() >= self.count
    }
}

impl App {
    /// The chosen species, unless its choices come with a lineage.
    fn species_without_lineage(&self) -> Option<&Race> {
        if !self.builder.race_lineages.is_empty() || self.builder.race_lineage_id.is_some() {
            return None;
        }
        let id = self.builder.race_id?;
        self.races.iter().find(|r| r.id == id)
    }

    /// Feats the species may take: Origin feats for 2024, else every feat
    /// without a prerequisite.
    fn species_feats(&self, race: &Race) -> Vec<&Feat> {
        let is_2024 = race.source_slug.eq_ignore_ascii_case("XPHB");
        let in_2024 = |f: &Feat| f.source_slug.as_deref() == Some("XPHB");
        let mut feats: Vec<&Feat> = self
            .all_feats
            .iter()
            .filter(|f| {
                f.prerequisite.is_none()
                    && (in_2024(f) || !is_2024)
                    // A feat is only taken once; the background may grant one.
                    && Some(f.id) != self.builder.background_feat_id
            })
            .collect();
        feats.sort_by(|a, b| a.name.cmp(&b.name).then(in_2024(b).cmp(&in_2024(a))));
        feats.dedup_by(|a, b| a.name == b.name);
        feats
    }

    pub fn species_choices(&self) -> Vec<SpeciesChoice> {
        let race_id = self.builder.race_id;
        let Some(race) = self.races.iter().find(|r| Some(r.id) == race_id) else {
            return Vec::new();
        };
        // The lineage step asks for the other choices.
        let own_choices = self.species_without_lineage().is_some();
        let picked = |key: &str| {
            self.builder
                .grant_choices
                .get(key)
                .cloned()
                .unwrap_or_default()
        };
        let mut out = Vec::new();
        let skills = step_race::parse_race_skill_proficiencies(&race.skill_proficiencies);
        if own_choices && skills.needs_pick() {
            let own = picked(SKILL_KEY);
            let known = step_class::proficient_skill_names_pub(self);
            let options: Vec<String> = step_class::ALL_STANDARD_SKILLS
                .iter()
                .filter(|s| {
                    let allowed = skills.from.is_empty()
                        || skills.from.iter().any(|f| f.eq_ignore_ascii_case(s));
                    let taken = known.iter().any(|k| k.eq_ignore_ascii_case(s));
                    allowed && (!taken || own.iter().any(|o| o == *s))
                })
                .map(|s| s.to_string())
                .collect();
            out.push((SKILL_KEY, "Skill", skills.count, options, own));
        }
        // The 2014 Human only gets a feat under the variant rule.
        let is_2014_human = race.name == "Human" && race.source_slug.eq_ignore_ascii_case("PHB");
        if own_choices && race.grants_bonus_feat && !is_2014_human {
            let feats = self.species_feats(race);
            let options = feats.iter().map(|f| f.name.clone()).collect();
            let label = if race.source_slug.eq_ignore_ascii_case("XPHB") {
                "Origin Feat"
            } else {
                "Feat"
            };
            out.push((FEAT_KEY, label, 1, options, picked(FEAT_KEY)));
        }
        let sizes = race_sizes(race);
        if sizes.len() > 1 {
            let options = sizes.into_iter().map(String::from).collect();
            out.push((SIZE_KEY, "Size", 1, options, picked(SIZE_KEY)));
        }
        out.into_iter()
            .map(|(key, label, count, options, mut picks)| {
                picks.retain(|p| options.contains(p));
                SpeciesChoice {
                    key,
                    label,
                    count: count.min(options.len()),
                    options,
                    picks,
                }
            })
            .collect()
    }

    pub fn open_species_picker(&mut self, choice: SpeciesChoice) {
        let picker = GrantPicker {
            grant_key: Some(choice.key.to_string()),
            choice_type: "species".to_string(),
            title: choice.label.to_string(),
            required_count: choice.count,
            options: choice.options,
            selected: choice.picks,
            cursor: 0,
            search: String::new(),
        };
        self.builder.active_grant_picker = Some(picker.with_cursor_on_selection());
    }

    /// Set the feat sent on creation from the pick (also after loading a draft).
    pub fn sync_species_feat(&mut self) {
        let pick = self
            .builder
            .grant_choices
            .get(FEAT_KEY)
            .and_then(|p| p.first());
        let feat = pick.and_then(|name| {
            let id = self.builder.race_id?;
            let race = self.races.iter().find(|r| r.id == id)?;
            let feats = self.species_feats(race);
            feats.iter().find(|f| f.name == *name).map(|f| f.id)
        });
        self.builder.bonus_feat_id = feat;
    }

    pub fn clear_species_choices(&mut self) {
        self.builder
            .grant_choices
            .retain(|key, _| !key.starts_with(KEY_PREFIX));
        self.builder.bonus_feat_id = None;
    }

    /// Rules text of a species feat shown in the picker.
    pub fn species_feat_description(&self, name: &str) -> Option<String> {
        let race = self.species_without_lineage()?;
        let feats = self.species_feats(race);
        let feat = feats.iter().find(|f| f.name == name)?;
        let entries = feat.entries.as_array()?;
        Some(
            entries
                .iter()
                .flat_map(crate::utils::clean_entry_to_lines)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(race: serde_json::Value) -> App {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut app = App::new(crate::client::ApiClient::new(), rt.handle().clone());
        let mut full = json!({
            "id": 1, "name": "Human", "source_id": 1, "source_slug": "XPHB", "size": ["M"],
            "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": true,
            "skill_proficiencies": [{"any": 1}]
        });
        full.as_object_mut()
            .unwrap()
            .extend(race.as_object().unwrap().clone());
        app.races = vec![serde_json::from_value(full).unwrap()];
        app.all_feats = [
            (1, "Alert", "XPHB", json!(null)),
            (2, "Tough", "XPHB", json!(null)),
            (3, "Tough", "PHB", json!(null)),
            (4, "Actor", "PHB", json!(null)),
            (5, "Grappler", "XPHB", json!([{"level": 4}])),
        ]
        .map(|(id, name, source, prerequisite)| {
            serde_json::from_value(json!({
                "id": id, "name": name, "source_id": 1, "source_slug": source,
                "prerequisite": prerequisite, "entries": ["Text"], "has_uses": false
            }))
            .unwrap()
        })
        .to_vec();
        app.builder.race_id = Some(1);
        app
    }

    fn pick(app: &mut App, key: &str, name: &str) {
        app.builder
            .grant_choices
            .insert(key.into(), vec![name.into()]);
        app.sync_species_feat();
    }

    #[test]
    fn human_chooses_a_new_skill_and_an_origin_feat() {
        let mut app = app(json!({}));
        app.builder.background_feat_id = Some(1);
        app.builder.skill_choices = vec!["Arcana".into()];
        let choices = app.species_choices();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].options.len(), 17);
        assert!(!choices[0].options.contains(&"Arcana".to_string()));
        assert_eq!(choices[1].options, ["Tough"]);

        pick(&mut app, SKILL_KEY, "Stealth");
        pick(&mut app, FEAT_KEY, "Tough");
        assert!(app.species_choices().iter().all(|c| c.is_complete()));
        assert_eq!(app.builder.bonus_feat_id, Some(2));
    }

    #[test]
    fn a_background_with_the_same_feat_reopens_the_choice() {
        let mut app = app(json!({}));
        pick(&mut app, FEAT_KEY, "Tough");
        app.builder.background_feat_id = Some(2);
        assert!(!app.species_choices()[1].is_complete());
        app.sync_species_feat();
        assert_eq!(app.builder.bonus_feat_id, None);
    }

    #[test]
    fn other_species_offer_only_what_they_grant() {
        // The 2014 Human has no choice without the variant rule.
        let phb = json!({"source_slug": "PHB", "skill_proficiencies": null});
        assert!(app(phb).species_choices().is_empty());
        // Two skills from a list, and no feat.
        let kenku = json!({
            "name": "Kenku", "source_slug": "VGM", "grants_bonus_feat": false,
            "skill_proficiencies": [{"choose": {"from": ["acrobatics", "stealth", "deception"], "count": 2}}]
        });
        let choices = app(kenku).species_choices();
        assert_eq!((choices.len(), choices[0].count), (1, 2));
        assert_eq!(choices[0].options, ["Acrobatics", "Deception", "Stealth"]);
        // Older species may take any feat without a prerequisite.
        let custom = json!({"name": "Custom Lineage", "source_slug": "TCE"});
        assert_eq!(
            app(custom).species_choices()[1].options,
            ["Actor", "Alert", "Tough"]
        );
        // With a lineage list the lineage flow asks instead.
        let mut elf = app(json!({"name": "Elf"}));
        elf.builder.race_lineage_id = Some(1);
        assert!(elf.species_choices().is_empty());
    }

    #[test]
    fn a_species_with_several_sizes_asks_for_one() {
        let mut app = app(json!({"size": ["S", "M"]}));
        let choices = app.species_choices();
        assert_eq!(choices[2].label, "Size");
        assert_eq!(choices[2].options, ["Small", "Medium"]);
        pick(&mut app, SIZE_KEY, "Medium");
        assert!(app.species_choices()[2].is_complete());

        // The lineage flow does not ask for the size, so it stays here.
        app.builder.race_lineage_id = Some(1);
        let keys: Vec<_> = app.species_choices().iter().map(|c| c.key).collect();
        assert_eq!(keys, [SIZE_KEY]);
    }

    #[test]
    fn the_skill_counts_as_known_until_the_species_changes() {
        let mut app = app(json!({}));
        pick(&mut app, SKILL_KEY, "Stealth");
        let known = step_class::proficient_skill_names_pub(&app);
        assert!(known.iter().any(|k| k.eq_ignore_ascii_case("stealth")));
        app.clear_species_choices();
        assert!(!app.builder.grant_choices.contains_key(SKILL_KEY));
    }
}
