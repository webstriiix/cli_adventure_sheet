//! The Abilities step: the standard array, point buy and typed scores.

use crate::Core;

pub const STANDARD_ARRAY: [i32; 6] = [15, 14, 13, 12, 10, 8];

pub const POINT_BUY_BUDGET: i32 = 27;

/// Where a class usually puts the standard array (STR, DEX, CON, INT, WIS, CHA).
pub fn recommended_array(class: &str) -> [i32; 6] {
    match class {
        "Barbarian" => [15, 13, 14, 10, 12, 8],
        "Bard" => [8, 14, 12, 13, 10, 15],
        "Cleric" => [14, 8, 13, 10, 15, 12],
        "Druid" => [8, 12, 14, 13, 15, 10],
        "Fighter" => [15, 14, 13, 8, 10, 12],
        "Monk" => [12, 15, 13, 10, 14, 8],
        "Paladin" => [15, 10, 13, 8, 12, 14],
        "Ranger" => [12, 15, 13, 8, 14, 10],
        "Rogue" => [12, 15, 13, 14, 10, 8],
        "Sorcerer" => [10, 13, 14, 8, 12, 15],
        "Warlock" => [8, 14, 13, 12, 10, 15],
        "Wizard" => [8, 12, 13, 15, 14, 10],
        "Tactician" => [8, 14, 13, 15, 12, 10],
        _ => STANDARD_ARRAY,
    }
}

/// The standard array as placed by the player, else the class default.
pub fn standard_scores(core: &Core) -> [i32; 6] {
    core.builder.standard_scores.unwrap_or_else(|| {
        let class = core
            .builder
            .class_id
            .and_then(|id| core.classes.iter().find(|c| c.id == id));
        recommended_array(class.map_or("", |c| c.name.as_str()))
    })
}

pub fn points_spent(scores: &[i32; 6]) -> i32 {
    scores.iter().map(|&s| point_cost(s)).sum()
}

pub fn point_cost(score: i32) -> i32 {
    match score {
        8 => 0,
        9 => 1,
        10 => 2,
        11 => 3,
        12 => 4,
        13 => 5,
        14 => 7,
        15 => 9,
        _ => 0,
    }
}

/// Parse a typed digit string into an ability score, clamped to 1..=30.
/// Empty input -> None (no change). Out-of-range -> clamped (not rejected).
pub fn parse_manual_score(input: &str) -> Option<i32> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    let n: i32 = t.parse().ok()?;
    Some(n.clamp(1, 30))
}

/// Ability modifier: floor((score - 10) / 2), so 9 -> -1, 11 -> 0.
#[allow(dead_code)] // used by tests; live modifier shown via render
pub fn score_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

/// Raise (or lower) the ability at `i` to the next value of the array by
/// trading with the ability that has it.
pub fn swap_standard(core: &mut Core, i: usize, up: bool) {
    let mut scores = standard_scores(core);
    let current = scores[i];
    let other = if up {
        (0..6)
            .filter(|&j| scores[j] > current)
            .min_by_key(|&j| scores[j])
    } else {
        (0..6)
            .filter(|&j| scores[j] < current)
            .max_by_key(|&j| scores[j])
    };
    if let Some(j) = other {
        scores.swap(i, j);
        core.builder.standard_scores = Some(scores);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_manual_score_valid_range() {
        assert_eq!(parse_manual_score("1"), Some(1));
        assert_eq!(parse_manual_score("15"), Some(15));
        assert_eq!(parse_manual_score("30"), Some(30));
    }

    #[test]
    fn parse_manual_score_clamps_out_of_range() {
        // Out-of-range is CLAMPED (not rejected).
        assert_eq!(parse_manual_score("0"), Some(1));
        assert_eq!(parse_manual_score("31"), Some(30));
        assert_eq!(parse_manual_score("99"), Some(30));
    }

    #[test]
    fn parse_manual_score_empty_is_none() {
        assert_eq!(parse_manual_score(""), None);
        assert_eq!(parse_manual_score("   "), None);
    }

    #[test]
    fn parse_manual_score_non_numeric_is_none() {
        assert_eq!(parse_manual_score("abc"), None);
    }

    #[test]
    fn score_modifier_floor_not_truncation() {
        assert_eq!(score_modifier(1), -5); // (1-10)/2 = -4.5 -> floor -5
        assert_eq!(score_modifier(9), -1); // (9-10)/2 = -0.5 -> floor -1
        assert_eq!(score_modifier(10), 0);
        assert_eq!(score_modifier(11), 0); // (11-10)/2 = 0.5 -> floor 0
        assert_eq!(score_modifier(30), 10); // (30-10)/2 = 10
    }
}
