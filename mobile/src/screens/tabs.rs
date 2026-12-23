//! The tabs of the sheet next to the first one.

use adventure_sheet_core::sheet::actions_view::{
    ActionsSubTab, Activation, AttackRow, FeatureRow, Uses, ordinal,
};
use adventure_sheet_core::sheet::dice::RollRequest;
use dioxus::prelude::*;

use super::popup::{Paragraphs, Popup};
use super::{Draft, Open, use_roll, use_send};
use crate::view::{
    ActionGroup, Actions, FeatureGroup, Inventory, KnownSpell, ListedSpell, Prepared, Rollable,
    Section, Slots, Spells,
};
use crate::worker::Command;

/// Counters up to this size show a mark for every use.
const MOST_MARKS: i32 = 8;

/// A row of buttons that choose what the tab shows.
#[component]
fn Chips<T: Clone + Copy + PartialEq + 'static>(
    choices: Vec<(T, String)>,
    chosen: Signal<T>,
) -> Element {
    rsx! {
        div { class: "chips",
            for (choice, name) in choices {
                button {
                    key: "{name}",
                    aria_pressed: chosen() == choice,
                    onclick: move |_| chosen.set(choice),
                    "{name}"
                }
            }
        }
    }
}

// ── Actions ─────────────────────────────────────────────────────────────────

#[component]
pub fn ActionsTab(actions: Actions, locked: bool) -> Element {
    let shown = use_signal(|| ActionsSubTab::All);
    let choices = [
        (ActionsSubTab::All, "All"),
        (ActionsSubTab::Attack, "Attacks"),
        (ActionsSubTab::Action, "Actions"),
        (ActionsSubTab::BonusAction, "Bonus"),
        (ActionsSubTab::Reaction, "Reactions"),
        (ActionsSubTab::Other, "Other"),
        (ActionsSubTab::LimitedUse, "Limited use"),
    ];
    let groups = actions
        .groups
        .into_iter()
        .filter_map(|group| match shown() {
            ActionsSubTab::All => Some(group),
            ActionsSubTab::Attack if group.kind == ActionsSubTab::Action => Some(ActionGroup {
                basic: Vec::new(),
                spells: Vec::new(),
                features: Vec::new(),
                ..group
            }),
            kind => (kind == group.kind).then_some(group),
        });
    rsx! {
        Chips { choices: choices.map(|(tab, name)| (tab, name.to_string())).to_vec(), chosen: shown }
        if shown() == ActionsSubTab::LimitedUse {
            if actions.limited.is_empty() {
                p { class: "empty", "No limited-use actions." }
            }
            for Rollable { row, roll } in actions.limited {
                FeatureCard { key: "{row.name}", feature: row, roll, locked }
            }
        }
        for group in groups {
            section { key: "{group.title}",
                h2 { class: "group", "{group.title}" }
                for (i, Rollable { row, roll }) in group.attacks.into_iter().enumerate() {
                    AttackCard { key: "{i}", attack: row, roll }
                }
                BasicActions { actions: group.basic }
                for (title, spells) in group.spells {
                    SpellRefs { key: "{title}", title, spells }
                }
                for Rollable { row, roll } in group.features {
                    FeatureCard { key: "{row.name}", feature: row, roll, locked }
                }
            }
        }
    }
}

#[component]
fn AttackCard(attack: AttackRow, roll: Option<RollRequest>) -> Element {
    let open = use_context::<Open>();
    let facts = [&attack.kind, &attack.range, &attack.notes]
        .into_iter()
        .filter(|part| !part.is_empty() && *part != "--")
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    let popup = Popup::Text {
        title: attack.name.clone(),
        facts: facts.clone(),
        text: attack.description.clone(),
    };
    rsx! {
        div { class: "card with-roll",
            button { class: "row", onclick: move |_| open.show(popup.clone()),
                span { class: "row-name", "{attack.name}" }
                span { class: "row-facts", "{facts}" }
            }
            Numbers { hit_dc: attack.hit_dc, effect: attack.damage, roll }
        }
    }
}

/// The bonus or save DC of an attack and what it does. A tap rolls it.
#[component]
fn Numbers(hit_dc: String, effect: String, roll: Option<RollRequest>) -> Element {
    let send_roll = use_roll();
    if hit_dc.is_empty() && effect.is_empty() {
        return rsx! {};
    }
    let numbers = rsx! {
        if !hit_dc.is_empty() {
            strong { "{hit_dc}" }
        }
        if !effect.is_empty() {
            span { "{effect}" }
        }
    };
    match roll {
        Some(request) => rsx! {
            button {
                class: "row-numbers",
                aria_label: "Roll {request.title}: {request.label()}",
                onclick: move |_| send_roll(request.clone()),
                {numbers}
            }
        },
        None => rsx! {
            span { class: "row-numbers", {numbers} }
        },
    }
}

