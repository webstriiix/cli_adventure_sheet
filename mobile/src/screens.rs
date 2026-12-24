//! The screens. They draw a [`View`] and send [`Command`]s.

use adventure_sheet_core::sheet::dice::RollRequest;
use dioxus::prelude::*;

use crate::view::{Listed, Screen, View};
use crate::worker::{self, Command, Link};

mod dice;
mod look;
pub mod moment;
mod popup;
mod sheet;
mod tabs;
mod wake;

use dice::DiceLayer;
use look::{Lettering, LookPicker, OnShelf, UpdateBar};
use moment::{Curtain, MomentLayer};
use popup::{Dialog, Popup};
use sheet::SheetScreen;
use wake::{ToWake, WakeBar};

/// Tells the app when the player goes back, with the button or gesture of the
/// phone. `goForward` adds a step to go back from.
const BACK_LISTENER: &str = r#"
    window.goForward = () => history.pushState({ open: true }, "");
    window.addEventListener("popstate", () => dioxus.send(true));
    await new Promise(() => {});
"#;

fn go_forward() {
    document::eval("window.goForward()");
}

fn go_back() {
    document::eval("history.back()");
}

/// Typed notes that are not saved yet.
#[derive(Clone, Copy)]
struct Draft(Signal<Option<String>>);

/// Sends commands to the worker. Unlike a [`Link`], it can go into any number of
/// event handlers.
fn use_send() -> Callback<Command> {
    let link = use_context::<Link>();
    use_callback(move |command| link.send(command))
}

/// Rolls dice over the whole screen.
fn use_roll() -> Callback<RollRequest> {
    let send = use_send();
    use_callback(move |request| {
        spawn(async move {
            let size = document::eval(dice::TABLE_SIZE).join::<(f32, f32)>().await;
            let size = size.unwrap_or((400.0, 640.0));
            send(Command::Roll(Box::new(request), size));
        });
    })
}

/// The popup over the sheet, if one is open. The back button closes it.
#[derive(Clone, Copy)]
struct Open(Signal<Option<Popup>>);

impl Open {
    fn show(mut self, popup: Popup) {
        self.0.set(Some(popup));
        go_forward();
    }
}

#[component]
pub fn App() -> Element {
    let link = use_context_provider(worker::link);
    let mut view = use_signal(|| link.views().borrow().clone());
    let look = use_memo(move || view.read().look.clone());
    use_context_provider(|| look);
    let to_wake = use_memo(move || view.read().wake.clone());
    use_context_provider(|| ToWake(to_wake));
    let shelf = use_memo(move || view.read().shelf.clone());
    use_context_provider(|| OnShelf(shelf));
    moment::use_stage();
    let mut popup = use_context_provider(|| Open(Signal::new(None))).0;
    let mut draft = use_context_provider(|| Draft(Signal::new(None))).0;

    use_future({
        let link = link.clone();
        move || {
            let mut views = link.views();
            async move {
                while views.changed().await.is_ok() {
                    let new = views.borrow_and_update().clone();
                    view.set(new);
                }
            }
        }
    });
    use_future(move || {
        let link = link.clone();
        async move {
            let mut back = document::eval(BACK_LISTENER);
            // The screens may start on an open sheet.
            if matches!(view.peek().screen, Screen::Sheet(_)) {
                go_forward();
            }
            while back.recv::<bool>().await.is_ok() {
                if view.peek().dice.is_some() {
                    link.send(Command::CloseDice);
                } else if popup.peek().is_some() {
                    popup.set(None);
                } else {
                    if let Some(notes) = draft.take() {
                        link.send(Command::SaveNotes(notes));
                    }
                    link.send(Command::CloseSheet);
                }
            }
        }
    });
    // A step to go back from for every opened sheet.
    let on_sheet = use_memo(move || matches!(view.read().screen, Screen::Sheet(_)));
    let mut was_on_sheet = use_signal(|| *on_sheet.peek());
    use_effect(move || {
        let now = on_sheet();
        if now && !*was_on_sheet.peek() {
            document::eval("window.scrollTo(0, 0)");
            go_forward();
        }
        was_on_sheet.set(now);
    });

    let View {
        screen,
        busy,
        message,
        saved_copy,
        dice,
        roll_log,
        look,
        wake: _,
        shelf: _,
    } = view();
    let (class, health) = match &screen {
        Screen::Sheet(sheet) => (sheet.main_class.clone(), sheet.hp.health()),
        _ => Default::default(),
    };
    let rolling = dice.is_some();
    rsx! {
        document::Meta {
            name: "viewport",
            content: "width=device-width, initial-scale=1, viewport-fit=cover",
        }
        style { {look.theme.css.clone()} }
        div {
            class: if look.calm { "app calm" } else { "app" },
            "data-class": class,
            "data-health": health,
        match screen {
            Screen::Starting => rsx! {
                main { class: "centered",
                    h1 { Lettering { text: "Adventure Sheet" } }
                }
            },
            Screen::Server { address, can_cancel } => rsx! {
                ServerScreen { address, can_cancel, busy: busy.is_some() }
            },
            Screen::Login { server, unencrypted } => rsx! {
                LoginScreen { server, unencrypted, busy: busy.is_some() }
            },
            Screen::Characters { server, characters } => rsx! {
                CharactersScreen { server, characters, saved_copy, busy: busy.is_some() }
            },
            Screen::Sheet(sheet) => rsx! {
                SheetScreen { sheet: *sheet, saved_copy, roll_log, busy: busy.is_some() }
            },
        }
        DiceLayer { dice }
        div {
            class: if rolling || popup.read().is_some() {
                "notices over-popup"
            } else if on_sheet() {
                "notices above-tabs"
            } else {
                "notices"
            },
            aria_live: "polite",
            if let Some(busy) = busy {
                p { class: "notice",
                    span { class: "spinner" }
                    "{busy}"
                }
            } else if !message.is_empty() {
                p { key: "{message}", class: "notice passing", "{message}" }
            }
        }
        MomentLayer {}
        }
    }
}

