//! Dice that roll over the whole screen, and what they add up to.

use adventure_sheet_core::sheet::dice::{D20Mode, RollKind, RollRequest};
use adventure_sheet_dice::Part;
use dioxus::prelude::*;
use serde_json::{Value, json};

use super::look::Lettering;
use super::moment::{Moment, use_play};
use super::{go_back, go_forward, use_roll, use_send};
use crate::dice::{Dice, known_look};
use crate::view::{HitDice, HitPoints};
use crate::worker::Command;

const PLAYER: &str = include_str!("../../assets/dice.js");

/// The part of the screen that the dice roll over.
pub const TABLE_SIZE: &str = r#"
    const table = document.getElementById("dice-table");
    return [table.clientWidth, table.clientHeight];
"#;

/// The dice on the table with their result. The table itself is always there, so
/// that its pictures of the dice are drawn only once.
#[component]
pub fn DiceLayer(dice: Option<Dice>) -> Element {
    let send = use_send();
    let player = use_hook(|| document::eval(PLAYER));
    // The roll whose dice lie still.
    let mut settled = use_signal(|| 0);
    use_future(move || async move {
        let mut player = player;
        while let Ok(message) = player.recv::<Value>().await {
            if let Some(look) = message["need"].as_str().and_then(known_look) {
                let _ = player.send(json!({ "look": &*look }));
            } else if let Some(serial) = message["done"].as_u64() {
                settled.set(serial);
                send(Command::FinishRoll(serial));
            }
        }
    });

    let serial = dice.as_ref().map(|dice| dice.serial);
    let mut shown = use_signal(|| None::<u64>);
    use_effect(use_reactive!(|dice| {
        let now = dice.as_ref().map(|dice| dice.serial);
        let before = shown.replace(now);
        if now == before {
            return;
        }
        match dice {
            Some(dice) => {
                let _ = player.send(json!({ "throw": &*dice.throw }));
                if before.is_none() {
                    go_forward();
                }
            }
            None => {
                let _ = player.send(json!({ "clear": true }));
            }
        }
    }));
    let still = serial == Some(settled());
    let play = use_play();
    let natural = dice.as_ref().filter(|_| still);
    let natural = natural.and_then(|dice| Some((dice.serial, dice.natural?)));
    use_effect(use_reactive!(|natural| match natural {
        Some((_, 20)) => play(Moment::Best),
        Some((_, 1)) => play(Moment::Worst),
        _ => {}
    }));
    rsx! {
        div {
            class: match (serial, natural) {
                (None, _) => "dice",
                (_, Some((_, 20))) => "dice open natural-20",
                (_, Some((_, 1))) => "dice open natural-1",
                _ => "dice open",
            },
            aria_hidden: serial.is_none(),
            canvas {
                id: "dice-table",
                onclick: move |_| {
                    if still {
                        go_back();
                    } else {
                        let _ = player.send(json!({ "skip": serial }));
                    }
                },
            }
            if let Some(dice) = dice {
                RollResult {
                    dice,
                    still,
                    onskip: move |_| {
                        let _ = player.send(json!({ "skip": serial }));
                    },
                }
            }
        }
    }
}

#[component]
fn RollResult(dice: Dice, still: bool, onskip: Callback<()>) -> Element {
    let roll = use_roll();
    let Dice { request, .. } = &dice;
    if !still {
        return rsx! {
            div { class: "dice-result rolling", role: "status",
                h2 { "{request.title}" }
                p { class: "dice-sum quiet", "Rolling…" }
                p { class: "quiet", {about(request)} }
                button { class: "wide", onclick: move |_| onskip(()), "Skip" }
            }
        };
    }
    let kind = match &request.kind {
        RollKind::Damage(damage) => damage.kind.clone(),
        _ => String::new(),
    };
    let effect = dice.effect.clone().unwrap_or_default();
    let again = {
        let request = request.clone();
        move |_| roll(request.clone())
    };
    let with_mode = |mode: D20Mode| {
        let request = RollRequest {
            mode,
            ..request.clone()
        };
        move |_| roll(request.clone())
    };
    let critical = dice.natural == Some(20);
    // Large words, for the themes that show them.
    let verdict = match dice.natural {
        Some(20) if request.damage_roll(true).is_some() => "Critical!",
        Some(20) => "Natural 20!",
        Some(1) => "Fumble",
        _ => "",
    };
    let total = dice.total.to_string().replace('-', "−");
    // A critical hit has only one kind of damage.
    let damage = [(false, "Damage"), (true, "Critical")]
        .into_iter()
        .filter(|(double, _)| *double || !critical)
        .filter_map(|(double, name)| Some((name, request.damage_roll(double)?)));
    rsx! {
        div { class: "dice-result",
            h2 { "{request.title}" }
            if !verdict.is_empty() {
                p { class: "dice-verdict", aria_hidden: true, Lettering { text: verdict } }
            }
            // The sum has it too.
            p { class: "dice-total", aria_hidden: true, Lettering { text: total } }
            p { class: "dice-sum", role: "status",
                for (i, part) in dice.sum.iter().enumerate() {
                    match part {
                        Part::Plain(text) => rsx! { span { key: "{i}", "{text}" } },
                        Part::Dropped(text) => rsx! { small { key: "{i}", "{text}" } },
                        Part::Total(text) => rsx! { strong { key: "{i}", "{text}" } },
                    }
                }
                if !kind.is_empty() {
                    small { " {kind}" }
                }
                match dice.natural {
                    Some(20) => rsx! { em { class: "good", "Natural 20!" } },
                    Some(1) => rsx! { em { class: "low", "Natural 1" } },
                    _ => rsx! {},
                }
            }
            if effect.is_empty() {
                p { class: "quiet", {about(request)} }
            } else {
                p { class: "half", "{effect}" }
            }
            div { class: "dice-buttons",
                for (name, request) in damage {
                    button { key: "{name}", class: "primary", onclick: move |_| roll(request.clone()), "{name}" }
                }
                if request.kind != RollKind::DeathSave {
                    button { onclick: again, "Again" }
                }
                button { onclick: move |_| go_back(), "Close" }
            }
            if matches!(request.kind, RollKind::D20(_)) {
                div { class: "dice-buttons",
                    for (mode, name) in [
                        (D20Mode::Normal, "Normal"),
                        (D20Mode::Advantage, "Advantage"),
                        (D20Mode::Disadvantage, "Disadvantage"),
                    ] {
                        if mode != request.mode {
                            button { key: "{name}", class: "plain", onclick: with_mode(mode), "{name}" }
                        }
                    }
                }
            }
        }
    }
}

