//! Says that the server is not up, with a button that wakes it.

use adventure_sheet_core::Wake;
use adventure_sheet_core::client::trouble::Trouble;
use dioxus::prelude::*;

use super::use_send;
use crate::worker::Command;

/// The server that is not up, for [`WakeBar`].
#[derive(Clone, Copy)]
pub struct ToWake(pub Memo<Option<Wake>>);

/// The link opens the browser, because only that may start the server.
#[component]
pub fn WakeBar() -> Element {
    let send = use_send();
    let Some(wake) = use_context::<ToWake>().0.read().clone() else {
        return rsx! {};
    };
    let (text, button) = match (wake.waiting, wake.trouble) {
        (true, _) => (
            "Waiting for the server to start. The app goes on by itself then.",
            "Open the page again",
        ),
        (false, Trouble::Asleep) => (
            "The server is asleep. Nothing can be saved until it is up.",
            "Wake it up",
        ),
        (false, Trouble::Down(_)) => (
            "The server is not running. Nothing can be saved until it is up.",
            "Open its page",
        ),
    };
    rsx! {
        aside { class: "wake", role: "status",
            p {
                if wake.waiting {
                    span { class: "spinner" }
                }
                "{text}"
            }
            a {
                href: "{wake.page}",
                onclick: move |_| send(Command::WaitForServer),
                "{button}"
            }
        }
    }
}
