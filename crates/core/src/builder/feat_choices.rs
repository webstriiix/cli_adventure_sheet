//! The choices that a feat asks for: an ability score, skills, tools,
//! expertise, and saving throws.
//!
//! They are stored in `BuilderState::grant_choices` under keys that name the
//! feat's origin: `feat:<class_id>:<level>:<part>` for a feat taken with an
//! ability score increase, `feat:background:<part>` for the background's feat,
//! and `feat:species:<part>` for the species' feat.

use serde_json::{Value as JsonValue, json};

use crate::Core;
use crate::builder::asi::STAT_NAMES;
use crate::builder::class;
use crate::builder::class_options::builder_class_level;
use crate::builder::equipment::{BG_TOOL_KEY, items_of_kind};
use crate::builder::state::BuilderMode;
use crate::builder::submission::canonical_skill;
use crate::models::compendium::Feat;
use crate::models::grant_picker::GrantPicker;

/// Where a feat came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatSource {
    Asi { class_id: i32, level: i32 },
    Background,
    Species,
}

impl FeatSource {
    /// The part of a grant key before the choice name.
    pub fn prefix(self) -> String {
        match self {
            FeatSource::Asi { class_id, level } => format!("feat:{class_id}:{level}"),
            FeatSource::Background => "feat:background".to_string(),
            FeatSource::Species => "feat:species".to_string(),
        }
    }
}

/// One choice of a feat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatPart {
    /// +1 to one ability score.
    Ability,
    /// One skill.
    Skill,
    /// One tool.
    Tool,
    /// One skill or one tool.
    SkillOrTool,
    /// One skill that is already proficient, for expertise.
    Expertise,
}

impl FeatPart {
    fn tag(self) -> &'static str {
        match self {
            FeatPart::Ability => "ability",
            FeatPart::Skill => "skill",
            FeatPart::Tool => "tool",
            FeatPart::SkillOrTool => "skilltool",
            FeatPart::Expertise => "expertise",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "ability" => FeatPart::Ability,
            "skill" => FeatPart::Skill,
            "tool" => FeatPart::Tool,
            "skilltool" => FeatPart::SkillOrTool,
            "expertise" => FeatPart::Expertise,
            _ => return None,
        })
    }
}

/// The grant key of one choice of a feat.
pub fn choice_key(source: FeatSource, part: FeatPart) -> String {
    format!("{}:{}", source.prefix(), part.tag())
}

/// The feat and choice behind a grant key. `None` for any other key.
pub fn parse_key(key: &str) -> Option<(FeatSource, FeatPart)> {
    let rest = key.strip_prefix("feat:")?;
    let (head, tag) = rest.rsplit_once(':')?;
    let part = FeatPart::from_tag(tag)?;
    let source = match head {
        "background" => FeatSource::Background,
        "species" => FeatSource::Species,
        _ => {
            let (class, level) = head.split_once(':')?;
            FeatSource::Asi {
                class_id: class.parse().ok()?,
                level: level.parse().ok()?,
            }
        }
    };
    Some((source, part))
}

// ── Ability score part ────────────────────────────────────────────────────────

/// The short keys of the six abilities, in the order of `STAT_NAMES`.
const STAT_KEYS: [&str; 6] = ["str", "dex", "con", "int", "wis", "cha"];

/// Highest score a feat raises to when it does not write a `max`.
const DEFAULT_MAX: i32 = 20;

/// What a feat's `ability` entry gives.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AbilityGrant {
    /// Increases that are always given: (ability index, amount).
    pub fixed: Vec<(usize, i32)>,
    /// One increase the player picks.
    pub pick: Option<AbilityPick>,
}

/// The player's pick of one ability to raise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbilityPick {
    /// Indexes into `STAT_NAMES` that may be raised.
    pub options: Vec<usize>,
    pub amount: i32,
    /// The highest score the feat may raise to.
    pub max: i32,
}

/// Name of the ability with `index`, as the builder shows it.
pub fn ability_name(index: usize) -> &'static str {
    STAT_NAMES[index]
}

fn short_stat_index(key: &str) -> Option<usize> {
    STAT_KEYS.iter().position(|k| *k == key)
}

/// Read the `ability` array of a feat. Entries marked `hidden` are skipped.
/// A feat with nothing to read gives an empty grant.
pub fn parse_ability(ability: &JsonValue) -> AbilityGrant {
    let mut grant = AbilityGrant::default();
    let Some(entries) = ability.as_array() else {
        return grant;
    };
    for entry in entries {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        if obj.get("hidden").and_then(JsonValue::as_bool) == Some(true) {
            continue;
        }
        let max = obj
            .get("max")
            .and_then(JsonValue::as_i64)
            .map_or(DEFAULT_MAX, |m| m as i32);
        if let Some(choose) = obj.get("choose") {
            let options: Vec<usize> = choose
                .get("from")
                .and_then(JsonValue::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(JsonValue::as_str)
                        .filter_map(short_stat_index)
                        .collect()
                })
                .unwrap_or_default();
            let amount = choose
                .get("amount")
                .and_then(JsonValue::as_i64)
                .map_or(1, |a| a as i32);
            if !options.is_empty() {
                grant.pick = Some(AbilityPick {
                    options,
                    amount,
                    max,
                });
            }
            continue;
        }
        for (key, value) in obj {
            if let (Some(index), Some(amount)) = (short_stat_index(key), value.as_i64()) {
                grant.fixed.push((index, amount as i32));
            }
        }
    }
    grant
}

/// Whether the player may still raise a score by `pick.amount` without going
/// over the feat's maximum. A score already at the maximum is not offered.
pub fn ability_offered(score: i32, pick: &AbilityPick) -> bool {
    score + pick.amount <= pick.max
}

// ── Fixed rules for feats by name ─────────────────────────────────────────────

/// Which skills a choice may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillPool {
    /// Any of the 18 skills.
    Any,
    /// Only these skills (lowercase, as the backend names them).
    Named(&'static [&'static str]),
}

/// Which tools a choice may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolPool {
    /// Any tool.
    Any,
    /// Any artisan's tool.
    Artisan,
    /// Any instrument.
    Instrument,
    /// Only these tools, by their compendium names.
    Named(&'static [&'static str]),
}

/// One choice inside a feat rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// `count` skills from the pool.
    Skill { count: usize, from: SkillPool },
    /// `count` skills or tools of any kind.
    SkillOrTool { count: usize },
    /// `count` tools from the pool.
    Tool { count: usize, from: ToolPool },
    /// `count` skills that are already proficient, which become expertise.
    Expertise { count: usize },
    /// Every one of the 18 skills, without a choice.
    AllSkills,
    /// A skill that is always granted.
    FixedSkill(&'static str),
    /// A tool that is always granted.
    FixedTool(&'static str),
    /// Expertise in a skill that is always granted.
    FixedExpertise(&'static str),
    /// The saving throw of the ability chosen in the ability part.
    SavingThrow,
}

/// The fixed part of one feat: its choices, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// Feat name, compared without regard to case.
    pub name: &'static str,
    /// Source slugs the rule applies to. Empty means any source.
    pub sources: &'static [&'static str],
    pub picks: &'static [Pick],
    /// Whether a skill the character already has becomes expertise instead of
    /// being left out (Keen Mind and Observant).
    pub owned_is_expertise: bool,
}

const CRAFTER_TOOLS: &[&str] = &[
    "carpenter's tools",
    "leatherworker's tools",
    "mason's tools",
    "potter's tools",
    "smith's tools",
    "tinker's tools",
    "weaver's tools",
    "woodcarver's tools",
];

const KEEN_MIND_SKILLS: &[&str] = &["arcana", "history", "investigation", "nature", "religion"];
const OBSERVANT_SKILLS: &[&str] = &["insight", "investigation", "perception"];
const PURPLE_DRAGON_SKILLS: &[&str] = &["insight", "performance", "persuasion"];
const SQUAT_SKILLS: &[&str] = &["acrobatics", "athletics"];