#[component]
fn BasicActions(actions: Vec<(&'static str, String)>) -> Element {
    // A long list stays closed, so the character's own actions come first.
    if actions.len() > 3 {
        let names = actions.iter().map(|(name, _)| *name).collect::<Vec<_>>();
        rsx! {
            details { class: "card",
                summary {
                    span { class: "row-name", "Standard actions" }
                    span { class: "row-facts one-line", {names.join(", ")} }
                }
                BasicChips { actions }
            }
        }
    } else {
        rsx! {
            BasicChips { actions }
        }
    }
}

#[component]
fn BasicChips(actions: Vec<(&'static str, String)>) -> Element {
    let open = use_context::<Open>();
    rsx! {
        div { class: "chips wrap",
            for (name, text) in actions {
                button {
                    key: "{name}",
                    onclick: move |_| {
                        open.show(Popup::Text {
                            title: name.to_string(),
                            facts: "Standard action".into(),
                            text: text.clone(),
                        });
                    },
                    "{name}"
                }
            }
        }
    }
}

#[component]
fn SpellRefs(title: &'static str, spells: Vec<ListedSpell>) -> Element {
    let open = use_context::<Open>();
    rsx! {
        h3 { "{title}" }
        div { class: "chips wrap",
            for (i, (spell, key)) in spells.into_iter().enumerate() {
                button {
                    key: "{i}",
                    onclick: {
                        let text = Popup::Text {
                            title: spell.name.clone(),
                            facts: level_name(spell.level),
                            text: spell.description.clone(),
                        };
                        let popup = key.map_or(text, Popup::Spell);
                        move |_| open.show(popup.clone())
                    },
                    "{spell.name} "
                    small { class: "quiet",
                        if spell.level > 0 { "{ordinal(spell.level)}" } else { "cantrip" }
                    }
                }
            }
        }
    }
}

#[component]
fn FeatureCard(feature: FeatureRow, roll: Option<RollRequest>, locked: bool) -> Element {
    let open = use_context::<Open>();
    let send_roll = use_roll();
    let facts = [
        (feature.activation == Activation::Special).then(|| "Special".to_string()),
        feature.temp_hp.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let popup = Popup::Text {
        title: feature.name.clone(),
        facts: facts.clone(),
        text: feature.description.clone(),
    };
    rsx! {
        div { class: "card",
            button { class: "feature", onclick: move |_| open.show(popup.clone()),
                span { class: "row-name", "{feature.name}" }
                if !facts.is_empty() {
                    span { class: "row-facts good", "{facts}" }
                }
                span { class: "summary", {feature.description.lines().next().unwrap_or_default()} }
            }
            if let Some(request) = roll {
                button {
                    class: "roll-wide",
                    aria_label: "Roll {request.title}",
                    onclick: move |_| send_roll(request.clone()),
                    "Roll {request.label()}"
                }
            }
            if let Some(uses) = &feature.uses {
                Counter { feature: feature.clone(), uses: uses.clone(), locked }
            }
            if let Some(pool) = &feature.shares {
                p { class: "shares",
                    "Uses {pool.label}: {pool.uses.current}/{pool.uses.max}"
                    if pool.regain > 0 { " · regains {pool.regain}" }
                }
            }
        }
    }
}

#[component]
fn Counter(feature: FeatureRow, uses: Uses, locked: bool) -> Element {
    let send = use_send();
    let left = uses.current.clamp(0, uses.max.max(0));
    let change = |delta: i32| {
        let feature = feature.clone();
        move |_| send(Command::ChangeUses(Box::new(feature.clone()), delta))
    };
    let die = uses.die.clone().unwrap_or_default();
    rsx! {
        div { class: "counter",
            span { aria_label: "{left} of {uses.max} left",
                if uses.max <= MOST_MARKS {
                    span { class: "pips",
                        {"●".repeat(left as usize)}
                        {"○".repeat((uses.max - left).max(0) as usize)}
                    }
                } else {
                    "{left}/{uses.max}"
                }
                " {die}"
                small { class: "quiet", " / {uses.reset}" }
            }
            button { disabled: locked || left == 0, onclick: change(-1), "Use" }
            button {
                aria_label: "Get one back",
                disabled: locked || left >= uses.max,
                onclick: change(1),
                "+"
            }
        }
    }
}

// ── Spells ──────────────────────────────────────────────────────────────────

fn level_name(level: i32) -> String {
    match level {
        0 => "Cantrip".into(),
        level => format!("{} level", ordinal(level)),
    }
}

#[component]
pub fn SpellsTab(spells: Option<Spells>, locked: bool) -> Element {
    let shown = use_signal(|| None::<i32>);
    let mut prepared_only = use_signal(|| false);
    let Some(spells) = spells else {
        return rsx! {
            p { class: "empty", "This character has no spells." }
        };
    };
    let mut levels: Vec<i32> = spells.known.iter().map(|spell| spell.level).collect();
    levels.dedup();
    let mut choices = vec![(None, "All".to_string())];
    choices.extend(levels.iter().map(|&level| {
        let name = match level {
            0 => "Cantrips".into(),
            level => ordinal(level),
        };
        (Some(level), name)
    }));
    let groups = levels
        .into_iter()
        .filter(|level| shown().is_none_or(|only| only == *level))
        .map(|level| {
            let of_level = spells
                .known
                .iter()
                .filter(|spell| spell.level == level)
                .filter(|spell| !prepared_only() || spell.prepared != Prepared::No)
                .cloned()
                .collect::<Vec<_>>();
            (level, of_level)
        })
        .filter(|(_, spells)| !spells.is_empty())
        .collect::<Vec<_>>();
    rsx! {
        if !spells.stats.is_empty() {
            dl { class: "stats",
                for (name, value) in spells.stats {
                    div { key: "{name}",
                        dt { "{name}" }
                        dd { class: if value.len() > 4 { "long" }, "{value}" }
                    }
                }
            }
        }
        if !spells.slots.is_empty() {
            section {
                h2 { "Spell slots" }
                ul { class: "slots",
                    for slots in spells.slots {
                        SlotRow { key: "{slots.level}{slots.pact}", slots, locked }
                    }
                }
            }
        }
        for (ability, names) in spells.sources {
            p { key: "{ability}", class: "quiet source", "{ability}: {names}" }
        }
        if spells.known.is_empty() {
            p { class: "empty", "No spells known yet." }
        } else {
            Chips { choices, chosen: shown }
            label { class: "check",
                input {
                    r#type: "checkbox",
                    onchange: move |event| prepared_only.set(event.checked()),
                }
                "Only prepared spells"
            }
        }
        for (level, spells) in groups {
            section { key: "{level}",
                h2 { class: "group", {level_name(level)} }
                for (i, spell) in spells.into_iter().enumerate() {
                    SpellCard { key: "{i}", spell }
                }
            }
        }
    }
}

#[component]
fn SlotRow(slots: Slots, locked: bool) -> Element {
    let send = use_send();
    let left = slots.max - slots.used;
    let name = if slots.pact {
        format!("Pact {}", ordinal(slots.level as i32))
    } else {
        ordinal(slots.level as i32)
    };
    rsx! {
        li { class: "counter",
            span { aria_label: "{name} level: {left} of {slots.max} slots left",
                b { "{name}" }
                span { class: "pips",
                    {"●".repeat(left.max(0) as usize)}
                    {"○".repeat(slots.used.max(0) as usize)}
                }
            }
            button {
                disabled: locked || left <= 0,
                onclick: move |_| send(Command::SpendSlot(slots)),
                "Use"
            }
            button {
                aria_label: "Get one back",
                disabled: locked || slots.used <= 0,
                onclick: move |_| send(Command::RecoverSlot(slots)),
                "+"
            }
        }
    }
}

#[component]
fn SpellCard(spell: KnownSpell) -> Element {
    let open = use_context::<Open>();
    let key = spell.key;
    let (mark, class, meaning) = match spell.prepared {
        Prepared::Cantrip => ("", "", ""),
        Prepared::Always => ("◆ ", "expert", "Always prepared"),
        Prepared::Yes => ("● ", "good", "Prepared"),
        Prepared::No => ("○ ", "quiet", "Not prepared"),
    };
    rsx! {
        div { class: "card with-roll",
        button { class: "row", onclick: move |_| open.show(Popup::Spell(key)),
            span { class: "row-name",
                if !mark.is_empty() {
                    span { class, role: "img", aria_label: meaning, "{mark}" }
                }
                "{spell.name}"
            }
            span { class: "row-facts",
                if spell.concentrating == Some(true) {
                    b { class: "half", "Concentrating · " }
                }
                "{spell.summary}"
            }
        }
        Numbers {
            hit_dc: spell.hit_dc.unwrap_or_default(),
            effect: spell.effect.unwrap_or_default(),
            roll: spell.roll,
        }
        }
    }
}

// ── Inventory ───────────────────────────────────────────────────────────────

#[component]
pub fn InventoryTab(inventory: Inventory, locked: bool) -> Element {
    let open = use_context::<Open>();
    rsx! {
        div { class: "coins",
            for (kind, (name, owned)) in inventory.coins.into_iter().enumerate() {
                button {
                    key: "{name}",
                    disabled: locked,
                    onclick: move |_| open.show(Popup::Coins(kind)),
                    span { class: "label", "{name}" }
                    "{owned}"
                }
            }
        }
        p { class: if inventory.too_heavy { "low source" } else { "quiet source" },
            "Carried: {inventory.carried}"
        }
        if inventory.items.is_empty() {
            p { class: "empty", "No items yet." }
        }
        for item in inventory.items {
            button {
                key: "{item.id}",
                class: "card row",
                onclick: move |_| open.show(Popup::Item(item.id)),
                span { class: "row-name",
                    "{item.name}"
                    if item.quantity != 1 {
                        span { class: "quiet", " ×{item.quantity}" }
                    }
                }
                span { class: "row-facts",
                    if item.equipped {
                        span { class: "good", "Equipped " }
                    }
                    if item.attuned {
                        span { class: "expert", "Attuned " }
                    }
                }
                span { class: "row-numbers",
                    if let Some(weight) = &item.weight {
                        span { "{weight}" }
                    }
                }
            }
        }
    }
}

// ── Features and traits ─────────────────────────────────────────────────────

#[component]
pub fn FeaturesTab(groups: Vec<FeatureGroup>) -> Element {
    rsx! {
        if groups.is_empty() {
            p { class: "empty", "No features or traits yet." }
        } else {
            p { class: "quiet source", "Tap a feature to read it." }
        }
        for group in groups {
            section { key: "{group.title}",
                h2 { class: "group", "{group.title}" }
                for (i, feature) in group.features.into_iter().enumerate() {
                    details { key: "{i}", class: "card",
                        summary {
                            span { class: "row-name", "{feature.name}" }
                            span { class: "row-facts",
                                "{feature.note}"
                                if let Some(temp_hp) = &feature.temp_hp {
                                    b { class: "good", " {temp_hp}" }
                                }
                            }
                        }
                        if feature.text.is_empty() {
                            p { class: "quiet", "The compendium has no text for this." }
                        } else {
                            Paragraphs { text: feature.text }
                        }
                    }
                }
            }
        }
    }
}

// ── Training, background and notes ──────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    Training,
    Background,
    Notes,
}

#[component]
pub fn MoreTab(
    training: Vec<Section>,
    background: Vec<Section>,
    notes: String,
    locked: bool,
) -> Element {
    let shown = use_signal(|| Page::Training);
    rsx! {
        Chips {
            choices: vec![
                (Page::Training, "Proficiencies".to_string()),
                (Page::Background, "Background".to_string()),
                (Page::Notes, "Notes".to_string()),
            ],
            chosen: shown,
        }
        match shown() {
            Page::Training => rsx! {
                Sections { sections: training }
            },
            Page::Background => rsx! {
                if background.is_empty() {
                    p { class: "empty", "No background yet." }
                }
                Sections { sections: background }
            },
            Page::Notes => rsx! {
                Notes { notes, locked }
            },
        }
    }
}

#[component]
fn Sections(sections: Vec<Section>) -> Element {
    rsx! {
        for (i, section) in sections.into_iter().enumerate() {
            section { key: "{i}",
                h2 { class: "group", "{section.title}" }
                if !section.rows.is_empty() {
                    dl { class: "facts",
                        for (i, (label, value)) in section.rows.into_iter().enumerate() {
                            div { key: "{i}",
                                dt { "{label}" }
                                dd { "{value}" }
                            }
                        }
                    }
                }
                if !section.text.is_empty() {
                    Paragraphs { text: section.text.join("\n") }
                }
            }
        }
    }
}

#[component]
fn Notes(notes: String, locked: bool) -> Element {
    let send = use_send();
    let mut draft = use_context::<Draft>().0;
    let changed = draft.read().is_some();
    // Leaving the field saves too, so nothing typed gets lost.
    let mut save = move || {
        if let Some(notes) = draft.take() {
            send(Command::SaveNotes(notes));
        }
    };
    rsx! {
        label { r#for: "notes", class: "label", "Notes" }
        textarea {
            id: "notes",
            readonly: locked && !changed,
            initial_value: "{notes}",
            placeholder: "Alignment: Neutral Good\nIdeal: ...\nWhat happened last session",
            oninput: move |event| {
                let typed = event.value();
                draft.set((typed != notes).then_some(typed));
            },
            onblur: move |_| save(),
        }
        button {
            class: "primary wide",
            disabled: !changed,
            onclick: move |_| save(),
            if changed { "Save notes" } else { "Saved" }
        }
    }
}
