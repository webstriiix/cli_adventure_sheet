use crate::models::character::DecisionPoint;

/// Generic picker state driven by a backend `DecisionPoint`.
#[allow(dead_code)]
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

#[allow(dead_code)]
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
        let q = self.search.trim().to_lowercase();
        self.options
            .iter()
            .map(|s| s.as_str())
            .filter(|opt| q.is_empty() || opt.to_lowercase().contains(&q))
            .collect()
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
