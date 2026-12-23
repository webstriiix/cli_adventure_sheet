//! Parts that a theme can draw in its own way, and the choice of a theme.

use dioxus::prelude::*;

use super::use_send;
use crate::theme::{Look, THEMES};
use crate::worker::Command;

pub fn use_look() -> Memo<Look> {
    use_context()
}

/// A title. Some themes want every letter in an element of its own; the reader
/// of the screen still gets the whole text.
#[component]
pub fn Lettering(text: String) -> Element {
    let look = use_look();
    if !look().theme.cut_titles || !can_cut(&text) {
        return rsx! { "{text}" };
    }
    rsx! {
        span { class: "cut", role: "img", aria_label: "{text}",
            for (i, word) in text.split_whitespace().enumerate() {
                span { key: "{i}",
                    for (i, letter) in word.chars().enumerate() {
                        i { key: "{i}", "{letter}" }
                    }
                }
            }
        }
    }
}

/// Whether every letter stands alone. Joined scripts, accents of their own, and
/// emoji do not.
fn can_cut(text: &str) -> bool {
    text.chars()
        .all(|letter| letter < '\u{250}' || letter == '−')
}

/// Marks for what is left of a few uses.
#[component]
pub fn Pips(on: i32, of: i32) -> Element {
    rsx! {
        span { class: "pips",
            for i in 0..of {
                i { key: "{i}", class: if i < on { "pip on" } else { "pip" } }
            }
        }
    }
}

#[component]
pub fn LookPicker() -> Element {
    let look = use_look();
    let send = use_send();
    rsx! {
        h2 { "Theme" }
        div { class: "themes",
            for theme in &THEMES {
                button {
                    key: "{theme.id}",
                    aria_pressed: look().theme.id == theme.id,
                    onclick: move |_| send(Command::SetLook(Look { theme, ..look() })),
                    b { "{theme.name}" }
                    small { "{theme.about}" }
                }
            }
        }
        label { class: "check",
            input {
                r#type: "checkbox",
                checked: look().calm,
                onchange: move |event| {
                    let calm = event.checked();
                    send(Command::SetLook(Look { calm, ..look() }));
                },
            }
            "Fewer animations"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_letters_that_stand_alone_are_cut() {
        assert!(can_cut("Zoë d'Arc 2"));
        assert!(can_cut("−8"));
        assert!(!can_cut("e\u{301}"));
        assert!(!can_cut("नमस्ते"));
        assert!(!can_cut("🐉"));
    }
}
