//! The open character: the bar with its name and hit points, the tabs, and the
//! first tab.

use adventure_sheet_core::sheet::dice::RollRequest;
use dioxus::prelude::*;

use super::look::{Lettering, use_look};
use super::moment::{Curtain, Moment, use_play, wait};
use super::popup::{Popup, PopupLayer};
use super::tabs::{ActionsTab, FeaturesTab, InventoryTab, MoreTab, SpellsTab};
use super::wake::WakeBar;
use super::{Open, go_back, use_roll, use_send};
use crate::theme::figure;
use crate::view::{Bonus, HitPoints, Sheet, Training};
use crate::worker::Command;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tab {
    Stats,
    Actions,
    Spells,
    Items,
    Features,
    More,
}

impl Tab {
    const ALL: [Self; 6] = [
        Self::Stats,
        Self::Actions,
        Self::Spells,
        Self::Items,
        Self::Features,
        Self::More,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Stats => "Stats",
            Self::Actions => "Actions",
            Self::Spells => "Spells",
            Self::Items => "Items",
            Self::Features => "Features",
            Self::More => "More",
        }
    }

    /// The outline of its icon, on a grid of 24 by 24.
    fn icon(self) -> &'static str {
        match self {
            Self::Stats => "M4 20V11M10 20V4M16 20V13M22 20H2",
            Self::Actions => "M20 4L9 15M20 4H15M20 4V9M6 12L12 18M9 15L4 20",
            Self::Spells => "M12 3L14 10L21 12L14 14L12 21L10 14L3 12L10 10Z",
            Self::Items => "M8 8V6A4 4 0 0 1 16 6V8M5 8H19V20H5ZM9 13H15",
            Self::Features => {
                "M12 3L14.7 8.8L21 9.6L16.4 13.9L17.6 20.2L12 17.1L6.4 20.2L7.6 13.9L3 9.6L9.3 8.8Z"
            }
            Self::More => "M4 6H20M4 12H20M4 18H20",
        }
    }
}

/// A d20, on a grid of 24 by 24.
const DIE_ICON: &str = "M12 2L21 7V17L12 22L3 17V7ZM12 7L17 15.5H7ZM12 2V7M21 7L12 7L3 7M3 17L7 15.5M21 17L17 15.5M12 22L7 15.5M12 22L17 15.5M3 7L7 15.5M21 7L17 15.5";

#[component]
pub fn SheetScreen(
    sheet: Sheet,
    saved_copy: Option<String>,
    roll_log: Vec<String>,
    busy: bool,
) -> Element {
    let open = use_context::<Open>();
    let look = use_look();
    let play = use_play();
    // The tab that was tapped, and the one on screen until a theme has covered it.
    let mut tab = use_signal(|| Tab::Stats);
    let mut shown = use_signal(|| Tab::Stats);
    let show_tab = move |chosen: Tab| {
        if chosen == tab() {
            return;
        }
        play(Moment::Turn {
            forward: chosen as u8 > tab() as u8,
        });
        tab.set(chosen);
        spawn(async move {
            wait(look.peek().turn()).await;
            // Another tab may have been tapped since.
            let chosen = *tab.peek();
            if *shown.peek() != chosen {
                shown.set(chosen);
                document::eval("window.scrollTo(0, 0)");
            }
        });
    };
    let hp = sheet.hp;
    use_hit_moments(hp, saved_copy.is_some());
    // An old copy must not overwrite what is on the server.
    let locked = busy || saved_copy.is_some();
    rsx! {
        Curtain {}
        header { class: "bar",
            button { class: "back", aria_label: "Back to the characters", onclick: move |_| go_back(), "‹" }
            div { class: "bar-title",
                h1 { Lettering { text: "{sheet.name}" } }
                p { class: "quiet",
                    {saved_copy.unwrap_or_else(|| format!("Level {} · {}", sheet.level, sheet.classes))}
                }
            }
            button {
                class: "bar-dice",
                aria_label: "Roll dice",
                onclick: move |_| open.show(Popup::Dice),
                svg { view_box: "0 0 24 24", path { d: DIE_ICON } }
            }
            if shown() != Tab::Stats {
                button {
                    class: "bar-hp {hp.health()}",
                    aria_label: "Change hit points",
                    disabled: locked,
                    onclick: move |_| open.show(Popup::HitPoints),
                    small { "HP" }
                    "{hp.current}/{hp.max}"
                }
            }
        }
        WakeBar {}
        main { class: "sheet",
            if shown() != Tab::Stats {
                p { key: "{shown().label()}", class: "tab-title", aria_hidden: true,
                    Lettering { text: shown().label() }
                }
            }
            match shown() {
                Tab::Stats => rsx! {
                    StatsTab { sheet: sheet.clone(), locked }
                },
                Tab::Actions => rsx! {
                    ActionsTab { actions: sheet.actions.clone(), locked }
                },
                Tab::Spells => rsx! {
                    SpellsTab { spells: sheet.spells.clone(), locked }
                },
                Tab::Items => rsx! {
                    InventoryTab { inventory: sheet.inventory.clone(), locked }
                },
                Tab::Features => rsx! {
                    FeaturesTab { groups: sheet.features.clone() }
                },
                Tab::More => rsx! {
                    MoreTab {
                        training: sheet.training.clone(),
                        background: sheet.background.clone(),
                        notes: sheet.notes.clone(),
                        locked,
                    }
                },
            }
        }
        nav { class: "tabs",
            for one in Tab::ALL {
                button {
                    key: "{one.label()}",
                    aria_current: if tab() == one { "page" },
                    onclick: {
                        let mut show_tab = show_tab;
                        move |_| show_tab(one)
                    },
                    svg { view_box: "0 0 24 24", path { d: one.icon() } }
                    "{one.label()}"
                }
            }
        }
        PopupLayer { sheet, roll_log, locked }
    }
}

