//! How the app looks. All themes share the screens and their layout. A theme is
//! a style sheet, its fonts, and a few settings; it runs no code. One is part of the
//! app, and the player downloads the others (see [`crate::downloads`]).

use std::io;
use std::sync::{Arc, OnceLock};

use adventure_sheet_core::utils::storage;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dice::DiceShow;

mod figure;

pub use figure::figure;

const LAYOUT: &str = include_str!("../assets/main.css");
/// The file with the player's choice.
const SETTING: &str = "look.json";
/// What a packed theme must fit. Raise it, here and in `themes/pack.py`, when a
/// change of the layout breaks themes that were packed before.
pub const FORMAT: u32 = 1;

#[derive(Debug)]
pub struct Theme {
    /// Saved as the player's choice, so it must stay the same.
    pub id: String,
    pub name: String,
    pub about: String,
    /// Everything for the page's `style` element.
    pub css: String,
    /// Put every letter of a title in an element of its own.
    pub cut_titles: bool,
    /// Draw the character on the first tab.
    pub figure: bool,
    /// How long the old tab stays, in milliseconds, for a [`Moment::Turn`] to
    /// cover it. 0 changes the tab at once.
    ///
    /// [`Moment::Turn`]: crate::screens::moment::Moment::Turn
    pub turn: u32,
    pub dice: DiceShow,
}

/// A theme as `themes/pack.py` writes it.
#[derive(Deserialize)]
struct Packed {
    format: u32,
    id: String,
    name: String,
    about: String,
    style: String,
    fonts: Vec<Font>,
    cut_titles: bool,
    figure: bool,
    turn: u32,
    dice: DiceShow,
}

#[derive(Deserialize)]
struct Font {
    family: String,
    weight: u32,
    italic: bool,
    /// In base64.
    woff2: String,
}

impl Theme {
    /// The one that is always there, also without internet.
    pub fn built_in() -> Arc<Self> {
        static PLAIN: OnceLock<Arc<Theme>> = OnceLock::new();
        PLAIN
            .get_or_init(|| {
                Arc::new(Self {
                    id: "plain".into(),
                    name: "Plain".into(),
                    about: "Calm and dark, without effects".into(),
                    css: [LAYOUT, include_str!("../assets/plain.css")].join("\n"),
                    cut_titles: false,
                    figure: false,
                    turn: 0,
                    dice: DiceShow::Table,
                })
            })
            .clone()
    }

    pub fn unpack(content: &[u8]) -> Result<Self, String> {
        let packed: Packed = serde_json::from_slice(content).map_err(|e| e.to_string())?;
        if packed.format != FORMAT {
            return Err("it is for another version of the app".into());
        }
        if loads_something(&packed.style) {
            return Err("its style sheet loads something from elsewhere".into());
        }
        let fonts: String = packed.fonts.iter().map(Font::css).collect();
        Ok(Self {
            // The theme comes last, so it can change the layout's rules.
            css: [&fonts, LAYOUT, &packed.style].join("\n"),
            id: packed.id,
            name: packed.name,
            about: packed.about,
            cut_titles: packed.cut_titles,
            figure: packed.figure,
            turn: packed.turn,
            dice: packed.dice,
        })
    }
}

/// Whether a style sheet needs more than itself. A theme works without internet,
/// and nobody else learns when it is used.
fn loads_something(css: &str) -> bool {
    let css = css.to_ascii_lowercase();
    css.contains("@import")
        || css.split("url(").skip(1).any(|link| {
            let link = link.trim_start().trim_start_matches(['"', '\'']);
            !link.starts_with("data:")
        })
}

impl Font {
    fn css(&self) -> String {
        let Self {
            family,
            weight,
            woff2,
            ..
        } = self;
        let style = if self.italic { "italic" } else { "normal" };
        format!(
            "@font-face {{ font-family: \"{family}\"; font-weight: {weight}; font-style: {style}; \
             src: url(data:font/woff2;base64,{woff2}) format(\"woff2\"); }}\n"
        )
    }
}

/// How the app looks now.
#[derive(Clone)]
pub struct Look {
    pub theme: Arc<Theme>,
    /// Leave out what moves.
    pub calm: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::built_in(),
            calm: false,
        }
    }
}

impl PartialEq for Look {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.theme, &other.theme) && self.calm == other.calm
    }
}

impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}, calm: {}", self.theme.id, self.calm)
    }
}

/// What the player chose. The theme may not be on the phone.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub theme: String,
    pub calm: bool,
}

impl Choice {
    pub fn load() -> Option<Self> {
        Self::parse(&storage::load_setting(SETTING)?)
    }

    pub fn save(&self) -> io::Result<()> {
        storage::save_setting(SETTING, &self.to_text())
    }

    fn to_text(&self) -> String {
        json!({ "theme": self.theme, "calm": self.calm }).to_string()
    }

    fn parse(text: &str) -> Option<Self> {
        let saved: Value = serde_json::from_str(text).ok()?;
        Some(Self {
            theme: saved["theme"].as_str()?.to_string(),
            calm: saved["calm"] == true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The variables that a style sheet reads or sets.
    fn variables<'a>(css: &'a str, before: &str, after: char) -> Vec<&'a str> {
        css.split(before)
            .skip(1)
            .filter_map(|rest| rest.split_once(after))
            .map(|(name, _)| name)
            .filter(|name| name.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
            .collect()
    }

    #[test]
    fn every_theme_sets_what_the_layout_needs() {
        let needed = variables(LAYOUT, "var(--", ')');
        assert!(needed.contains(&"page"));
        let mut styles = vec![include_str!("../assets/plain.css").to_string()];
        for folder in std::fs::read_dir("themes").unwrap() {
            styles.extend(std::fs::read_to_string(
                folder.unwrap().path().join("style.css"),
            ));
        }
        assert!(styles.len() > 1);
        for style in &styles {
            let set = variables(style, "--", ':');
            for name in &needed {
                assert!(set.contains(name), "--{name} is missing in: {style:.200}");
            }
        }
    }

    #[test]
    fn a_theme_that_loads_something_is_refused() {
        for css in [
            "@import 'a.css';",
            "a { background: url(https://example.com/a.png) }",
            "a { background: URL( \"//example.com\" ) }",
        ] {
            assert!(loads_something(css), "{css}");
        }
        assert!(!loads_something(
            "a { background: url('data:image/svg+xml,') }"
        ));
    }

    #[test]
    fn a_choice_is_kept() {
        let choice = Choice {
            theme: "poster".into(),
            calm: true,
        };
        assert_eq!(Choice::parse(&choice.to_text()), Some(choice));
        assert_eq!(Choice::parse("?"), None);
    }
}
