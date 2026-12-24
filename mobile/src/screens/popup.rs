//! What opens over the sheet from the bottom of the screen.

use adventure_sheet_core::sheet::combat::ALL_CONDITIONS;
use dioxus::prelude::*;

use super::dice::{DicePicker, HitDiceList};
use super::look::LookPicker;
use super::moment::{Moment, use_play};
use super::{Open, go_back, use_roll, use_send};
use crate::view::{HitPoints, KnownSpell, OwnedItem, Prepared, Sheet, SpellKey};
use crate::worker::Command;

#[derive(Debug, Clone, PartialEq)]
pub enum Popup {
    HitPoints,
    Conditions,
    /// Any dice, put together by the player.
    Dice,
    HitDice,
    Rest {
        long: bool,
    },
    /// A name, facts such as its range, and its rules.
    Text {
        title: String,
        facts: String,
        text: String,
    },
    Spell(SpellKey),
    /// By the id in the inventory.
    Item(i32),
    /// By the place in [`crate::view::Inventory::coins`].
    Coins(usize),
    Look,
}

/// The open popup. It shows the sheet as it is now, so a change made in it can
/// be seen right away.
#[component]
pub fn PopupLayer(sheet: Sheet, roll_log: Vec<String>, locked: bool) -> Element {
    let Some(popup) = use_context::<Open>().0.read().clone() else {
        return rsx! {};
    };
    let (label, content) = match popup {
        Popup::HitPoints => (
            "Change hit points".to_string(),
            rsx! {
                HitPointsEditor { hp: sheet.hp, locked }
            },
        ),
        Popup::Conditions => (
            "Conditions".to_string(),
            rsx! {
                h2 { "Conditions" }
                Conditions { active: sheet.conditions.clone(), locked }
            },
        ),
        Popup::Dice => (
            "Roll dice".to_string(),
            rsx! {
                DicePicker { roll_log }
            },
        ),
        Popup::HitDice => (
            "Hit dice".to_string(),
            rsx! {
                HitDiceList { hit_dice: sheet.hit_dice.clone(), hp: sheet.hp, locked }
            },
        ),
        Popup::Rest { long } => (
            "Rest".to_string(),
            rsx! {
                Rest { long, locked }
            },
        ),
        Popup::Text { title, facts, text } => (
            title.clone(),
            rsx! {
                h2 { "{title}" }
                if !facts.is_empty() {
                    p { class: "quiet", "{facts}" }
                }
                Paragraphs { text }
            },
        ),
        Popup::Look => (
            "Theme".to_string(),
            rsx! {
                LookPicker {}
            },
        ),
        Popup::Spell(key) => {
            let known = sheet.spells.iter().flat_map(|spells| &spells.known);
            let Some(spell) = known.into_iter().find(|spell| spell.key == key) else {
                return rsx! {};
            };
            (
                spell.name.clone(),
                rsx! {
                    SpellDetail { spell: spell.clone(), locked }
                },
            )
        }
        Popup::Item(id) => {
            let Some(item) = sheet.inventory.items.iter().find(|item| item.id == id) else {
                return rsx! {};
            };
            (
                item.name.clone(),
                rsx! {
                    ItemDetail { item: item.clone(), locked }
                },
            )
        }
        Popup::Coins(kind) => {
            let (name, owned) = sheet.inventory.coins[kind];
            (
                "Change coins".to_string(),
                rsx! {
                    CoinsEditor { kind, name, owned, locked }
                },
            )
        }
    };
    rsx! {
        Dialog { label, {content} }
    }
}

/// What a popup is drawn in.
#[component]
pub fn Dialog(label: String, children: Element) -> Element {
    rsx! {
        div { class: "backdrop", onclick: move |_| go_back(),
            div {
                class: "dialog",
                role: "dialog",
                aria_label: label,
                onclick: move |event| event.stop_propagation(),
                {children}
                button { class: "plain close", onclick: move |_| go_back(), "Close" }
            }
        }
    }
}

/// Rules text, one paragraph per line.
#[component]
pub fn Paragraphs(text: String) -> Element {
    rsx! {
        div { class: "rules",
            for (i, line) in text.lines().filter(|line| !line.trim().is_empty()).enumerate() {
                p { key: "{i}", class: if is_title(line) { "rules-title" }, "{line}" }
            }
        }
    }
}

/// Whether a line is the title of what follows, such as "Cantrips:".
fn is_title(line: &str) -> bool {
    let line = line.trim();
    line.ends_with(':') && line.split_whitespace().count() <= 5 && !line.contains(". ")
}

/// A field for a whole number, with the number typed in it.
#[component]
fn AmountField(typed: Signal<String>) -> Element {
    rsx! {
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
            maxlength: 5,
            oninput: move |event| typed.set(event.value()),
        }
    }
}

fn amount(typed: Signal<String>) -> i32 {
    typed.read().trim().parse().unwrap_or(0).max(0)
}