const RULES: &[Rule] = &[
    Rule {
        name: "Skilled",
        sources: &["PHB", "XPHB"],
        picks: &[Pick::SkillOrTool { count: 3 }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Crafter",
        sources: &["XPHB"],
        picks: &[Pick::Tool {
            count: 3,
            from: ToolPool::Named(CRAFTER_TOOLS),
        }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Musician",
        sources: &["XPHB"],
        picks: &[Pick::Tool {
            count: 3,
            from: ToolPool::Instrument,
        }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Harper Agent",
        sources: &["FRHoF"],
        picks: &[Pick::Tool {
            count: 3,
            from: ToolPool::Instrument,
        }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Skill Expert",
        sources: &["XPHB", "TCE"],
        picks: &[
            Pick::Skill {
                count: 1,
                from: SkillPool::Any,
            },
            Pick::Expertise { count: 1 },
        ],
        owned_is_expertise: false,
    },
    Rule {
        name: "Keen Mind",
        sources: &["XPHB"],
        picks: &[Pick::Skill {
            count: 1,
            from: SkillPool::Named(KEEN_MIND_SKILLS),
        }],
        owned_is_expertise: true,
    },
    Rule {
        name: "Observant",
        sources: &["XPHB"],
        picks: &[Pick::Skill {
            count: 1,
            from: SkillPool::Named(OBSERVANT_SKILLS),
        }],
        owned_is_expertise: true,
    },
    Rule {
        name: "Purple Dragon Rook",
        sources: &["FRHoF"],
        picks: &[Pick::Skill {
            count: 1,
            from: SkillPool::Named(PURPLE_DRAGON_SKILLS),
        }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Squat Nimbleness",
        sources: &["XGE"],
        picks: &[Pick::Skill {
            count: 1,
            from: SkillPool::Named(SQUAT_SKILLS),
        }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Prodigy",
        sources: &["XGE"],
        picks: &[
            Pick::Skill {
                count: 1,
                from: SkillPool::Any,
            },
            Pick::Tool {
                count: 1,
                from: ToolPool::Any,
            },
            Pick::Expertise { count: 1 },
        ],
        owned_is_expertise: false,
    },
    Rule {
        name: "Boon of Skill",
        sources: &["XPHB"],
        picks: &[Pick::AllSkills, Pick::Expertise { count: 1 }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Boon of Terror",
        sources: &["FRHoF"],
        picks: &[
            Pick::FixedSkill("intimidation"),
            Pick::FixedExpertise("intimidation"),
        ],
        owned_is_expertise: false,
    },
    Rule {
        name: "Artificer Initiate",
        sources: &["TCE"],
        picks: &[Pick::Tool {
            count: 1,
            from: ToolPool::Artisan,
        }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Quicksmithing",
        sources: &["PSK"],
        picks: &[Pick::Tool {
            count: 1,
            from: ToolPool::Artisan,
        }],
        owned_is_expertise: false,
    },
    Rule {
        name: "Chef",
        sources: &["TCE", "XPHB"],
        picks: &[Pick::FixedTool("cook's utensils")],
        owned_is_expertise: false,
    },
    Rule {
        name: "Poisoner",
        sources: &["TCE", "XPHB"],
        picks: &[Pick::FixedTool("poisoner's kit")],
        owned_is_expertise: false,
    },
    Rule {
        name: "Resilient",
        sources: &["PHB", "XPHB"],
        picks: &[Pick::SavingThrow],
        owned_is_expertise: false,
    },
];

/// The rule for a feat, matched by name and source. `None` when the feat
/// asks for nothing beyond its ability part.
pub fn rule_for(name: &str, source_slug: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| {
        rule.name.eq_ignore_ascii_case(name)
            && (rule.sources.is_empty()
                || rule
                    .sources
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(source_slug)))
    })
}

/// A choice the player still has to make for a feat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatChoice {
    /// The grant key, see [`choice_key`].
    pub key: String,
    /// What the builder shows, such as "Skill" or "Ability +1".
    pub label: String,
    /// How many picks the choice needs.
    pub count: usize,
    /// The names the player may pick from.
    pub options: Vec<String>,
    /// Picks that are still valid.
    pub picks: Vec<String>,
}

impl FeatChoice {
    pub fn is_complete(&self) -> bool {
        self.picks.len() >= self.count
    }

    /// The label with its count, for titles: "3 skills or tools", "2 expertise".
    /// A single pick keeps the plain label.
    pub fn counted_label(&self) -> String {
        if self.count <= 1 {
            return self.label.clone();
        }
        match parse_key(&self.key).map(|(_, part)| part) {
            Some(FeatPart::SkillOrTool) => format!("{} skills or tools", self.count),
            Some(FeatPart::Expertise) => format!("{} expertise", self.count),
            Some(FeatPart::Tool) => format!("{} × {}", self.count, self.label),
            _ => self.label.clone(),
        }
    }
}

// ── Core: what the feats ask for ─────────────────────────────────────────────

fn grant_of(feat: &Feat) -> AbilityGrant {
    feat.ability.as_ref().map(parse_ability).unwrap_or_default()
}

fn add(a: [i32; 6], b: [i32; 6]) -> [i32; 6] {
    std::array::from_fn(|i| a[i] + b[i])
}

fn is_2024(feat: &Feat) -> bool {
    feat.source_slug
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("XPHB"))
}

fn keep_options(picks: Vec<String>, options: &[String]) -> Vec<String> {
    picks.into_iter().filter(|p| options.contains(p)).collect()
}

fn stat_index(name: &str) -> Option<usize> {
    STAT_NAMES.iter().position(|n| *n == name)
}

fn standard_skill(name: &str) -> Option<&'static str> {
    class::ALL_STANDARD_SKILLS
        .iter()
        .copied()
        .find(|s| s.eq_ignore_ascii_case(name))
}

/// Skills a rule gives outright, which expertise may then name.
fn fixed_skills(rule: &Rule) -> Vec<&'static str> {
    let mut out = Vec::new();
    for pick in rule.picks {
        match pick {
            Pick::AllSkills => out.extend(class::ALL_STANDARD_SKILLS),
            Pick::FixedSkill(s) | Pick::FixedExpertise(s) => out.extend(standard_skill(s)),
            _ => {}
        }
    }
    out
}

impl Core {
    /// Ability scores before any feat increase: the saved scores when editing,
    /// else the builder's abilities with the background's bonuses.
    pub(crate) fn base_scores(&self) -> [i32; 6] {
        if let BuilderMode::Edit { baseline, .. } = &self.builder.mode {
            let c = &baseline.character;
            return [
                c.strength,
                c.dexterity,
                c.constitution,
                c.intelligence,
                c.wisdom,
                c.charisma,
            ];
        }
        let b = &self.builder;
        std::array::from_fn(|i| b.abilities[i] + b.bg_ability_bonuses[i])
    }

    /// The feat taken from `source` right now.
    pub fn feat_for_source(&self, source: FeatSource) -> Option<&Feat> {
        let id = match source {
            FeatSource::Asi { class_id, level } => {
                self.builder
                    .structured_asi_choices
                    .iter()
                    .find(|c| c.class_id == class_id && c.level == level)?
                    .feat_id?
            }
            FeatSource::Background => self.builder.background_feat_id?,
            FeatSource::Species => self.builder.bonus_feat_id?,
        };
        self.all_feats.iter().find(|f| f.id == id)
    }

    /// Feats that give choices now: ASI feats on levels the class has reached,
    /// the background's feat and the species' feat.
    pub fn active_feats(&self) -> Vec<(FeatSource, &Feat)> {
        let mut out = Vec::new();
        for c in &self.builder.structured_asi_choices {
            if c.feat_id.is_none() || builder_class_level(&self.builder, c.class_id) < c.level {
                continue;
            }
            let source = FeatSource::Asi {
                class_id: c.class_id,
                level: c.level,
            };
            if let Some(feat) = self.feat_for_source(source) {
                out.push((source, feat));
            }
        }
        // Editing a character: its origin feats were chosen at creation and
        // their steps are locked, so they are not offered again.
        if !matches!(self.builder.mode, BuilderMode::Edit { .. }) {
            for source in [FeatSource::Background, FeatSource::Species] {
                if let Some(feat) = self.feat_for_source(source) {
                    out.push((source, feat));
                }
            }
        }
        out
    }

    /// Increases of every ASI choice whose level the class has reached.
    pub fn counted_asi_bumps(&self) -> [i32; 6] {
        let mut total = [0; 6];
        for c in &self.builder.structured_asi_choices {
            if builder_class_level(&self.builder, c.class_id) >= c.level {
                total = add(total, c.bumps);
            }
        }
        total
    }

    /// Increases of the background's and the species' feats.
    pub fn origin_feat_bumps(&self) -> [i32; 6] {
        let mut total = [0; 6];
        for (source, feat) in self.active_feats() {
            if !matches!(source, FeatSource::Asi { .. }) {
                total = add(total, self.feat_ability_bumps(source, feat));
            }
        }
        total
    }

    fn picked(&self, key: &str) -> Vec<String> {
        self.builder
            .grant_choices
            .get(key)
            .cloned()
            .unwrap_or_default()
    }

    /// The ability and amount of the player's pick for one feat, if it is valid.
    fn ability_pick_bump(&self, source: FeatSource, grant: &AbilityGrant) -> Option<(usize, i32)> {
        let pick = grant.pick.as_ref()?;
        let name = self
            .picked(&choice_key(source, FeatPart::Ability))
            .into_iter()
            .next()?;
        let index = stat_index(&name)?;
        pick.options
            .contains(&index)
            .then_some((index, pick.amount))
    }

    /// Increases one feat gives: its fixed ones and the player's pick.
    pub fn feat_ability_bumps(&self, source: FeatSource, feat: &Feat) -> [i32; 6] {
        let grant = grant_of(feat);
        let mut bumps = [0; 6];
        for &(index, amount) in &grant.fixed {
            bumps[index] += amount;
        }
        if let Some((index, amount)) = self.ability_pick_bump(source, &grant) {
            bumps[index] += amount;
        }
        bumps
    }

    /// Scores that an ability pick of `own` is checked against: the base, the
    /// other increases and the feat's own fixed ones. Its own pick is left out.
    fn scores_for_pick(&self, own: FeatSource, own_feat: &Feat) -> [i32; 6] {
        let mut scores = self.base_scores();
        for c in &self.builder.structured_asi_choices {
            let is_own = own
                == FeatSource::Asi {
                    class_id: c.class_id,
                    level: c.level,
                };
            if is_own || builder_class_level(&self.builder, c.class_id) < c.level {
                continue;
            }
            scores = add(scores, c.bumps);
        }
        for (source, feat) in self.active_feats() {
            if source != own && !matches!(source, FeatSource::Asi { .. }) {
                scores = add(scores, self.feat_ability_bumps(source, feat));
            }
        }
        for &(index, amount) in &grant_of(own_feat).fixed {
            scores[index] += amount;
        }
        scores
    }

    /// Saves the class already has, as ability indexes.
    fn owned_saves(&self) -> Vec<usize> {
        let Some(class) = self
            .builder
            .class_id
            .and_then(|id| self.classes.iter().find(|c| c.id == id))
        else {
            return Vec::new();
        };
        let Some(saves) = class.proficiency_saves.as_ref() else {
            return Vec::new();
        };
        (0..6)
            .filter(|&i| {
                saves.iter().any(|s| {
                    s.eq_ignore_ascii_case(STAT_KEYS[i]) || s.eq_ignore_ascii_case(STAT_NAMES[i])
                })
            })
            .collect()
    }

    fn make_choice(
        &self,
        key: String,
        label: &str,
        count: usize,
        options: Vec<String>,
    ) -> FeatChoice {
        let picks = keep_options(self.picked(&key), &options);
        FeatChoice {
            count: count.min(options.len()),
            label: label.to_string(),
            picks,
            options,
            key,
        }
    }

    /// The +1 the feat asks for, if it has one.
    fn ability_choice(&self, source: FeatSource, feat: &Feat) -> Option<FeatChoice> {
        let grant = grant_of(feat);
        let pick = grant.pick.as_ref()?;
        let scores = self.scores_for_pick(source, feat);
        let resilient = rule_for(&feat.name, feat.source_slug.as_deref().unwrap_or(""))
            .is_some_and(|rule| rule.picks.contains(&Pick::SavingThrow));
        // Resilient does not offer a save the class already has (2024 rules).
        let saves = if resilient && is_2024(feat) {
            self.owned_saves()
        } else {
            Vec::new()
        };
        let options: Vec<String> = pick
            .options
            .iter()
            .copied()
            .filter(|&i| ability_offered(scores[i], pick) && !saves.contains(&i))
            .map(|i| ability_name(i).to_string())
            .collect();
        let label = format!("Ability +{}", pick.amount);
        Some(self.make_choice(choice_key(source, FeatPart::Ability), &label, 1, options))
    }

    /// Standard skills a feat may name: the pool, minus those the character
    /// already has from other sources. Keen Mind and Observant keep owned ones.
    fn skill_options(&self, key: &str, pool: SkillPool, owned_is_expertise: bool) -> Vec<String> {
        // The key's own picks do not count as owned, so they stay offered. For
        // an ASI feat the background's skills count too: the Background step
        // resolves a clash that was already picked.
        // Skills from any source other than the background are never offered
        // here: the server drops a duplicate, so the pick would vanish quietly.
        let others = class::proficient_skill_names_for(self, Some(key), false);
        let with_background = class::proficient_skill_names_for(self, Some(key), true);
        let has = |list: &[String], s: &str| list.iter().any(|k| k.eq_ignore_ascii_case(s));
        // Only an ASI feat may keep a background skill, and only one already picked here.
        let asi_feat = !key.starts_with("feat:background:") && !key.starts_with("feat:species:");
        let picked = self.picked(key);
        class::ALL_STANDARD_SKILLS
            .iter()
            .filter(|s| match pool {
                SkillPool::Any => true,
                SkillPool::Named(list) => list.iter().any(|l| l.eq_ignore_ascii_case(s)),
            })
            .filter(|s| {
                if owned_is_expertise {
                    return true;
                }
                if has(&others, s) {
                    return false;
                }
                !has(&with_background, s) || (asi_feat && has(&picked, s))
            })
            .map(|s| s.to_string())
            .collect()
    }

    /// Tools a feat may name. Tools that another feat or the background already
    /// took are left out. Without compendium items the list is empty.
    fn tool_options(&self, key: &str, pool: ToolPool) -> Vec<String> {
        let kinds: Vec<String> = match pool {
            ToolPool::Artisan => vec!["toolArtisan".to_string()],
            ToolPool::Instrument => vec!["instrumentMusical".to_string()],
            ToolPool::Any | ToolPool::Named(_) => vec!["toolAny".to_string()],
        };
        let mut names = items_of_kind(&self.all_items, &kinds, self.uses_2024_rules());
        if let ToolPool::Named(list) = pool {
            names.retain(|n| list.iter().any(|l| l.eq_ignore_ascii_case(n)));
        }
        let taken: Vec<String> = self
            .builder
            .grant_choices
            .iter()
            .filter(|(k, _)| {
                let feat_tool =
                    k.starts_with("feat:") && (k.ends_with(":tool") || k.ends_with(":skilltool"));
                k.as_str() != key && (feat_tool || k.as_str() == BG_TOOL_KEY)
            })
            .flat_map(|(_, picks)| picks.iter().cloned())
            .collect();
        names.retain(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n)));
        // A tool the character already has from a fixed grant is not offered again.
        let fixed = self.fixed_tool_names();
        names.retain(|n| !fixed.iter().any(|t| t.eq_ignore_ascii_case(n)));
        names
    }

    /// Tools given without a choice: by the background and the primary class,
    /// and in Edit mode the tools saved on the character.
    fn fixed_tool_names(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if let Some(bg) = self
            .builder
            .bg_id
            .and_then(|id| self.backgrounds.iter().find(|b| b.id == id))
        {
            let entries = bg.tool_proficiencies.as_deref().unwrap_or_default();
            out.extend(crate::utils::proficiency::granted(entries).fixed);
        }
        if let Some(class) = self
            .builder
            .class_id
            .and_then(|id| self.classes.iter().find(|c| c.id == id))
        {
            let tools = class.tool_proficiencies.as_ref().and_then(|t| t.as_array());
            let entries = tools.map_or(&[][..], |t| t);
            out.extend(crate::utils::proficiency::granted(entries).fixed);
        }
        if let BuilderMode::Edit { baseline, .. } = &self.builder.mode {
            out.extend(
                baseline
                    .proficiencies
                    .iter()
                    .filter(|p| p.category == "tool")
                    .map(|p| p.name.clone()),
            );
        }
        out
    }

    /// Skills that can get expertise: every proficient skill, including the
    /// feat's own fixed ones, minus the ones that already have expertise.
    fn expertise_options(&self, key: &str, fixed: &[&str]) -> Vec<String> {
        let mut known = class::proficient_skill_names_for(self, None, true);
        known.extend(fixed.iter().map(|s| s.to_string()));
        let taken: Vec<String> = self
            .builder
            .grant_choices
            .iter()
            .filter(|(k, _)| k.as_str() != key && k.ends_with(":expertise"))
            .flat_map(|(_, picks)| picks.iter().cloned())
            .collect();
        class::ALL_STANDARD_SKILLS
            .iter()
            .filter(|s| known.iter().any(|k| k.eq_ignore_ascii_case(s)))
            .filter(|s| !taken.iter().any(|t| t.eq_ignore_ascii_case(s)))
            .map(|s| s.to_string())
            .collect()
    }

    /// The choices one feat still asks for, in the order: ability, skill,
    /// tool, expertise. Empty when the feat is not taken.
    pub fn feat_choices(&self, source: FeatSource) -> Vec<FeatChoice> {
        let Some(feat) = self.feat_for_source(source) else {
            return Vec::new();
        };
        let mut out: Vec<FeatChoice> = self.ability_choice(source, feat).into_iter().collect();
        let Some(rule) = rule_for(&feat.name, feat.source_slug.as_deref().unwrap_or("")) else {
            return out;
        };
        let fixed = fixed_skills(rule);
        for pick in rule.picks {
            let choice = match *pick {
                Pick::Skill { count, from } => {
                    let key = choice_key(source, FeatPart::Skill);
                    let options = self.skill_options(&key, from, rule.owned_is_expertise);
                    self.make_choice(key, "Skill", count, options)
                }
                Pick::SkillOrTool { count } => {
                    let key = choice_key(source, FeatPart::SkillOrTool);
                    let mut options = self.skill_options(&key, SkillPool::Any, false);
                    options.extend(self.tool_options(&key, ToolPool::Any));
                    self.make_choice(key, "Skill or tool", count, options)
                }
                Pick::Tool { count, from } => {
                    let key = choice_key(source, FeatPart::Tool);
                    let label = match from {
                        ToolPool::Instrument => "Instrument",
                        ToolPool::Artisan => "Artisan's tool",
                        ToolPool::Any | ToolPool::Named(_) => "Tool",
                    };
                    let options = self.tool_options(&key, from);
                    self.make_choice(key, label, count, options)
                }
                Pick::Expertise { count } => {
                    let key = choice_key(source, FeatPart::Expertise);
                    let options = self.expertise_options(&key, &fixed);
                    self.make_choice(key, "Expertise", count, options)
                }
                // Fixed grants and saves need no pick here.
                _ => continue,
            };
            out.push(choice);
        }
        out
    }

    /// Choices of every feat that is taken now.
    pub fn all_feat_choices(&self) -> Vec<FeatChoice> {
        self.active_feats()
            .into_iter()
            .flat_map(|(source, _)| self.feat_choices(source))
            .collect()
    }

    /// Name of the first feat whose choices are not all filled.
    pub fn unfinished_feat_choice(&self) -> Option<String> {
        self.active_feats()
            .into_iter()
            .find(|(source, _)| self.feat_choices(*source).iter().any(|c| !c.is_complete()))
            .map(|(_, feat)| feat.name.clone())
    }

    /// Open the picker of one feat choice.
    pub fn open_feat_picker(&mut self, choice: FeatChoice) {
        // "Skill Expert: Expertise": the feat's name, then the short label.
        let feat_name = parse_key(&choice.key)
            .and_then(|(source, _)| self.feat_for_source(source))
            .map(|f| f.name.clone());
        let label = choice.counted_label();
        let title = match feat_name {
            Some(name) => format!("{name}: {label}"),
            None => label,
        };
        let picker = GrantPicker {
            grant_key: Some(choice.key),
            choice_type: "feat".to_string(),
            title,
            required_count: choice.count,
            options: choice.options,
            selected: choice.picks,
            cursor: 0,
            search: String::new(),
        };
        self.builder.active_grant_picker = Some(picker.with_cursor_on_selection());
    }

    /// One line per feat that has picks, for the Summary: "Skill Expert: Dexterity,
    /// Stealth, Stealth (expertise)".
    pub fn feat_summary_lines(&self) -> Vec<String> {
        self.active_feats()
            .into_iter()
            .filter_map(|(source, feat)| {
                let mut parts: Vec<String> = Vec::new();
                for choice in self.feat_choices(source) {
                    let expertise = matches!(
                        parse_key(&choice.key).map(|(_, part)| part),
                        Some(FeatPart::Expertise)
                    );
                    for pick in choice.picks {
                        parts.push(if expertise {
                            format!("{pick} (expertise)")
                        } else {
                            pick
                        });
                    }
                }
                (!parts.is_empty()).then(|| format!("{}: {}", feat.name, parts.join(", ")))
            })
            .collect()
    }

    /// Take `feat_id` as the background's feat. Returns whether it changed. A
    /// different feat drops the picks of the old one.
    pub fn choose_background_feat(&mut self, feat_id: i32) -> bool {
        let changed = self.builder.background_feat_id != Some(feat_id);
        if changed {
            self.builder
                .grant_choices
                .retain(|key, _| !key.starts_with("feat:background:"));
        }
        self.builder.background_feat_id = Some(feat_id);
        self.prune_feat_choices();
        changed
    }

    /// Open the first choice of `source` that has options, even when it is
    /// already complete, so the player can change it. False when there is none.
    pub fn reopen_first_feat_picker(&mut self, source: FeatSource) -> bool {
        let first = self
            .feat_choices(source)
            .into_iter()
            .find(|c| !c.options.is_empty());
        match first {
            Some(choice) => {
                self.open_feat_picker(choice);
                true
            }
            None => false,
        }
    }

    /// The feat choice with this key, if the character has that feat.
    pub fn feat_choice_by_key(&self, key: &str) -> Option<FeatChoice> {
        let (source, _) = parse_key(key)?;
        self.feat_choices(source).into_iter().find(|c| c.key == key)
    }

    /// Score before and after one ability option of a feat pick, for the picker
    /// ("Charisma 17 → 18"). `None` for any other key or an option not offered.
    pub fn ability_pick_preview(&self, key: &str, option: &str) -> Option<(i32, i32)> {
        // Create mode: until scores are entered, the 10s are only the default.
        if !self.builder.is_edit_mode() && self.builder.abilities == [10; 6] {
            return None;
        }
        let (source, part) = parse_key(key)?;
        if part != FeatPart::Ability {
            return None;
        }
        let feat = self.feat_for_source(source)?;
        let pick = grant_of(feat).pick?;
        let index = stat_index(option)?;
        if !pick.options.contains(&index) {
            return None;
        }
        // The pick already saved here is in the total; take it out to show the base.
        let saved_here = self.picked(key).first().and_then(|name| stat_index(name)) == Some(index);
        let own = if saved_here { pick.amount } else { 0 };
        let before = self.builder_final_scores()[index] - own;
        if !ability_offered(before, &pick) {
            return None;
        }
        Some((before, before + pick.amount))
    }

    /// Title of a feat choice row or picker: "<feat>: <label>", or just the label
    /// when the key does not name a feat the character has.
    pub fn feat_choice_title(&self, key: Option<&str>, label: &str) -> String {
        let feat = key
            .and_then(parse_key)
            .and_then(|(source, _)| self.feat_for_source(source))
            .map(|f| f.name.clone());
        match feat {
            Some(name) => format!("{name}: {label}"),
            None => label.to_string(),
        }
    }

    /// Open the first unfinished choice of `source` that has options. Returns
    /// false when none is left, so a choice without options is never reopened.
    pub fn open_next_feat_picker(&mut self, source: FeatSource) -> bool {
        let next = self
            .feat_choices(source)
            .into_iter()
            .find(|c| !c.is_complete() && !c.options.is_empty());
        match next {
            Some(choice) => {
                self.open_feat_picker(choice);
                true
            }
            None => false,
        }
    }

    /// After a pick under `key` is saved, open the next open choice of the same
    /// feat. False when the key is not a feat key or nothing is left.
    pub fn open_next_feat_picker_after(&mut self, key: &str) -> bool {
        match parse_key(key) {
            Some((source, _)) => self.open_next_feat_picker(source),
            None => false,
        }
    }

    /// Write the ability increases of the ASI feats into their choices' bumps.
    /// Background and species increases are read from `origin_feat_bumps`.
    pub fn sync_feat_abilities(&mut self) {
        let updates: Vec<(FeatSource, [i32; 6])> = self
            .active_feats()
            .into_iter()
            .filter(|(source, _)| matches!(source, FeatSource::Asi { .. }))
            .map(|(source, feat)| (source, self.feat_ability_bumps(source, feat)))
            .collect();
        for (source, bumps) in updates {
            if let FeatSource::Asi { class_id, level } = source
                && let Some(c) = self
                    .builder
                    .structured_asi_choices
                    .iter_mut()
                    .find(|c| c.class_id == class_id && c.level == level)
            {
                c.bumps = bumps;
            }
        }
    }

    /// Drop feat choices whose feat or level is gone, and picks that no longer
    /// fit. Nothing is dropped while the compendium is still empty. Ends by
    /// syncing the ability increases.
    pub fn prune_feat_choices(&mut self) {
        if !self.all_feats.is_empty() {
            let active: Vec<FeatSource> = self
                .active_feats()
                .into_iter()
                .map(|(source, _)| source)
                .collect();
            let items_known = !self.all_items.is_empty();
            let keys: Vec<String> = self
                .builder
                .grant_choices
                .keys()
                .filter(|k| k.starts_with("feat:"))
                .cloned()
                .collect();
            let mut remove: Vec<String> = Vec::new();
            let mut keep: Vec<(String, Vec<String>)> = Vec::new();
            for key in keys {
                let Some((source, part)) = parse_key(&key) else {
                    remove.push(key);
                    continue;
                };
                if !active.contains(&source) {
                    remove.push(key);
                    continue;
                }
                let Some(choice) = self.feat_choices(source).into_iter().find(|c| c.key == key)
                else {
                    remove.push(key);
                    continue;
                };
                // Without compendium items a tool list is empty for now, so its
                // picks are kept until the items load.
                let is_tool = matches!(part, FeatPart::Tool | FeatPart::SkillOrTool);
                if is_tool && !items_known {
                    continue;
                }
                keep.push((key, choice.picks));
            }
            for key in remove {
                self.builder.grant_choices.remove(&key);
            }
            for (key, picks) in keep {
                if picks.is_empty() {
                    self.builder.grant_choices.remove(&key);
                } else {
                    self.builder.grant_choices.insert(key, picks);
                }
            }
        }
        self.sync_feat_abilities();
    }
}

