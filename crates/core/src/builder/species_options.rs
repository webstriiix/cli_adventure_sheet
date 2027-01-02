//! Choices of species: the size, and for species without a lineage list also
//! the Human's extra skill and Origin feat. Picks live in
//! `builder.grant_choices`.

use crate::Core;
use crate::builder::feat_choices::FeatSource;
use crate::builder::{class, species};
use crate::models::compendium::{Feat, Race};
use crate::models::grant_picker::GrantPicker;
use crate::sheet::creature_size::race_sizes;

const KEY_PREFIX: &str = "species:";
pub const SKILL_KEY: &str = "species:skills";
pub const FEAT_KEY: &str = "species:feat";
pub const SIZE_KEY: &str = "species:size";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeciesChoice {
    /// A grant key: one of the species keys, or a feat choice's key.
    pub key: String,
    pub label: String,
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

impl Core {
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
        let skills = species::parse_race_skill_proficiencies(&race.skill_proficiencies);
        if own_choices && skills.needs_pick() {
            let own = picked(SKILL_KEY);
            let known = class::proficient_skill_names(self);
            let options: Vec<String> = class::ALL_STANDARD_SKILLS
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
        let mut choices: Vec<SpeciesChoice> = out
            .into_iter()
            .map(|(key, label, count, options, mut picks)| {
                picks.retain(|p| options.contains(p));
                SpeciesChoice {
                    key: key.to_string(),
                    label: label.to_string(),
                    count: count.min(options.len()),
                    options,
                    picks,
                }
            })
            .collect();
        // The Origin Feat may ask for its own picks (an ability, a skill, ...).
        if own_choices {
            let extra: Vec<SpeciesChoice> = self
                .feat_choices(FeatSource::Species)
                .into_iter()
                .map(|c| SpeciesChoice {
                    key: c.key,
                    label: c.label,
                    count: c.count,
                    options: c.options,
                    picks: c.picks,
                })
                .collect();
            let at = choices
                .iter()
                .position(|c| c.key == FEAT_KEY)
                .map_or(choices.len(), |i| i + 1);
            for (i, choice) in extra.into_iter().enumerate() {
                choices.insert(at + i, choice);
            }
        }
        choices
    }

    pub fn open_species_picker(&mut self, choice: SpeciesChoice) {
        // A feat's own choice gets the feat's title, the same as in a class.
        if choice.key.starts_with("feat:")
            && let Some(feat_choice) = self.feat_choice_by_key(&choice.key)
        {
            self.open_feat_picker(feat_choice);
            return;
        }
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
        if feat != self.builder.bonus_feat_id {
            // Picks of the old feat do not carry over to the new one.
            self.builder
                .grant_choices
                .retain(|key, _| !key.starts_with("feat:species:"));
        }
        self.builder.bonus_feat_id = feat;
        self.prune_feat_choices();
    }

    pub fn clear_species_choices(&mut self) {
        self.builder
            .grant_choices
            .retain(|key, _| !key.starts_with(KEY_PREFIX) && !key.starts_with("feat:species:"));
        self.builder.bonus_feat_id = None;
        self.prune_feat_choices();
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

    fn app(race: serde_json::Value) -> Core {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        let mut full = json!({
            "id": 1, "name": "Human", "source_id": 1, "source_slug": "XPHB", "size": ["M"],
            "speed": 30, "ability_bonuses": [], "trait_tags": [], "grants_bonus_feat": true,
            "skill_proficiencies": [{"any": 1}]
        });
        full.as_object_mut()
            .unwrap()
            .extend(race.as_object().unwrap().clone());
        core.races = vec![serde_json::from_value(full).unwrap()];
        core.all_feats = [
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
        core.builder.race_id = Some(1);
        core
    }

    fn pick(core: &mut Core, key: &str, name: &str) {
        core.builder
            .grant_choices
            .insert(key.into(), vec![name.into()]);
        core.sync_species_feat();
    }

    #[test]
    fn human_chooses_a_new_skill_and_an_origin_feat() {
        let mut core = app(json!({}));
        core.builder.background_feat_id = Some(1);
        core.builder.skill_choices = vec!["Arcana".into()];
        let choices = core.species_choices();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].options.len(), 17);
        assert!(!choices[0].options.contains(&"Arcana".to_string()));
        assert_eq!(choices[1].options, ["Tough"]);

        pick(&mut core, SKILL_KEY, "Stealth");
        pick(&mut core, FEAT_KEY, "Tough");
        assert!(core.species_choices().iter().all(|c| c.is_complete()));
        assert_eq!(core.builder.bonus_feat_id, Some(2));
    }

    #[test]
    fn a_species_feat_picker_has_the_feat_title() {
        let mut core = app(json!({}));
        core.all_feats.push(
            serde_json::from_value(json!({
                "id": 9, "name": "Musician", "source_id": 1, "source_slug": "XPHB",
                "prerequisite": null, "ability": null, "entries": [], "has_uses": false
            }))
            .expect("musician"),
        );
        pick(&mut core, FEAT_KEY, "Musician");
        let choice = core
            .species_choices()
            .into_iter()
            .find(|c| c.key.starts_with("feat:species:"))
            .expect("the feat's own choice");
        let key = choice.key.clone();
        let expected = core.feat_choice_title(
            Some(&key),
            &core.feat_choice_by_key(&key).unwrap().counted_label(),
        );
        core.open_species_picker(choice);
        let picker = core.builder.active_grant_picker.as_ref().expect("picker");
        assert_eq!(picker.title, expected);
        assert!(picker.title.starts_with("Musician: "), "{}", picker.title);
    }

    #[test]
    fn a_background_with_the_same_feat_reopens_the_choice() {
        let mut core = app(json!({}));
        pick(&mut core, FEAT_KEY, "Tough");
        core.builder.background_feat_id = Some(2);
        assert!(!core.species_choices()[1].is_complete());
        core.sync_species_feat();
        assert_eq!(core.builder.bonus_feat_id, None);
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
        let mut core = app(json!({"size": ["S", "M"]}));
        let choices = core.species_choices();
        assert_eq!(choices[2].label, "Size");
        assert_eq!(choices[2].options, ["Small", "Medium"]);
        pick(&mut core, SIZE_KEY, "Medium");
        assert!(core.species_choices()[2].is_complete());

        // The lineage flow does not ask for the size, so it stays here.
        core.builder.race_lineage_id = Some(1);
        let keys: Vec<_> = core
            .species_choices()
            .iter()
            .map(|c| c.key.clone())
            .collect();
        assert_eq!(keys, [SIZE_KEY]);
    }

    #[test]
    fn the_skill_counts_as_known_until_the_species_changes() {
        let mut core = app(json!({}));
        pick(&mut core, SKILL_KEY, "Stealth");
        let known = class::proficient_skill_names(&core);
        assert!(known.iter().any(|k| k.eq_ignore_ascii_case("stealth")));
        core.clear_species_choices();
        assert!(!core.builder.grant_choices.contains_key(SKILL_KEY));
    }
}
