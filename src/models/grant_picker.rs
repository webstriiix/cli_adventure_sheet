use crate::models::character::DecisionPoint;

/// Generic picker state driven by a backend `DecisionPoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantPicker {
    pub grant_key: Option<String>,
    pub choice_type: String,
    pub title: String,
    pub required_count: usize,
    pub options: Vec<String>,
    pub selected: Vec<String>,
    pub cursor: usize,
    pub search: String,
}

impl GrantPicker {
    pub fn from_decision_point(dp: &DecisionPoint, options: Vec<String>) -> Self {
        let selected = dp
            .current_choices
            .iter()
            .map(|c| c.description.clone())
            .collect();
        let title = if dp.name.is_empty() {
            dp.choice_type.clone()
        } else {
            dp.name.clone()
        };
        Self {
            grant_key: dp.grant_key.clone(),
            choice_type: dp.choice_type.clone(),
            title,
            required_count: dp.required_count.max(0) as usize,
            options,
            selected,
            cursor: 0,
            search: String::new(),
        }
    }

    pub fn filtered_options(&self) -> Vec<&str> {
        let q = self.search.trim_start().to_lowercase();
        self.options
            .iter()
            .map(|s| s.as_str())
            .filter(|opt| q.is_empty() || opt.to_lowercase().contains(&q))
            .collect()
    }

    /// Start on the option already taken, so that Enter keeps it.
    pub fn with_cursor_on_selection(mut self) -> Self {
        let first = self.options.iter().position(|o| self.selected.contains(o));
        self.cursor = first.unwrap_or(0);
        self
    }

    /// Swap a single choice for the option under the cursor.
    pub fn replace_single(&mut self) {
        let current = self
            .filtered_options()
            .get(self.cursor)
            .map(|s| s.to_string());
        if let Some(choice) = current.filter(|_| self.required_count == 1) {
            self.selected = vec![choice];
        }
    }

    /// Whether some option has a space right after the typed text.
    pub fn search_continues_with_space(&self) -> bool {
        let next = format!("{} ", self.search.to_lowercase());
        !self.search.is_empty()
            && self
                .options
                .iter()
                .any(|o| o.to_lowercase().contains(&next))
    }

    pub fn toggle_current(&mut self) -> bool {
        let filtered = self.filtered_options();
        let Some(choice) = filtered.get(self.cursor).map(|s| (*s).to_string()) else {
            return false;
        };
        if let Some(pos) = self.selected.iter().position(|s| s == &choice) {
            self.selected.remove(pos);
            return true;
        }
        if self.selected.len() < self.required_count {
            self.selected.push(choice);
            return true;
        }
        false
    }

    /// Used by the progression-tree wiring (later step); unit-tested now.
    #[allow(dead_code)]
    pub fn remaining(&self) -> usize {
        self.required_count.saturating_sub(self.selected.len())
    }

    pub fn is_complete(&self) -> bool {
        self.selected.len() >= self.required_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::character::{DecisionPointChoice, DecisionStatus};

    fn sample_dp(required: i32) -> DecisionPoint {
        DecisionPoint {
            name: "Polyglot".into(),
            level: 1,
            choice_type: "language".into(),
            required_count: required,
            current_choices: vec![DecisionPointChoice {
                id: "1".into(),
                description: "Draconic".into(),
            }],
            status: DecisionStatus::Partial,
            grant_key: Some("class:tacticianr20:tactician:polyglot:1:language".into()),
            class_name: Some("Tactician".into()),
            source_slug: Some("TacticianR20".into()),
            subclass_short_name: None,
            options: None,
        }
    }

    #[test]
    fn grant_picker_initializes_from_decision_point() {
        let dp = sample_dp(2);
        let picker = GrantPicker::from_decision_point(
            &dp,
            vec!["Abyssal".into(), "Celestial".into(), "Draconic".into()],
        );
        assert_eq!(picker.title, "Polyglot");
        assert_eq!(picker.required_count, 2);
        assert_eq!(picker.selected, vec!["Draconic"]);
        assert_eq!(picker.remaining(), 1);
        assert!(!picker.is_complete());
    }

    #[test]
    fn a_single_choice_can_be_swapped() {
        let mut dp = sample_dp(1);
        let options = vec!["Abyssal".into(), "Draconic".into(), "Elvish".into()];
        let picker = GrantPicker::from_decision_point(&dp, options.clone());
        let mut picker = picker.with_cursor_on_selection();
        assert_eq!(picker.cursor, 1);
        picker.cursor = 2;
        picker.replace_single();
        assert_eq!(picker.selected, vec!["Elvish"]);

        // With more than one choice the player drops one first.
        dp.required_count = 2;
        let mut picker = GrantPicker::from_decision_point(&dp, options);
        picker.replace_single();
        assert_eq!(picker.selected, vec!["Draconic"]);
    }

    #[test]
    fn space_continues_a_name_only_when_an_option_matches() {
        let options = vec!["Pact of the Blade".into(), "Devil's Sight".into()];
        let mut picker = GrantPicker::from_decision_point(&sample_dp(1), options);
        assert!(!picker.search_continues_with_space());
        picker.search = "pact".into();
        assert!(picker.search_continues_with_space());
        picker.search = "devil".into();
        assert!(!picker.search_continues_with_space());
    }

    #[test]
    fn grant_picker_toggle_respects_limit_and_deselects() {
        let dp = sample_dp(2);
        let mut picker = GrantPicker::from_decision_point(
            &dp,
            vec!["Abyssal".into(), "Celestial".into(), "Draconic".into()],
        );

        picker.cursor = 0; // Abyssal
        assert!(picker.toggle_current());
        assert_eq!(picker.remaining(), 0);
        assert!(picker.is_complete());

        picker.cursor = 1; // Celestial (over limit)
        assert!(!picker.toggle_current());
        assert_eq!(picker.selected, vec!["Draconic", "Abyssal"]);

        picker.cursor = 0; // Deselect Abyssal
        assert!(picker.toggle_current());
        assert_eq!(picker.selected, vec!["Draconic"]);
        assert_eq!(picker.remaining(), 1);
    }

    #[test]
    fn grant_picker_filters_case_insensitively() {
        let dp = sample_dp(2);
        let mut picker = GrantPicker::from_decision_point(
            &dp,
            vec!["Abyssal".into(), "Celestial".into(), "Draconic".into()],
        );
        picker.search = "CEL".into();
        assert_eq!(picker.filtered_options(), vec!["Celestial"]);
    }
}