/// The proficiencies one feat gives, as rows of
/// `POST /characters/{id}/proficiencies/batch`.
#[derive(Debug, Clone, PartialEq)]
pub struct FeatProficiencies {
    pub source: FeatSource,
    pub feat_name: String,
    pub rows: Vec<JsonValue>,
}

fn proficiency_row(
    category: &str,
    name: &str,
    proficiency_type: &str,
    grant_key: String,
) -> JsonValue {
    json!({
        "category": category,
        "name": name,
        "proficiency_type": proficiency_type,
        "source": "feat",
        "grant_key": grant_key,
    })
}

impl Core {
    /// Proficiencies of every feat that is taken now. Feats with nothing to
    /// send are left out.
    pub fn feat_proficiencies(&self) -> Vec<FeatProficiencies> {
        self.active_feats()
            .into_iter()
            .filter_map(|(source, feat)| {
                let rows = self.feat_rows(source, feat);
                (!rows.is_empty()).then(|| FeatProficiencies {
                    source,
                    feat_name: feat.name.clone(),
                    rows,
                })
            })
            .collect()
    }

    /// Index of the ability the player picked for a Resilient-style save.
    fn ability_pick_index(&self, source: FeatSource, feat: &Feat) -> Option<usize> {
        let grant = grant_of(feat);
        let pick = grant.pick.as_ref()?;
        let name = self
            .picked(&choice_key(source, FeatPart::Ability))
            .into_iter()
            .next()?;
        let index = stat_index(&name)?;
        pick.options.contains(&index).then_some(index)
    }

