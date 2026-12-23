//! Short shows over the screen, such as for damage or a natural 20. The app only
//! says what happened; the theme's style sheet draws it, or leaves it hidden.

use dioxus::prelude::*;

use super::look::{Lettering, use_look};
use crate::theme::Look;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moment {
    /// Another tab, further on or back.
    Turn {
        forward: bool,
    },
    /// Hit points won or lost.
    Hit(i32),
    /// A natural 20.
    Best {
        attack: bool,
    },
    /// A natural 1.
    Worst,
    Rest {
        long: bool,
    },
}

impl Moment {
    /// The classes for the style sheet.
    fn class(self) -> &'static str {
        match self {
            Self::Turn { forward: true } => "moment turn",
            Self::Turn { forward: false } => "moment turn back-turn",
            Self::Hit(points) if points < 0 => "moment damage-taken",
            Self::Hit(_) => "moment healed",
            Self::Best { .. } => "moment best",
            Self::Worst => "moment worst",
            Self::Rest { .. } => "moment rest",
        }
    }

    fn text(self) -> String {
        match self {
            Self::Turn { .. } => String::new(),
            Self::Hit(points) => format!("{points:+}").replace('-', "−"),
            Self::Best { attack: true } => "Critical!".into(),
            Self::Best { attack: false } => "Natural 20!".into(),
            Self::Worst => "Natural 1".into(),
            Self::Rest { long: true } => "Long rest".into(),
            Self::Rest { long: false } => "Short rest".into(),
        }
    }

    /// Milliseconds until it is taken off the page.
    fn length(self) -> u32 {
        match self {
            Self::Turn { .. } => 700,
            Self::Hit(_) => 1100,
            Self::Best { .. } | Self::Worst => 2400,
            Self::Rest { .. } => 1900,
        }
    }
}

impl Look {
    /// How long a tab stays before the next one, in milliseconds.
    pub fn turn(self) -> u32 {
        if self.calm { 0 } else { self.theme.turn }
    }
}

/// Lets time pass on the page. No time for a player whose phone leaves out
/// animations.
pub async fn wait(milliseconds: u32) {
    if milliseconds == 0 {
        return;
    }
    let _ = document::eval(&format!(
        r#"
        if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {{
            await new Promise((done) => setTimeout(done, {milliseconds}));
        }}
        return true;
        "#
    ))
    .join::<bool>()
    .await;
}

/// The moment on screen, with a number of its own.
#[derive(Clone, Copy)]
struct Stage(Signal<Option<(u64, Moment)>>);

pub fn use_stage() {
    use_context_provider(|| Stage(Signal::new(None)));
}

/// Shows a moment, in place of one that is still on.
pub fn use_play() -> Callback<Moment> {
    let mut stage = use_context::<Stage>().0;
    use_callback(move |moment| {
        let now = *stage.peek();
        // The hit points that a rest gives back are part of the rest.
        if matches!(
            (now, moment),
            (Some((_, Moment::Rest { .. })), Moment::Hit(_))
        ) {
            return;
        }
        let number = now.map_or(0, |(number, _)| number + 1);
        stage.set(Some((number, moment)));
    })
}

#[component]
pub fn MomentLayer() -> Element {
    let mut stage = use_context::<Stage>().0;
    let look = use_look();
    use_effect(move || {
        let Some((number, moment)) = stage() else {
            return;
        };
        spawn(async move {
            wait(moment.length()).await;
            if stage.peek().is_some_and(|(now, _)| now == number) {
                stage.set(None);
            }
        });
    });
    let Some((number, moment)) = stage() else {
        return rsx! {};
    };
    if look().calm {
        return rsx! {};
    }
    let text = moment.text();
    rsx! {
        // The key starts the animations again when the same moment follows.
        for number in [number] {
            div { key: "{number}", class: moment.class(), aria_hidden: true,
                Shapes {}
                if !text.is_empty() {
                    p { Lettering { text: text.clone() } }
                }
            }
        }
    }
}

/// Uncovers a screen that has just opened.
#[component]
pub fn Curtain() -> Element {
    rsx! {
        div { class: "moment curtain", aria_hidden: true, Shapes {} }
    }
}

/// Nothing by themselves; a theme gives them a place and a color.
#[component]
fn Shapes() -> Element {
    rsx! {
        for i in 0..4 {
            b { key: "{i}" }
        }
    }
}