/// Takes damage or heals by a typed amount.
#[component]
fn HitPointsEditor(hp: HitPoints, locked: bool) -> Element {
    let send = use_send();
    let typed = use_signal(String::new);
    let amount = amount(typed);
    let change = move |command: fn(i32) -> Command| {
        move |_| {
            send(command(amount));
            go_back();
        }
    };
    rsx! {
        p { class: "dialog-hp",
            strong { "{hp.current}" }
            " / {hp.max}"
            if hp.temporary > 0 {
                em { "+{hp.temporary} temp" }
            }
        }
        AmountField { typed }
        div { class: "pair",
            button {
                class: "damage",
                disabled: locked || amount == 0,
                onclick: change(Command::TakeDamage),
                "Damage"
            }
            button {
                class: "heal",
                disabled: locked || amount == 0 || hp.current >= hp.max,
                onclick: change(Command::Heal),
                "Heal"
            }
        }
        button {
            class: "wide",
            disabled: locked || amount == 0,
            onclick: change(Command::GainTempHp),
            "Temporary HP"
        }
    }
}

#[component]
fn Conditions(active: Vec<String>, locked: bool) -> Element {
    let send = use_send();
    rsx! {
        div { class: "chips wrap",
            for &name in ALL_CONDITIONS {
                button {
                    key: "{name}",
                    aria_pressed: active.iter().any(|c| c == name),
                    disabled: locked,
                    onclick: move |_| send(Command::ToggleCondition(name)),
                    "{name}"
                }
            }
        }
    }
}

#[component]
fn Rest(long: bool, locked: bool) -> Element {
    let send = use_send();
    let play = use_play();
    let (title, effect) = if long {
        (
            "Long rest",
            "Restores your hit points, spell slots, hit dice and limited uses.",
        )
    } else {
        (
            "Short rest",
            "Restores the limited uses that come back on a short rest.",
        )
    };
    rsx! {
        h2 { "{title}" }
        p { "{effect}" }
        button {
            class: "primary wide",
            disabled: locked,
            onclick: move |_| {
                send(Command::Rest { long });
                play(Moment::Rest { long });
                go_back();
            },
            "Take a {title.to_lowercase()}"
        }
    }
}

#[component]
fn SpellDetail(spell: KnownSpell, locked: bool) -> Element {
    let send = use_send();
    let roll = use_roll();
    let key = spell.key;
    let numbers = [&spell.hit_dc, &spell.effect]
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    rsx! {
        h2 { "{spell.name}" }
        p { class: "quiet", "{spell.source}" }
        if !numbers.is_empty() {
            p { class: "numbers", "{numbers}" }
        }
        if let Some(request) = spell.roll {
            button {
                class: "primary wide",
                onclick: move |_| roll(request.clone()),
                if request.is_d20() { "Roll attack" } else { "Roll {request.label()}" }
            }
        }
        div { class: "choices",
            match spell.prepared {
                Prepared::Cantrip => rsx! {},
                Prepared::Always => rsx! {
                    p { class: "good", "◆ Always prepared" }
                },
                Prepared::Yes | Prepared::No => rsx! {
                    button {
                        aria_pressed: spell.prepared == Prepared::Yes,
                        disabled: locked,
                        onclick: move |_| send(Command::TogglePrepared(key)),
                        if spell.prepared == Prepared::Yes { "● Prepared" } else { "○ Prepare" }
                    }
                },
            }
            if let Some(concentrating) = spell.concentrating {
                button {
                    aria_pressed: concentrating,
                    disabled: locked,
                    onclick: move |_| send(Command::ToggleConcentration(key.spell)),
                    if concentrating { "Concentrating" } else { "Concentrate" }
                }
            }
        }
        Paragraphs { text: spell.text }
    }
}

#[component]
fn ItemDetail(item: OwnedItem, locked: bool) -> Element {
    let send = use_send();
    let id = item.id;
    rsx! {
        h2 { "{item.name}" }
        div { class: "choices",
            button {
                aria_pressed: item.equipped,
                disabled: locked,
                onclick: move |_| send(Command::ToggleEquipped(id)),
                if item.equipped { "● Equipped" } else { "○ Equip" }
            }
            if item.needs_attunement || item.attuned {
                button {
                    aria_pressed: item.attuned,
                    disabled: locked,
                    onclick: move |_| send(Command::ToggleAttuned(id)),
                    if item.attuned { "● Attuned" } else { "○ Attune" }
                }
            }
        }
        div { class: "counter",
            span { "Quantity" }
            button {
                aria_label: "One less",
                disabled: locked || item.quantity <= 0,
                onclick: move |_| send(Command::ChangeQuantity(id, -1)),
                "−"
            }
            strong { "{item.quantity}" }
            button {
                aria_label: "One more",
                disabled: locked,
                onclick: move |_| send(Command::ChangeQuantity(id, 1)),
                "+"
            }
        }
        Paragraphs { text: item.text }
    }
}

#[component]
fn CoinsEditor(kind: usize, name: &'static str, owned: i32, locked: bool) -> Element {
    let send = use_send();
    let typed = use_signal(String::new);
    let amount = amount(typed);
    let change = move |delta: i32| {
        move |_| {
            send(Command::ChangeCoins(kind, delta));
            go_back();
        }
    };
    rsx! {
        p { class: "dialog-hp",
            strong { "{owned}" }
            " {name}"
        }
        AmountField { typed }
        div { class: "pair",
            button {
                class: "damage",
                disabled: locked || amount == 0 || amount > owned,
                onclick: change(-amount),
                "Spend"
            }
            button {
                class: "heal",
                disabled: locked || amount == 0,
                onclick: change(amount),
                "Add"
            }
        }
    }
}