    /// Rows of one feat: its fixed grants and its picks. Proficiencies come
    /// first and expertise after them, so a skill picked here can be raised.
    fn feat_rows(&self, source: FeatSource, feat: &Feat) -> Vec<JsonValue> {
        let Some(rule) = rule_for(&feat.name, feat.source_slug.as_deref().unwrap_or("")) else {
            return Vec::new();
        };
        let prefix = source.prefix();
        let mut proficient: Vec<JsonValue> = Vec::new();
        let mut expert: Vec<JsonValue> = Vec::new();

        for pick in rule.picks {
            match *pick {
                Pick::AllSkills => {
                    for skill in class::ALL_STANDARD_SKILLS {
                        proficient.push(proficiency_row(
                            "skill",
                            &skill.to_lowercase(),
                            "proficiency",
                            format!("{prefix}:skill"),
                        ));
                    }
                }
                Pick::FixedSkill(skill) => proficient.push(proficiency_row(
                    "skill",
                    &skill.to_lowercase(),
                    "proficiency",
                    format!("{prefix}:skill"),
                )),
                Pick::FixedTool(tool) => proficient.push(proficiency_row(
                    "tool",
                    &tool.to_lowercase(),
                    "proficiency",
                    format!("{prefix}:tool"),
                )),
                Pick::FixedExpertise(skill) => expert.push(proficiency_row(
                    "skill",
                    &skill.to_lowercase(),
                    "expertise",
                    format!("{prefix}:expertise"),
                )),
                Pick::SavingThrow => {
                    if let Some(index) = self.ability_pick_index(source, feat) {
                        proficient.push(proficiency_row(
                            "saving_throw",
                            STAT_KEYS[index],
                            "proficiency",
                            format!("{prefix}:save"),
                        ));
                    }
                }
                _ => {}
            }
        }

        for choice in self.feat_choices(source) {
            let Some((_, part)) = parse_key(&choice.key) else {
                continue;
            };
            // Skills the character has from other sources, for Keen Mind and
            // Observant: those become expertise rather than a new proficiency.
            let owned = class::proficient_skill_names_for(self, Some(choice.key.as_str()), true);
            for pick in &choice.picks {
                if let Some(skill) = canonical_skill(pick) {
                    let skill = skill.to_lowercase();
                    let already = owned.iter().any(|o| o.eq_ignore_ascii_case(&skill));
                    let as_expertise = part == FeatPart::Expertise
                        || (part == FeatPart::Skill && rule.owned_is_expertise && already);
                    if as_expertise {
                        expert.push(proficiency_row(
                            "skill",
                            &skill,
                            "expertise",
                            format!("{prefix}:expertise"),
                        ));
                    } else {
                        proficient.push(proficiency_row(
                            "skill",
                            &skill,
                            "proficiency",
                            format!("{prefix}:skill"),
                        ));
                    }
                } else if matches!(part, FeatPart::Tool | FeatPart::SkillOrTool) {
                    proficient.push(proficiency_row(
                        "tool",
                        &pick.to_lowercase(),
                        "proficiency",
                        format!("{prefix}:tool"),
                    ));
                }
            }
        }

        proficient.extend(expert);
        proficient
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::state::BuilderAsiChoice;
    use serde_json::json;

    #[test]
    fn keys_round_trip_for_every_origin() {
        let cases = [
            (
                FeatSource::Asi {
                    class_id: 7,
                    level: 4,
                },
                FeatPart::Skill,
                "feat:7:4:skill",
            ),
            (
                FeatSource::Background,
                FeatPart::Tool,
                "feat:background:tool",
            ),
            (
                FeatSource::Species,
                FeatPart::SkillOrTool,
                "feat:species:skilltool",
            ),
        ];
        for (source, part, text) in cases {
            assert_eq!(choice_key(source, part), text);
            assert_eq!(parse_key(text), Some((source, part)));
        }
    }

    #[test]
    fn other_keys_are_not_feat_choices() {
        assert_eq!(parse_key("class:xphb:wizard:scholar:2:expertise"), None);
        assert_eq!(parse_key("feat:7:4:weird"), None);
        assert_eq!(parse_key("feat:x:4:skill"), None);
    }

    #[test]
    fn fixed_ability_bumps_are_read() {
        let grant = parse_ability(&json!([{"dex": 1}]));
        assert_eq!(grant.fixed, vec![(1, 1)]);
        assert_eq!(grant.pick, None);
    }

    #[test]
    fn a_pick_reads_its_options_amount_and_default_max() {
        let grant = parse_ability(&json!([{"choose": {"from": ["int", "wis", "cha"]}}]));
        assert!(grant.fixed.is_empty());
        assert_eq!(
            grant.pick,
            Some(AbilityPick {
                options: vec![3, 4, 5],
                amount: 1,
                max: 20,
            })
        );
    }

    #[test]
    fn amount_and_max_are_read_when_given() {
        let grant = parse_ability(&json!([{"max": 30, "choose": {"from": ["str"], "amount": 2}}]));
        let pick = grant.pick.expect("a pick");
        assert_eq!((pick.amount, pick.max), (2, 30));
    }

    #[test]
    fn hidden_entries_are_skipped() {
        let grant = parse_ability(&json!([{"hidden": true, "con": 1}]));
        assert!(grant.fixed.is_empty());
    }

    #[test]
    fn a_score_at_the_maximum_is_not_offered() {
        let pick = AbilityPick {
            options: vec![0],
            amount: 1,
            max: 20,
        };
        assert!(ability_offered(19, &pick));
        assert!(!ability_offered(20, &pick));
    }

    #[test]
    fn skilled_offers_a_mixed_skill_or_tool_pick() {
        let rule = rule_for("Skilled", "XPHB").expect("Skilled rule");
        assert_eq!(rule.picks, &[Pick::SkillOrTool { count: 3 }]);
    }

    #[test]
    fn keen_mind_keeps_owned_skills_as_expertise() {
        let rule = rule_for("Keen Mind", "XPHB").expect("Keen Mind rule");
        assert!(rule.owned_is_expertise);
    }

    #[test]
    fn skill_expert_has_a_skill_and_an_expertise() {
        let rule = rule_for("Skill Expert", "TCE").expect("Skill Expert rule");
        assert_eq!(rule.picks.len(), 2);
        assert_eq!(rule.picks[1], Pick::Expertise { count: 1 });
    }

    #[test]
    fn resilient_asks_for_a_saving_throw() {
        let rule = rule_for("resilient", "PHB").expect("Resilient rule");
        assert_eq!(rule.picks, &[Pick::SavingThrow]);
    }

    #[test]
    fn a_feat_from_another_source_has_no_rule() {
        assert!(rule_for("Skilled", "XGE").is_none());
        assert!(rule_for("Alert", "PHB").is_none());
    }

    fn feat_json(id: i32, name: &str, source: &str, ability: JsonValue) -> JsonValue {
        json!({
            "id": id, "name": name, "source_id": 1, "source_slug": source,
            "prerequisite": null, "ability": ability, "entries": [], "has_uses": false
        })
    }

    fn core_with(feats: Vec<JsonValue>) -> Core {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.all_feats = feats
            .into_iter()
            .map(|v| serde_json::from_value(v).unwrap())
            .collect();
        core
    }

    /// Takes feat `id` as the background's feat, with Charisma at 20.
    fn background_feat(core: &mut Core, id: i32) {
        core.builder.background_feat_id = Some(id);
        core.builder.abilities = [10, 10, 10, 10, 10, 20];
        core.builder.bg_ability_bonuses = [0; 6];
    }

    #[test]
    fn a_pick_skips_a_score_already_at_the_maximum() {
        let mut core = core_with(vec![feat_json(
            1,
            "Ability Feat",
            "XPHB",
            json!([{"choose": {"from": ["int", "cha"]}}]),
        )]);
        background_feat(&mut core, 1);
        let choices = core.feat_choices(FeatSource::Background);
        assert_eq!(choices[0].key, "feat:background:ability");
        assert_eq!(choices[0].options, ["Intelligence"]);
        assert_eq!(choices[0].count, 1);
    }

    #[test]
    fn a_higher_maximum_offers_a_score_at_twenty() {
        let mut core = core_with(vec![feat_json(
            1,
            "Ability Feat",
            "XPHB",
            json!([{"max": 30, "choose": {"from": ["cha"]}}]),
        )]);
        background_feat(&mut core, 1);
        assert_eq!(
            core.feat_choices(FeatSource::Background)[0].options,
            ["Charisma"]
        );
    }

    #[test]
    fn a_fixed_increase_is_an_origin_bump_and_asks_nothing() {
        let mut core = core_with(vec![feat_json(1, "Fixed", "XPHB", json!([{"dex": 1}]))]);
        background_feat(&mut core, 1);
        assert_eq!(core.origin_feat_bumps(), [0, 1, 0, 0, 0, 0]);
        assert!(core.feat_choices(FeatSource::Background).is_empty());
    }

    #[test]
    fn skilled_offers_skills_and_tools_the_character_lacks() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder.skill_choices = vec!["Arcana".into()];
        let choices = core.feat_choices(FeatSource::Background);
        assert_eq!(choices.len(), 1);
        let c = &choices[0];
        assert_eq!(c.key, "feat:background:skilltool");
        assert_eq!(c.count, 3);
        assert!(c.options.contains(&"Stealth".to_string()));
        assert!(!c.options.contains(&"Arcana".to_string()));
    }