// ── Before there is a character ─────────────────────────────────────────────

#[component]
fn ServerScreen(address: String, can_cancel: bool, busy: bool) -> Element {
    let send = use_send();
    let mut address = use_signal(|| address);
    rsx! {
        main { class: "centered",
            h1 { Lettering { text: "Adventure Sheet" } }
            form {
                onsubmit: move |event: FormEvent| {
                        event.prevent_default();
                        send(Command::Connect(address()));
                    },
                label { r#for: "address", "Server address" }
                input {
                    id: "address",
                    r#type: "text",
                    inputmode: "url",
                    autocapitalize: "none",
                    autocomplete: "off",
                    spellcheck: false,
                    placeholder: "https://dnd.example.com",
                    // Setting `value` instead would drop letters typed while an earlier one is
                    // still on its way through the app.
                    initial_value: "{address.peek()}",
                    oninput: move |event| address.set(event.value()),
                }
                button { r#type: "submit", class: "primary", disabled: busy, "Connect" }
                if can_cancel {
                    button {
                        r#type: "button",
                        class: "plain",
                        disabled: busy,
                        onclick: move |_| send(Command::KeepServer),
                        "Cancel"
                    }
                }
            }
            WakeBar {}
        }
    }
}

#[component]
fn LoginScreen(server: String, unencrypted: bool, busy: bool) -> Element {
    let send = use_send();
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    rsx! {
        main { class: "centered",
            h1 { Lettering { text: "Adventure Sheet" } }
            UpdateBar {}
            p { class: "quiet", "{server}" }
            if unencrypted {
                p { class: "warning",
                    "This address is not encrypted: others on the network could read your password."
                }
            }
            form {
                onsubmit: move |event: FormEvent| {
                        event.prevent_default();
                        send(Command::Login {
                            email: email(),
                            password: password(),
                        });
                    },
                label { r#for: "email", "Email" }
                input {
                    id: "email",
                    r#type: "email",
                    autocomplete: "username",
                    autocapitalize: "none",
                    oninput: move |event| email.set(event.value()),
                }
                label { r#for: "password", "Password" }
                input {
                    id: "password",
                    r#type: "password",
                    autocomplete: "current-password",
                    oninput: move |event| password.set(event.value()),
                }
                button {
                    r#type: "submit",
                    class: "primary",
                    disabled: busy || email.read().trim().is_empty() || password.read().is_empty(),
                    "Log in"
                }
                button {
                    r#type: "button",
                    class: "plain",
                    disabled: busy,
                    onclick: move |_| send(Command::ChangeServer),
                    "Change server"
                }
            }
            WakeBar {}
        }
    }
}

#[component]
fn CharactersScreen(
    server: String,
    characters: Vec<Listed>,
    saved_copy: Option<String>,
    busy: bool,
) -> Element {
    let send = use_send();
    let open = use_context::<Open>();
    rsx! {
        Curtain {}
        header { class: "bar",
            div { class: "bar-title",
                h1 { Lettering { text: "Characters" } }
                p { class: "quiet", {saved_copy.unwrap_or(server)} }
            }
            button { class: "plain", disabled: busy, onclick: move |_| send(Command::Refresh), "Refresh" }
        }
        WakeBar {}
        main {
            UpdateBar {}
            if characters.is_empty() {
                p { class: "empty",
                    "No characters yet. Create one in the terminal app, then refresh."
                }
            }
            ul { class: "characters",
                for character in characters {
                    li { key: "{character.id}",
                        button {
                            disabled: busy,
                            onclick: move |_| send(Command::Open(character.id)),
                            span { class: "character-name", Lettering { text: "{character.name}" } }
                            span { class: "quiet",
                                match character.level {
                                    Some(level) => rsx! { "Level {level}" },
                                    None => rsx! { "Level ?" },
                                }
                                if character.draft { " · Draft" }
                            }
                            span { class: "character-hp {character.hp.health()}",
                                "{character.hp.current}/{character.hp.max}"
                                small { " HP" }
                            }
                        }
                    }
                }
            }
            footer { class: "account",
                button {
                    class: "plain",
                    disabled: busy,
                    onclick: move |_| send(Command::ChangeServer),
                    "Change server"
                }
                button {
                    class: "plain",
                    onclick: move |_| open.show(Popup::Look),
                    "Theme"
                }
                button {
                    class: "plain",
                    disabled: busy,
                    onclick: move |_| send(Command::Logout),
                    "Log out"
                }
            }
        }
        if *open.0.read() == Some(Popup::Look) {
            Dialog { label: "Theme", LookPicker {} }
        }
    }
}
