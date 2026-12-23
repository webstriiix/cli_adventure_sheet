//! The screens. They draw a [`View`] and send [`Command`]s.

use dioxus::prelude::*;

use crate::view::{Bonus, HitPoints, Listed, Screen, Sheet, Training, View};
use crate::worker::{self, Command, Link};

const STYLE: &str = include_str!("../assets/main.css");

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

/// Sends commands to the worker. Unlike a [`Link`], it can go into any number of
/// event handlers.
fn use_send() -> Callback<Command> {
    let link = use_context::<Link>();
    use_callback(move |command| link.send(command))
}

/// The dialog over the sheet, if one is open.
#[derive(Clone, Copy)]
struct HpDialog(Signal<bool>);

#[component]
pub fn App() -> Element {
    let link = use_context_provider(worker::link);
    let mut view = use_signal(|| link.views().borrow().clone());
    let mut dialog = use_context_provider(|| HpDialog(Signal::new(false))).0;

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
                if dialog() {
                    dialog.set(false);
                } else {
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
    } = view();
    rsx! {
        document::Meta {
            name: "viewport",
            content: "width=device-width, initial-scale=1, viewport-fit=cover",
        }
        style { {STYLE} }
        match screen {
            Screen::Starting => rsx! {
                main { class: "centered",
                    h1 { "Adventure Sheet" }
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
                SheetScreen { sheet: *sheet, saved_copy, busy: busy.is_some() }
            },
        }
        div { class: "notices", aria_live: "polite",
            if let Some(busy) = busy {
                p { class: "notice",
                    span { class: "spinner" }
                    "{busy}"
                }
            } else if !message.is_empty() {
                p { key: "{message}", class: "notice passing", "{message}" }
            }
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
            h1 { "Adventure Sheet" }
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
            h1 { "Adventure Sheet" }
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
    rsx! {
        header { class: "bar",
            div { class: "bar-title",
                h1 { "Characters" }
                p { class: "quiet", {saved_copy.unwrap_or(server)} }
            }
            button { class: "plain", disabled: busy, onclick: move |_| send(Command::Refresh), "Refresh" }
        }
        main {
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
                            span { class: "character-name", "{character.name}" }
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
                    disabled: busy,
                    onclick: move |_| send(Command::Logout),
                    "Log out"
                }
            }
        }
    }
}

// ── The character sheet ─────────────────────────────────────────────────────

#[component]
fn SheetScreen(sheet: Sheet, saved_copy: Option<String>, busy: bool) -> Element {
    let send = use_send();
    let mut dialog = use_context::<HpDialog>().0;
    let hp = sheet.hp;
    // An old copy must not overwrite what is on the server.
    let locked = busy || saved_copy.is_some();
    let about = [&sheet.species, &sheet.background]
        .into_iter()
        .filter(|text| !text.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    rsx! {
        header { class: "bar",
            button { class: "back", aria_label: "Back to the characters", onclick: move |_| go_back(), "‹" }
            div { class: "bar-title",
                h1 { "{sheet.name}" }
                p { class: "quiet", {saved_copy.unwrap_or_else(|| sheet.classes.clone())} }
            }
            span { class: "level",
                small { "Level" }
                "{sheet.level}"
            }
        }
        main {
            if !about.is_empty() {
                p { class: "about quiet", "{about}" }
            }

            button {
                class: "hp {hp.health()}",
                disabled: locked,
                onclick: move |_| {
                    dialog.set(true);
                    go_forward();
                },
                span { class: "label", "Hit points" }
                span { class: "hp-numbers",
                    strong { "{hp.current}" }
                    " / {hp.max}"
                    if hp.temporary > 0 {
                        em { "+{hp.temporary} temp" }
                    }
                }
                span { class: "hp-bar",
                    span { style: "width: {hp.percent()}%" }
                }
            }

            if hp.current <= 0 {
                section { class: "death",
                    h2 { "Death saves" }
                    DeathSaves { name: "Successes", marked: sheet.death_saves.0, success: true, locked }
                    DeathSaves { name: "Failures", marked: sheet.death_saves.1, success: false, locked }
                }
            }

            dl { class: "stats",
                Stat { name: "Armor class", value: sheet.armor_class.to_string() }
                Stat {
                    name: "Initiative",
                    value: sheet.initiative.clone(),
                    note: sheet.initiative_advantage.then(|| "advantage".to_string()),
                }
                Stat { name: "Speed", value: sheet.speed.to_string(), note: "feet".to_string() }
                Stat { name: "Proficiency", value: sheet.proficiency_bonus.clone() }
            }

            div { class: "pair",
                button {
                    class: "inspiration",
                    aria_pressed: sheet.inspiration,
                    disabled: locked,
                    onclick: move |_| send(Command::ToggleInspiration),
                    span { class: "label", "Inspiration" }
                    if sheet.inspiration { "★ Ready" } else { "☆ None" }
                }
                div { class: "hit-dice",
                    span { class: "label", "Hit dice" }
                    {sheet.hit_dice.join(" · ")}
                }
            }

            section {
                h2 { "Abilities" }
                ul { class: "abilities",
                    for ability in sheet.abilities {
                        li { key: "{ability.name}",
                            span { class: "label", "{ability.name}" }
                            strong { "{ability.modifier}" }
                            span { class: "score", "{ability.score}" }
                        }
                    }
                }
            }
            section {
                h2 { "Saving throws" }
                BonusList { class: "saves", rows: sheet.saves }
            }
            section {
                h2 { "Passive senses" }
                dl { class: "senses",
                    for (name, score) in sheet.senses {
                        div { key: "{name}",
                            dt { "{name}" }
                            dd { "{score}" }
                        }
                    }
                }
            }
            section {
                h2 { "Skills" }
                BonusList { class: "skills", rows: sheet.skills, with_ability: true }
            }
        }
        if dialog() {
            HpEditor { hp }
        }
    }
}

#[component]
fn Stat(name: &'static str, value: String, note: Option<String>) -> Element {
    rsx! {
        div {
            dt { "{name}" }
            dd {
                "{value}"
                if let Some(note) = note {
                    small { "{note}" }
                }
            }
        }
    }
}

#[component]
fn DeathSaves(name: &'static str, marked: u8, success: bool, locked: bool) -> Element {
    let send = use_send();
    rsx! {
        button {
            class: if success { "marks good" } else { "marks low" },
            aria_label: "{name}: {marked} of 3",
            disabled: locked,
            onclick: move |_| send(Command::MarkDeathSave { success }),
            "{name}"
            span {
                for mark in 0..3 {
                    if mark < marked { "●" } else { "○" }
                }
            }
        }
    }
}

#[component]
fn BonusList(
    class: &'static str,
    rows: Vec<Bonus>,
    #[props(default)] with_ability: bool,
) -> Element {
    rsx! {
        ul { class: "bonuses {class}",
            for row in rows {
                li { key: "{row.name}",
                    match row.training {
                        Training::None => rsx! { span { class: "training", "○" } },
                        Training::Proficient => rsx! {
                            span { class: "training good", role: "img", aria_label: "Proficient", "●" }
                        },
                        Training::Expertise => rsx! {
                            span { class: "training expert", role: "img", aria_label: "Expertise", "◆" }
                        },
                    }
                    span { class: "bonus-name", "{row.name}" }
                    if with_ability {
                        span { class: "quiet", "{row.ability}" }
                    }
                    strong { "{row.bonus}" }
                }
            }
        }
    }
}

/// Takes damage or heals by a typed amount.
#[component]
fn HpEditor(hp: HitPoints) -> Element {
    let send = use_send();
    let mut typed = use_signal(String::new);
    let amount = typed.read().trim().parse::<i32>().unwrap_or(0).max(0);
    let change = move |command: fn(i32) -> Command| {
        move |_| {
            send(command(amount));
            go_back();
        }
    };
    rsx! {
        div { class: "backdrop", onclick: move |_| go_back(),
            div {
                class: "dialog",
                role: "dialog",
                aria_label: "Change hit points",
                onclick: move |event| event.stop_propagation(),
                p { class: "dialog-hp",
                    strong { "{hp.current}" }
                    " / {hp.max}"
                    if hp.temporary > 0 {
                        em { "+{hp.temporary} temp" }
                    }
                }
                label { r#for: "amount", "Amount" }
                input {
                    id: "amount",
                    r#type: "text",
                    inputmode: "numeric",
                    autocomplete: "off",
                    placeholder: "0",
                    onmounted: move |input| async move {
                        let _ = input.set_focus(true).await;
                    },
                    maxlength: 4,
                    oninput: move |event| typed.set(event.value()),
                }
                div { class: "pair",
                    button {
                        class: "damage",
                        disabled: amount == 0,
                        onclick: change(Command::TakeDamage),
                        "Damage"
                    }
                    button {
                        class: "heal",
                        disabled: amount == 0 || hp.current >= hp.max,
                        onclick: change(Command::Heal),
                        "Heal"
                    }
                }
            }
        }
    }
}