    #[test]
    fn skill_expert_can_give_expertise_in_the_skill_it_added() {
        let mut core = core_with(vec![feat_json(1, "Skill Expert", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder
            .grant_choices
            .insert("feat:background:skill".into(), vec!["Stealth".into()]);
        let choices = core.feat_choices(FeatSource::Background);
        let skill = choices
            .iter()
            .find(|c| c.key == "feat:background:skill")
            .unwrap();
        assert_eq!(skill.picks, ["Stealth"]);
        let expertise = choices
            .iter()
            .find(|c| c.key == "feat:background:expertise")
            .unwrap();
        assert_eq!(expertise.count, 1);
        assert!(expertise.options.contains(&"Stealth".to_string()));
    }

    #[test]
    fn keen_mind_keeps_a_skill_the_character_has() {
        let mut core = core_with(vec![feat_json(1, "Keen Mind", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder.skill_choices = vec!["Arcana".into()];
        let c = &core.feat_choices(FeatSource::Background)[0];
        assert_eq!(c.key, "feat:background:skill");
        assert!(c.options.contains(&"Arcana".to_string()));
        assert!(c.options.contains(&"History".to_string()));
        assert!(!c.options.contains(&"Stealth".to_string()));
    }

    #[test]
    fn a_replaced_feat_drops_its_picks() {
        let mut core = core_with(vec![
            feat_json(1, "Skilled", "XPHB", json!(null)),
            feat_json(2, "Alert", "XPHB", json!(null)),
        ]);
        background_feat(&mut core, 1);
        core.builder
            .grant_choices
            .insert("feat:background:skilltool".into(), vec!["Stealth".into()]);
        core.builder.background_feat_id = Some(2);
        core.prune_feat_choices();
        assert!(
            !core
                .builder
                .grant_choices
                .contains_key("feat:background:skilltool")
        );
    }

    #[test]
    fn a_level_the_class_has_not_reached_drops_its_picks() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        core.builder.structured_asi_choices.push(BuilderAsiChoice {
            class_id: 7,
            level: 4,
            bumps: [0; 6],
            feat_id: Some(1),
            label: "Skilled".into(),
        });
        core.builder
            .grant_choices
            .insert("feat:7:4:skilltool".into(), vec!["Stealth".into()]);
        core.prune_feat_choices();
        assert!(
            !core
                .builder
                .grant_choices
                .contains_key("feat:7:4:skilltool")
        );

        // Once the class reaches the level, the same pick stays.
        core.builder.class_id = Some(7);
        core.builder.level = 4;
        core.builder
            .grant_choices
            .insert("feat:7:4:skilltool".into(), vec!["Stealth".into()]);
        core.prune_feat_choices();
        assert!(
            core.builder
                .grant_choices
                .contains_key("feat:7:4:skilltool")
        );
    }

    #[test]
    fn without_a_compendium_nothing_is_dropped() {
        let mut core = core_with(Vec::new());
        core.builder
            .grant_choices
            .insert("feat:background:skilltool".into(), vec!["Stealth".into()]);
        core.prune_feat_choices();
        assert!(
            core.builder
                .grant_choices
                .contains_key("feat:background:skilltool")
        );
    }

    #[test]
    fn crafter_without_items_has_nothing_to_pick() {
        let mut core = core_with(vec![feat_json(1, "Crafter", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        let choices = core.feat_choices(FeatSource::Background);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].count, 0);
        assert!(choices[0].is_complete());
        assert_eq!(core.unfinished_feat_choice(), None);
    }

    #[test]
    fn the_unfinished_choice_names_its_feat() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        assert_eq!(core.unfinished_feat_choice(), Some("Skilled".to_string()));
    }

    fn rows_of(core: &Core, source: FeatSource) -> Vec<JsonValue> {
        core.feat_proficiencies()
            .into_iter()
            .find(|fp| fp.source == source)
            .map(|fp| fp.rows)
            .unwrap_or_default()
    }

    #[test]
    fn skilled_picks_become_skill_rows_with_their_key() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder.grant_choices.insert(
            "feat:background:skilltool".into(),
            vec!["Stealth".into(), "Insight".into()],
        );
        let rows = rows_of(&core, FeatSource::Background);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["category"], "skill");
        assert_eq!(rows[0]["name"], "stealth");
        assert_eq!(rows[0]["proficiency_type"], "proficiency");
        assert_eq!(rows[0]["source"], "feat");
        assert_eq!(rows[0]["grant_key"], "feat:background:skill");
    }

    #[test]
    fn keen_mind_owned_skill_becomes_expertise_and_a_new_one_proficiency() {
        let mut core = core_with(vec![feat_json(1, "Keen Mind", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder.skill_choices = vec!["Arcana".into()];
        core.builder
            .grant_choices
            .insert("feat:background:skill".into(), vec!["Arcana".into()]);
        let rows = rows_of(&core, FeatSource::Background);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["proficiency_type"], "expertise");
        assert_eq!(rows[0]["grant_key"], "feat:background:expertise");

        core.builder
            .grant_choices
            .insert("feat:background:skill".into(), vec!["History".into()]);
        let rows = rows_of(&core, FeatSource::Background);
        assert_eq!(rows[0]["proficiency_type"], "proficiency");
        assert_eq!(rows[0]["grant_key"], "feat:background:skill");
    }

    #[test]
    fn skill_expert_puts_expertise_after_the_skill_it_adds() {
        let mut core = core_with(vec![feat_json(1, "Skill Expert", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder
            .grant_choices
            .insert("feat:background:skill".into(), vec!["Stealth".into()]);
        core.builder
            .grant_choices
            .insert("feat:background:expertise".into(), vec!["Stealth".into()]);
        let rows = rows_of(&core, FeatSource::Background);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["proficiency_type"], "proficiency");
        assert_eq!(rows[1]["proficiency_type"], "expertise");
    }

    #[test]
    fn boon_of_skill_gives_every_skill_then_an_expertise_pick() {
        let mut core = core_with(vec![feat_json(1, "Boon of Skill", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder
            .grant_choices
            .insert("feat:background:expertise".into(), vec!["Stealth".into()]);
        let rows = rows_of(&core, FeatSource::Background);
        assert_eq!(rows.len(), 19);
        assert!(
            rows[..18]
                .iter()
                .all(|r| r["proficiency_type"] == "proficiency")
        );
        assert_eq!(rows[18]["proficiency_type"], "expertise");
        assert_eq!(rows[18]["name"], "stealth");
    }

    #[test]
    fn chef_grants_its_tool_without_a_pick() {
        let mut core = core_with(vec![feat_json(1, "Chef", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        let rows = rows_of(&core, FeatSource::Background);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["category"], "tool");
        assert_eq!(rows[0]["name"], "cook's utensils");
        assert_eq!(rows[0]["grant_key"], "feat:background:tool");
    }

    #[test]
    fn origin_increases_are_added_to_create_scores_only() {
        let mut core = core_with(vec![feat_json(1, "Fixed", "XPHB", json!([{"dex": 1}]))]);
        background_feat(&mut core, 1);
        // The save sends the origin bumps on create: base plus the feat's +1.
        let scores = core.builder_final_scores();
        assert_eq!(scores[1], 11);
        assert_eq!(core.origin_feat_bumps()[1], 1);
    }

    #[test]
    fn edit_mode_does_not_offer_the_origin_feats() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder.mode = BuilderMode::Edit {
            character_id: uuid::Uuid::nil(),
            baseline: Box::new(crate::builder::submission::EditBaseline {
                character_id: uuid::Uuid::nil(),
                character: crate::models::character::Character::default(),
                name: "Old".into(),
                class_id: None,
                level: 1,
                subclass_id: None,
                classes: Vec::new(),
                proficiencies: Vec::new(),
                completed_points: Vec::new(),
                weapon_mastery_choices: Vec::new(),
                known_spells: Vec::new(),
            }),
        };
        assert!(core.active_feats().is_empty());
        assert!(core.feat_proficiencies().is_empty());
    }

    #[test]
    fn asi_skill_offer_skips_an_owned_background_skill_but_keeps_a_pick() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        core.builder.structured_asi_choices.push(BuilderAsiChoice {
            class_id: 7,
            level: 4,
            bumps: [0; 6],
            feat_id: Some(1),
            label: "Skilled".into(),
        });
        core.builder.class_id = Some(7);
        core.builder.level = 4;
        // Arcana is the background's skill: not offered fresh, but kept once picked.
        core.builder.background_skill_replacements = vec!["Arcana".into()];
        let asi = FeatSource::Asi {
            class_id: 7,
            level: 4,
        };
        let c = &core.feat_choices(asi)[0];
        assert!(!c.options.contains(&"Arcana".to_string()));
        assert!(c.options.contains(&"Stealth".to_string()));

        core.builder
            .grant_choices
            .insert("feat:7:4:skilltool".into(), vec!["Arcana".into()]);
        let c = &core.feat_choices(asi)[0];
        assert_eq!(c.picks, ["Arcana"]);
    }

    #[test]
    fn a_background_feat_never_keeps_a_skill_the_class_also_gives() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder.skill_choices = vec!["Arcana".into()];
        core.builder
            .grant_choices
            .insert("feat:background:skill".into(), vec!["Arcana".into()]);
        let c = &core.feat_choices(FeatSource::Background)[0];
        assert!(!c.options.contains(&"Arcana".to_string()));
        assert!(c.options.contains(&"Stealth".to_string()));
    }

    #[test]
    fn a_class_skill_is_never_offered_to_a_feat_asi() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        core.builder.structured_asi_choices.push(BuilderAsiChoice {
            class_id: 7,
            level: 4,
            bumps: [0; 6],
            feat_id: Some(1),
            label: "Skilled".into(),
        });
        core.builder.class_id = Some(7);
        core.builder.level = 4;
        core.builder.skill_choices = vec!["Arcana".into()];
        let c = &core.feat_choices(FeatSource::Asi {
            class_id: 7,
            level: 4,
        })[0];
        assert!(!c.options.contains(&"Arcana".to_string()));
    }

    /// A Wizard at level 4 whose ASI slot is about to take `feat_id`.
    fn asi_core(feat_id: i32, feats: Vec<JsonValue>) -> Core {
        let mut core = core_with(feats);
        core.builder.class_id = Some(7);
        core.builder.level = 4;
        core.builder.progression_slot_level = Some(4);
        core.builder.abilities = [10, 10, 10, 10, 10, 10];
        let feat = core
            .all_feats
            .iter()
            .find(|f| f.id == feat_id)
            .cloned()
            .expect("feat");
        crate::builder::asi::choose_feat(&mut core, &feat);
        core
    }

    #[test]
    fn a_feat_asi_opens_its_choices_one_after_another() {
        // Skill Expert: a skill pick, then expertise in the skill it gave.
        let mut core = asi_core(1, vec![feat_json(1, "Skill Expert", "XPHB", json!(null))]);
        assert!(crate::builder::asi::open_asi_feat_picker(&mut core));
        let picker = core.builder.active_grant_picker.take().expect("picker");
        assert_eq!(picker.grant_key.as_deref(), Some("feat:7:4:skill"));
        assert_eq!(picker.title, "Skill Expert: Skill");

        core.builder
            .grant_choices
            .insert("feat:7:4:skill".into(), vec!["Stealth".into()]);
        assert!(core.open_next_feat_picker_after("feat:7:4:skill"));
        let picker = core.builder.active_grant_picker.take().expect("picker");
        assert_eq!(picker.grant_key.as_deref(), Some("feat:7:4:expertise"));
        assert_eq!(picker.options, ["Stealth"]);

        core.builder
            .grant_choices
            .insert("feat:7:4:expertise".into(), vec!["Stealth".into()]);
        assert!(!core.open_next_feat_picker_after("feat:7:4:expertise"));
        assert!(core.builder.active_grant_picker.is_none());
    }

    #[test]
    fn an_escape_is_not_forced_and_a_finished_choice_is_not_reopened() {
        let mut core = asi_core(1, vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        // Nothing picked yet: the next open choice exists, but the caller chose to close.
        assert!(core.open_next_feat_picker(FeatSource::Asi {
            class_id: 7,
            level: 4
        }));
        core.builder.active_grant_picker = None;
        // Once the count is met, the same choice is not offered again.
        core.builder.grant_choices.insert(
            "feat:7:4:skilltool".into(),
            vec!["Stealth".into(), "Insight".into(), "Athletics".into()],
        );
        assert!(!core.open_next_feat_picker(FeatSource::Asi {
            class_id: 7,
            level: 4
        }));
    }

    #[test]
    fn the_same_background_feat_reopens_its_first_choice() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        assert!(core.choose_background_feat(1), "a new feat is a change");
        core.builder.grant_choices.insert(
            "feat:background:skilltool".into(),
            vec!["Stealth".into(), "Insight".into(), "Athletics".into()],
        );
        assert!(
            !core.choose_background_feat(1),
            "the same feat is no change"
        );
        assert!(
            core.builder
                .grant_choices
                .contains_key("feat:background:skilltool")
        );
        assert!(core.reopen_first_feat_picker(FeatSource::Background));
        let picker = core.builder.active_grant_picker.take().expect("picker");
        assert_eq!(
            picker.grant_key.as_deref(),
            Some("feat:background:skilltool")
        );
        assert_eq!(picker.selected.len(), 3);
    }

    #[test]
    fn a_new_background_feat_drops_the_old_feats_picks() {
        let mut core = core_with(vec![
            feat_json(1, "Skilled", "XPHB", json!(null)),
            feat_json(2, "Chef", "XPHB", json!(null)),
        ]);
        core.choose_background_feat(1);
        core.builder
            .grant_choices
            .insert("feat:background:skilltool".into(), vec!["Stealth".into()]);
        assert!(core.choose_background_feat(2));
        assert!(
            !core
                .builder
                .grant_choices
                .contains_key("feat:background:skilltool")
        );
    }

    #[test]
    fn the_ability_picker_shows_the_score_before_and_after() {
        let mut core = core_with(vec![feat_json(
            1,
            "Ability Feat",
            "XPHB",
            json!([{"choose": {"from": ["int", "cha"]}}]),
        )]);
        background_feat(&mut core, 1);
        // Charisma is 20 from the setup: at the maximum, so it is not offered.
        assert_eq!(
            core.ability_pick_preview("feat:background:ability", "Charisma"),
            None
        );
        assert_eq!(
            core.ability_pick_preview("feat:background:ability", "Intelligence"),
            Some((10, 11))
        );
        // Once saved, the pick is taken out of the total: still shows the base.
        core.builder.grant_choices.insert(
            "feat:background:ability".into(),
            vec!["Intelligence".into()],
        );
        assert_eq!(
            core.ability_pick_preview("feat:background:ability", "Intelligence"),
            Some((10, 11))
        );
    }

    #[test]
    fn create_mode_shows_no_ability_preview_before_scores_are_entered() {
        let mut core = core_with(vec![feat_json(
            1,
            "Ability Feat",
            "XPHB",
            json!([{"choose": {"from": ["int", "cha"]}}]),
        )]);
        background_feat(&mut core, 1);
        core.builder.abilities = [10; 6];
        assert_eq!(
            core.ability_pick_preview("feat:background:ability", "Intelligence"),
            None
        );
        core.builder.abilities = [10, 10, 10, 10, 10, 12];
        assert_eq!(
            core.ability_pick_preview("feat:background:ability", "Intelligence"),
            Some((10, 11))
        );
    }

    #[test]
    fn a_fixed_tool_grant_is_not_offered_again() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        core.backgrounds = vec![
            serde_json::from_value(json!({
                "id": 9, "name": "Charlatan", "source_id": 1, "source_slug": "XPHB",
                "skill_proficiencies": [{"deception": true, "sleight of hand": true}],
                "tool_proficiencies": [{"forgery kit": true}],
                "entries": [], "has_uses": false,
            }))
            .expect("background"),
        ];
        core.builder.bg_id = Some(9);
        assert_eq!(core.fixed_tool_names(), vec!["Forgery Kit".to_string()]);
    }

    #[test]
    fn the_summary_lists_each_feat_with_its_picks() {
        let mut core = core_with(vec![feat_json(1, "Skill Expert", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder
            .grant_choices
            .insert("feat:background:skill".into(), vec!["Stealth".into()]);
        core.builder
            .grant_choices
            .insert("feat:background:expertise".into(), vec!["Stealth".into()]);
        assert_eq!(
            core.feat_summary_lines(),
            vec!["Skill Expert: Stealth, Stealth (expertise)".to_string()]
        );
    }

    #[test]
    fn a_count_of_three_skills_reads_as_a_title() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        let choice = core.feat_choices(FeatSource::Background)[0].clone();
        assert_eq!(choice.counted_label(), "3 skills or tools");
        assert_eq!(
            core.feat_choice_title(Some(&choice.key), &choice.counted_label()),
            "Skilled: 3 skills or tools"
        );
        // Without a key the title is just the label.
        assert_eq!(core.feat_choice_title(None, "Expertise"), "Expertise");
    }

    #[test]
    fn feat_picks_survive_a_draft_round_trip() {
        let mut core = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        background_feat(&mut core, 1);
        core.builder
            .grant_choices
            .insert("feat:background:skilltool".into(), vec!["Stealth".into()]);
        let draft = core.to_draft();
        let text = serde_json::to_string(&draft).unwrap();
        let back: crate::builder::draft::BuilderDraft = serde_json::from_str(&text).unwrap();
        let mut fresh = core_with(vec![feat_json(1, "Skilled", "XPHB", json!(null))]);
        fresh.apply_draft(&back);
        assert_eq!(
            fresh.builder.grant_choices.get("feat:background:skilltool"),
            Some(&vec!["Stealth".to_string()])
        );
    }
}