/// Shows damage and healing, wherever they came from.
fn use_hit_moments(hp: HitPoints, saved_copy: bool) {
    let play = use_play();
    let mut before = use_signal(|| (hp.current, saved_copy));
    use_effect(use_reactive!(|(hp, saved_copy)| {
        let (points, was_saved_copy) = before.replace((hp.current, saved_copy));
        // What the server knows better than the saved copy did not happen now.
        if points != hp.current && !was_saved_copy {
            play(Moment::Hit(hp.current - points));
        }
    }));
}

#[component]
fn StatsTab(sheet: Sheet, locked: bool) -> Element {
    let send = use_send();
    let open = use_context::<Open>();
    let roll = use_roll();
    let look = use_look();
    let hp = sheet.hp;
    let hit_dice = sheet
        .hit_dice
        .iter()
        .map(|dice| format!("{}/{} d{}", dice.left, dice.total, dice.die))
        .collect::<Vec<_>>()
        .join(" · ");
    let about = [&sheet.species, &sheet.background_name]
        .into_iter()
        .filter(|text| !text.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    rsx! {
        if !about.is_empty() {
            p { class: "about quiet", "{about}" }
        }

        button {
            class: "hp {hp.health()}",
            disabled: locked,
            onclick: move |_| open.show(Popup::HitPoints),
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
                p { class: "quiet source", "Roll, or tap a mark to set it yourself." }
                DeathSaves { name: "Successes", marked: sheet.death_saves.0, success: true, locked }
                DeathSaves { name: "Failures", marked: sheet.death_saves.1, success: false, locked }
                button {
                    class: "primary wide",
                    disabled: locked,
                    onclick: move |_| roll(sheet.death_save_roll.clone()),
                    "Roll a death save"
                }
            }
        }

        div { class: "hero",
        if look().theme.figure {
            svg {
                class: "figure",
                view_box: "-8 -10 256 260",
                "aria-hidden": "true",
                g { class: "figure-edge", dangerous_inner_html: figure(&sheet.main_class) }
                g { dangerous_inner_html: figure(&sheet.main_class) }
            }
        }
        dl { class: "stats",
            Stat { name: "Armor class", value: sheet.armor_class.to_string() }
            Stat {
                name: "Initiative",
                value: sheet.initiative.clone(),
                note: sheet.initiative_advantage.then(|| "advantage".to_string()),
                roll: sheet.initiative_roll.clone(),
            }
            Stat { name: "Speed", value: sheet.speed.to_string(), note: "feet".to_string() }
            Stat { name: "Proficiency", value: sheet.proficiency_bonus.clone() }
        }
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
            button {
                class: "hit-dice",
                onclick: move |_| open.show(Popup::HitDice),
                span { class: "label", "Hit dice" }
                "{hit_dice}"
            }
        }
        button {
            class: if sheet.conditions.is_empty() { "conditions" } else { "conditions half" },
            disabled: locked,
            onclick: move |_| open.show(Popup::Conditions),
            span { class: "label", "Conditions" }
            if sheet.conditions.is_empty() {
                "None"
            } else {
                {sheet.conditions.join(", ")}
            }
        }
        div { class: "pair",
            button {
                disabled: locked,
                onclick: move |_| open.show(Popup::Rest { long: false }),
                "Short rest"
            }
            button {
                disabled: locked,
                onclick: move |_| open.show(Popup::Rest { long: true }),
                "Long rest"
            }
        }

        section {
            h2 { "Abilities" }
            ul { class: "abilities",
                for ability in sheet.abilities {
                    li { key: "{ability.name}",
                        span { class: "label", "{ability.name}" }
                        button {
                            class: "bonus-roll",
                            aria_label: "Roll {ability.roll.title} {ability.modifier}",
                            onclick: move |_| roll(ability.roll.clone()),
                            "{ability.modifier}"
                        }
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
}

#[component]
fn Stat(
    name: &'static str,
    value: String,
    note: Option<String>,
    roll: Option<RollRequest>,
) -> Element {
    let send_roll = use_roll();
    rsx! {
        div {
            dt { "{name}" }
            dd {
                if let Some(request) = roll {
                    button {
                        class: "bonus-roll",
                        aria_label: "Roll {request.title} {value}",
                        onclick: move |_| send_roll(request.clone()),
                        "{value}"
                    }
                } else {
                    "{value}"
                }
                if let Some(note) = note {
                    small { "{note}" }
                }
            }
        }
    }
}

/// Three marks to tap. The last one that is set can be tapped to take it back.
#[component]
fn DeathSaves(name: &'static str, marked: u8, success: bool, locked: bool) -> Element {
    let send = use_send();
    rsx! {
        div {
            class: if success { "marks good" } else { "marks low" },
            role: "group",
            aria_label: "{name}: {marked} of 3",
            span { "{name}" }
            span { class: "pips",
                for mark in 1..=3 {
                    button {
                        key: "{mark}",
                        aria_label: "{name} {mark}",
                        aria_pressed: marked >= mark,
                        disabled: locked,
                        onclick: move |_| {
                            let marks = if marked == mark { mark - 1 } else { mark };
                            send(Command::MarkDeathSaves { success, marks });
                        },
                        i { class: if marked >= mark { "pip on" } else { "pip" } }
                    }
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
    let roll = use_roll();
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
                    if let Some(request) = row.roll {
                        button {
                            class: "bonus-roll",
                            aria_label: "Roll {request.title} {row.bonus}",
                            onclick: move |_| roll(request.clone()),
                            "{row.bonus}"
                        }
                    } else {
                        strong { "{row.bonus}" }
                    }
                }
            }
        }
    }
}
