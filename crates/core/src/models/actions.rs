use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionEntry {
    pub name: String,
    pub source: Option<String>,
    pub description: Option<String>,
    pub range: Option<String>,
    pub hit_bonus: Option<String>,
    pub damage: Option<String>,
    pub max_uses: Option<i32>,
    pub current_uses: Option<i32>,
    pub reset_type: Option<String>,
    pub time: Option<serde_json::Value>,
}
/// A counter the server keeps for a character. A counter missing from the
/// server's list is full.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourcePool {
    pub resource_name: String,
    pub uses_remaining: i32,
    /// "short_rest", "long_rest", or none. Older servers do not send it.
    #[serde(default)]
    pub reset_on: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterActionsResponse {
    pub all: Vec<ActionEntry>,
    pub attack: Vec<ActionEntry>,
    pub action: Vec<ActionEntry>,
    pub bonus_action: Vec<ActionEntry>,
    pub reaction: Vec<ActionEntry>,
    pub other: Vec<ActionEntry>,
    pub limited_use: Vec<ActionEntry>,
}
