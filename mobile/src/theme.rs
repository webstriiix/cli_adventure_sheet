//! How the app looks. All themes share the screens and their layout. A theme is
//! a style sheet, its fonts, and an entry in [`THEMES`]; it runs no code.

use std::io;
use std::sync::OnceLock;

use adventure_sheet_core::utils::storage;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

mod figure;

pub use figure::figure;

const LAYOUT: &str = include_str!("../assets/main.css");
/// The file with the player's choice.
const SETTING: &str = "look.json";

pub struct Theme {
    /// Saved as the player's choice, so it must stay the same.
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    style: &'static str,
    fonts: &'static [Font],
    /// Put every letter of a title in an element of its own.
    pub cut_titles: bool,
    /// Draw the character on the first tab.
    pub figure: bool,
    /// How long the old tab stays, in milliseconds, for a [`Moment::Turn`] to
    /// cover it. 0 changes the tab at once.
    ///
    /// [`Moment::Turn`]: crate::screens::moment::Moment::Turn
    pub turn: u32,
    /// How much larger than normal a few dice may be. What they look like is up to
    /// the style sheet.
    pub dice_size: f32,
}

struct Font {
    family: &'static str,
    weight: u32,
    italic: bool,
    woff2: &'static [u8],
}

/// The first one is what a new player sees.
pub static THEMES: [Theme; 2] = [
    Theme {
        id: "poster",
        name: "Poster",
        about: "Loud and slanted, in the color of the class",
        style: include_str!("../assets/themes/poster.css"),
        fonts: &[
            Font {
                family: "Anton",
                weight: 400,
                italic: false,
                woff2: include_bytes!("../assets/fonts/anton.woff2"),
            },
            Font {
                family: "Alfa Slab One",
                weight: 400,
                italic: false,
                woff2: include_bytes!("../assets/fonts/alfa-slab-one.woff2"),
            },
            Font {
                family: "Abril Fatface",
                weight: 400,
                italic: false,
                woff2: include_bytes!("../assets/fonts/abril-fatface.woff2"),
            },
            Font {
                family: "Barlow Condensed",
                weight: 600,
                italic: false,
                woff2: include_bytes!("../assets/fonts/barlow-condensed-600.woff2"),
            },
            Font {
                family: "Barlow Condensed",
                weight: 900,
                italic: true,
                woff2: include_bytes!("../assets/fonts/barlow-condensed-900-italic.woff2"),
            },
        ],
        cut_titles: true,
        figure: true,
        turn: 190,
        dice_size: 1.9,
    },
    Theme {
        id: "plain",
        name: "Plain",
        about: "Calm and dark, without effects",
        style: include_str!("../assets/themes/plain.css"),
        fonts: &[],
        cut_titles: false,
        figure: false,
        turn: 0,
        dice_size: 1.0,
    },
];

impl Theme {
    /// Everything for the page's `style` element.
    pub fn css(&self) -> &'static str {
        static BUILT: [OnceLock<String>; THEMES.len()] = [const { OnceLock::new() }; THEMES.len()];
        let place = THEMES.iter().position(|theme| theme.id == self.id);
        BUILT[place.unwrap_or(0)].get_or_init(|| {
            let fonts: String = self.fonts.iter().map(Font::css).collect();
            // The theme comes last, so it can change the layout's rules.
            [&fonts, LAYOUT, self.style].join("\n")
        })
    }
}

impl Font {
    fn css(&self) -> String {
        let Self { family, weight, .. } = self;
        let style = if self.italic { "italic" } else { "normal" };
        let data = BASE64_STANDARD.encode(self.woff2);
        format!(
            "@font-face {{ font-family: \"{family}\"; font-weight: {weight}; font-style: {style}; \
             src: url(data:font/woff2;base64,{data}) format(\"woff2\"); }}\n"
        )
    }
}

/// What the player chose.
#[derive(Clone, Copy)]
pub struct Look {
    pub theme: &'static Theme,
    /// Leave out what moves.
    pub calm: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: &THEMES[0],
            calm: false,
        }
    }
}

impl PartialEq for Look {
    fn eq(&self, other: &Self) -> bool {
        self.theme.id == other.theme.id && self.calm == other.calm
    }
}

impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}, calm: {}", self.theme.id, self.calm)
    }
}

impl Look {
    pub fn load() -> Self {
        storage::load_setting(SETTING)
            .and_then(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    pub fn save(self) -> io::Result<()> {
        storage::save_setting(SETTING, &self.to_text())
    }

    fn to_text(self) -> String {
        json!({ "theme": self.theme.id, "calm": self.calm }).to_string()
    }

    /// A theme that is no longer there gives the first one.
    fn parse(text: &str) -> Option<Self> {
        let saved: Value = serde_json::from_str(text).ok()?;
        let theme = THEMES.iter().find(|theme| saved["theme"] == theme.id);
        Some(Self {
            theme: theme.unwrap_or(&THEMES[0]),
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
        for theme in &THEMES {
            let set = variables(theme.style, "--", ':');
            for name in &needed {
                assert!(set.contains(name), "{} does not set --{name}", theme.id);
            }
        }
    }

    #[test]
    fn themes_load_nothing_from_the_internet() {
        for theme in &THEMES {
            let css = theme.css();
            assert!(!css.contains("@import"), "{}", theme.id);
            assert!(!css.contains("url(http") && !css.contains("url(\"http"));
        }
    }

    #[test]
    fn a_choice_is_kept() {
        for theme in &THEMES {
            let look = Look { theme, calm: true };
            assert_eq!(Look::parse(&look.to_text()), Some(look));
        }
        let gone = Look::parse(r#"{"theme":"gone"}"#);
        assert_eq!(gone, Some(Look::default()));
        assert_eq!(Look::parse("?"), None);
    }
}