/// The dice of a roll, and what to compare it with.
fn about(request: &RollRequest) -> String {
    if request.note.is_empty() {
        request.label()
    } else {
        format!("{} · {}", request.label(), request.note)
    }
}

// ── What can be rolled without a row on the sheet ───────────────────────────

const SIDES: [u32; 7] = [4, 6, 8, 10, 12, 20, 100];
/// Dice of one size that can be thrown at once.
const MOST: u32 = 20;

/// Puts together any dice and a bonus.
#[component]
pub fn DicePicker(roll_log: Vec<String>) -> Element {
    let roll = use_roll();
    let mut counts = use_signal(|| [0u32; SIDES.len()]);
    let mut bonus = use_signal(|| 0i32);
    let expr = expression(&counts(), bonus());
    let name = format!("Roll {}", expr.as_deref().unwrap_or_default());
    rsx! {
        h2 { "Roll dice" }
        p { class: "quiet", "Tap a die to add it." }
        div { class: "picker",
            for (i, sides) in SIDES.into_iter().enumerate() {
                button {
                    key: "{sides}",
                    aria_pressed: counts.read()[i] > 0,
                    disabled: counts.read()[i] >= MOST,
                    onclick: move |_| counts.write()[i] += 1,
                    "d{sides}"
                    if counts.read()[i] > 0 {
                        b { "×{counts.read()[i]}" }
                    }
                }
            }
            button {
                class: "plain",
                disabled: expr.is_none() && bonus() == 0,
                onclick: move |_| {
                    counts.set(Default::default());
                    bonus.set(0);
                },
                "Clear"
            }
        }
        div { class: "counter",
            span { "Bonus" }
            button { aria_label: "One less", onclick: move |_| bonus -= 1, "−" }
            strong { "{bonus}" }
            button { aria_label: "One more", onclick: move |_| bonus += 1, "+" }
        }
        button {
            class: "primary wide",
            disabled: expr.is_none(),
            onclick: {
                let expr = expr.clone();
                move |_| {
                    if let Some(expr) = expr.clone() {
                        roll(RollRequest::new("Roll", RollKind::Custom(expr)));
                    }
                }
            },
            "{name}"
        }
        if !roll_log.is_empty() {
            p { class: "quiet source", "Last: " {roll_log.join(", ")} }
        }
    }
}

/// "2d6+1d20+3", or `None` without dice.
fn expression(counts: &[u32], bonus: i32) -> Option<String> {
    let dice: Vec<String> = counts
        .iter()
        .zip(SIDES)
        .filter(|(count, _)| **count > 0)
        .map(|(count, sides)| format!("{count}d{sides}"))
        .collect();
    let bonus = match bonus {
        0 => String::new(),
        bonus => format!("{bonus:+}"),
    };
    (!dice.is_empty()).then(|| dice.join("+") + &bonus)
}

#[component]
pub fn HitDiceList(hit_dice: Vec<HitDice>, hp: HitPoints, locked: bool) -> Element {
    let roll = use_roll();
    let full = hp.current >= hp.max;
    rsx! {
        h2 { "Hit dice" }
        p {
            if full {
                "Your hit points are full."
            } else {
                "Spend one during a short rest to heal what it rolls. You have {hp.current} of {hp.max} hit points."
            }
        }
        for dice in hit_dice {
            button {
                key: "{dice.die}",
                class: "primary wide",
                disabled: locked || full || dice.left < 1,
                onclick: move |_| roll(dice.roll.clone()),
                "Roll {dice.roll.label()} · {dice.left} of {dice.total} left"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_dice_can_be_rolled() {
        let expr = expression(&[0, 2, 0, 0, 0, 1, 0], -1).unwrap();
        assert_eq!(expr, "2d6+1d20-1");
        assert!(adventure_sheet_dice::can_roll(&expr));
        assert_eq!(expression(&[0; 7], 3), None);
    }
}
