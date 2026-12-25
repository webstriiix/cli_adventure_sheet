//! Parts that a theme can draw in its own way, and the choice of a theme.

use dioxus::prelude::*;

use super::use_send;
use crate::downloads::{Shelf, Step};
use crate::theme::Look;
use crate::worker::Command;

pub fn use_look() -> Memo<Look> {
    use_context()
}

/// What can be downloaded, for [`LookPicker`] and [`UpdateBar`].
#[derive(Clone, Copy)]
pub struct OnShelf(pub Memo<Shelf>);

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
    let Shelf {
        themes, trouble, ..
    } = use_context::<OnShelf>().0.read().clone();
    rsx! {
        h2 { "Theme" }
        div { class: "themes",
            for theme in themes {
                button {
                    key: "{theme.id}",
                    aria_pressed: look().theme.id == theme.id,
                    disabled: matches!(theme.step, Step::Loading(_)),
                    onclick: move |_| send(Command::ChooseTheme(theme.id.clone())),
                    b { "{theme.name}" }
                    small { "{theme.about}" }
                    match theme.step {
                        Step::Ready => rsx! {},
                        Step::Offered => rsx! { small { class: "get", "Download · {size(theme.size)}" } },
                        Step::Loading(part) => rsx! { small { class: "get", "Downloading… {part}%" } },
                    }
                }
            }
        }
        if let Some(trouble) = trouble {
            p { class: "quiet source", "No list of more themes: {trouble}." }
            button { class: "wide", onclick: move |_| send(Command::LookForNew), "Try again" }
        }
        label { class: "check",
            input {
                r#type: "checkbox",
                checked: look().calm,
                onchange: move |event| {
                    send(Command::SetCalm(event.checked()));
                },
            }
            "Fewer animations"
        }
    }
}

/// Says that there is a new version of the app, with a button that installs it.
#[component]
pub fn UpdateBar() -> Element {
    let send = use_send();
    let Some(update) = use_context::<OnShelf>().0.read().update.clone() else {
        return rsx! {};
    };
    let (text, busy) = match update.step {
        Step::Offered => (format!("Download · {}", size(update.size)), false),
        Step::Loading(part) => (format!("Downloading… {part}%"), true),
        Step::Ready => ("Downloaded. Tap to install.".to_string(), false),
    };
    rsx! {
        button { class: "update", disabled: busy, onclick: move |_| send(Command::Update),
            b { "Update to {update.version}" }
            small { "{text}" }
            if let Step::Loading(part) = update.step {
                i { style: "width: {part}%" }
            }
        }
    }
}

/// "8.1 MB", or "178 KB".
fn size(bytes: usize) -> String {
    match bytes {
        1_000_000.. => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{} KB", bytes.div_ceil(1000)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        assert_eq!(size(8_123_456), "8.1 MB");
        assert_eq!(size(177_728), "178 KB");
    }

    #[test]
    fn only_letters_that_stand_alone_are_cut() {
        assert!(can_cut("Zoë d'Arc 2"));
        assert!(can_cut("−8"));
        assert!(!can_cut("e\u{301}"));
        assert!(!can_cut("नमस्ते"));
        assert!(!can_cut("🐉"));
    }
}
