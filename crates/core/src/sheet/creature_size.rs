//! The size of the character and what it can carry.
//!
//! The size is saved on the character only when it was chosen. Otherwise it is
//! the size of the species, and a species that offers several is shown with
//! all of them until one is picked.

use crate::Core;
use crate::models::compendium::Race;

/// Creature sizes, from small to large.
pub const SIZES: [&str; 6] = ["Tiny", "Small", "Medium", "Large", "Huge", "Gargantuan"];

/// The usual spelling of a size, e.g. "Medium" for "medium".
pub fn parse_size(size: &str) -> Option<&'static str> {
    SIZES
        .into_iter()
        .find(|s| s.eq_ignore_ascii_case(size.trim()))
}

/// Sizes a species can have, read from codes such as `["S", "M"]`. Empty when
/// the compendium does not know ("V" stands for "varies").
pub fn race_sizes(race: &Race) -> Vec<&'static str> {
    SIZES
        .into_iter()
        .filter(|size| {
            race.size.iter().any(|code| {
                code.eq_ignore_ascii_case(&size[..1]) || code.eq_ignore_ascii_case(size)
            })
        })
        .collect()
}

/// How a size changes what a Medium creature can carry.
fn size_factor(rank: usize) -> f64 {
    match rank {
        0 => 0.5,
        1 | 2 => 1.0,
        larger => f64::from(1u32 << (larger - 2)),
    }
}

/// "63", "22.5": pounds without needless zeros.
pub fn pounds(weight: f64) -> String {
    let rounded = (weight * 100.0).round() / 100.0;
    format!("{rounded}")
}

/// What the character can carry, and push, drag or lift, in pounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarryLimits {
    pub carry: f64,
    pub push_drag_lift: f64,
}

impl Core {
    /// The chosen size, or every size the species allows.
    fn possible_sizes(&self) -> Vec<&'static str> {
        let Some(character) = &self.active_character else {
            return Vec::new();
        };
        if let Some(size) = character.size.as_deref().and_then(parse_size) {
            return vec![size];
        }
        self.races
            .iter()
            .find(|r| Some(r.id) == character.race_id)
            .map(race_sizes)
            .unwrap_or_default()
    }

    /// "Medium", or "Small or Medium (not chosen)".
    pub fn size_label(&self) -> String {
        match self.possible_sizes().as_slice() {
            [] => "unknown".to_string(),
            [size] => size.to_string(),
            several => format!("{} (not chosen)", several.join(" or ")),
        }
    }

    /// `None` while the size is unknown, or when the sizes left to choose from
    /// do not carry the same.
    pub fn carry_limits(&self) -> Option<CarryLimits> {
        const ONE_LARGER: &str = "one size larger when determining your carrying capacity";
        let strength = f64::from(self.active_character.as_ref()?.strength);
        let larger = self
            .rules_texts()
            .iter()
            .any(|text| text.to_lowercase().contains(ONE_LARGER));
        let mut factors = self
            .possible_sizes()
            .into_iter()
            .filter_map(|size| SIZES.iter().position(|s| *s == size))
            .map(|rank| size_factor(rank + usize::from(larger)));
        let factor = factors.next()?;
        factors.all(|f| f == factor).then_some(CarryLimits {
            carry: strength * 15.0 * factor,
            push_drag_lift: strength * 30.0 * factor,
        })
    }

    /// Weight of one item, if the compendium lists it.
    pub fn item_weight(&self, item_id: i32) -> Option<f64> {
        let item = self.all_items.iter().find(|i| i.id == item_id)?;
        item.weight.as_ref()?.trim().parse().ok()
    }

    /// Weight of everything in the inventory. Coins are not counted.
    pub fn carried_weight(&self) -> f64 {
        self.char_inventory
            .iter()
            .filter_map(|i| Some(self.item_weight(i.item_id)? * f64::from(i.quantity)))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::character::Character;
    use serde_json::json;

    fn app(codes: &[&str], strength: i32) -> Core {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.races = vec![
            serde_json::from_value(json!({
                "id": 1, "name": "Species", "source_id": 1, "source_slug": "XPHB",
                "size": codes, "speed": 30, "ability_bonuses": [], "trait_tags": []
            }))
            .unwrap(),
        ];
        core.active_character = Some(Character {
            race_id: Some(1),
            strength,
            ..Default::default()
        });
        core
    }

    fn limits(core: &Core) -> (f64, f64) {
        let limits = core.carry_limits().unwrap();
        (limits.carry, limits.push_drag_lift)
    }

    fn choose(core: &mut Core, size: &str) {
        core.active_character.as_mut().unwrap().size = Some(size.into());
    }

    #[test]
    fn the_species_decides_until_a_size_is_chosen() {
        assert_eq!(app(&["M"], 10).size_label(), "Medium");
        assert_eq!(app(&[], 10).size_label(), "unknown");
        assert_eq!(app(&["V"], 10).size_label(), "unknown");
        let mut human = app(&["S", "M"], 15);
        assert_eq!(human.size_label(), "Small or Medium (not chosen)");
        // Both sizes carry the same, so there is nothing to guess.
        assert_eq!(limits(&human), (225.0, 450.0));
        choose(&mut human, "Medium");
        assert_eq!(human.size_label(), "Medium");
    }

    #[test]
    fn capacity_follows_strength_and_size() {
        let mut core = app(&["M"], 15);
        for (size, carry) in [
            ("Tiny", 112.5),
            ("Small", 225.0),
            ("Medium", 225.0),
            ("Large", 450.0),
            ("Huge", 900.0),
            ("Gargantuan", 1800.0),
        ] {
            choose(&mut core, size);
            assert_eq!(limits(&core), (carry, carry * 2.0), "{size}");
        }
    }

    #[test]
    fn powerful_build_counts_as_one_size_larger() {
        let mut core = app(&["M"], 10);
        let text = "Strong back: one size larger when determining your carrying capacity.";
        core.char_race_traits = vec![("Powerful Build".into(), text.into())];
        assert_eq!(limits(&core), (300.0, 600.0));
    }

    #[test]
    fn sizes_that_carry_differently_are_not_guessed() {
        assert_eq!(app(&["M", "L"], 10).carry_limits(), None);
        assert_eq!(app(&[], 10).carry_limits(), None);
    }

    #[test]
    fn carried_weight_counts_quantities() {
        let mut core = app(&["M"], 10);
        for (id, weight) in [(1, json!("0.05")), (2, json!("10")), (3, json!(null))] {
            core.all_items.push(
                serde_json::from_value(json!({
                    "id": id, "name": "Item", "source_id": 1, "weight": weight
                }))
                .unwrap(),
            );
        }
        for (id, quantity) in [(1, 20), (2, 2), (3, 4), (9, 1)] {
            core.char_inventory.push(
                serde_json::from_value(json!({
                    "id": id, "character_id": uuid::Uuid::nil(), "item_id": id,
                    "quantity": quantity, "is_equipped": false, "is_attuned": false, "notes": null
                }))
                .unwrap(),
            );
        }
        assert_eq!(pounds(core.carried_weight()), "21");
        assert_eq!(pounds(112.5), "112.5");
    }
}
