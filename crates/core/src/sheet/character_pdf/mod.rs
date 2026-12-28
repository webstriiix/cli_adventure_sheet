//! The open character as a PDF to print: the main page, features and equipment,
//! more of both, the character's story, and spells. Whatever does not fit goes
//! on extra pages.

mod content;
mod flow;
mod frames;

use crate::Core;
use crate::models::character::Character;
use crate::models::rules::{SKILLS, ability_full_name, format_modifier};
use crate::pdf::{self, Page, Style};
use crate::sheet::characteristics::{characteristics, other_notes};
use crate::sheet::creature_size::pounds;
use crate::sheet::table_file::file_name;
use content::{SpellLine, SpellRow};
use flow::{Column, Flow, largest};
use frames::{Area, LABEL, box_frame, footer, frame, header, panel, pill, shield, value_box};

const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
/// Captions of columns.
const CAPTION: Style = Style::new(6.0).gray(0.45);
const CELL_GRAY: f32 = 0.92;

/// Rows of the first page's attack table before they get lower.
const ATTACKS: usize = 6;
const MOST_ATTACKS: usize = 10;

/// Size of the text in the long boxes.
const TEXT: f32 = 7.0;
const TEXT_WIDTH: f32 = 168.0;
const TEXT_LEFT: [f32; 3] = [38.0, 220.0, 402.0];

/// Rows of the equipment lists.
const ITEM_ROWS: usize = 15;
const ITEM_ROWS_ABOVE_ATTUNED: usize = 11;
const ATTUNED_ROWS: usize = 3;
const ITEM_PITCH: f32 = 14.85;

/// An item with its amount and weight.
type ItemRow = [String; 3];

/// A file to save.
pub struct CharacterPdf {
    pub name: String,
    pub bytes: Vec<u8>,
    /// Some letters are not in the font, so there are question marks.
    pub loses_letters: bool,
}

impl Core {
    /// `None` when no character is open.
    pub fn character_pdf(&self) -> Option<CharacterPdf> {
        let c = self.active_character.as_ref()?;
        let mut pages = vec![self.main_page(c)];
        self.feature_pages(c, &mut pages);
        self.story_pages(c, &mut pages);
        self.spell_pages(&mut pages);
        pages.iter_mut().for_each(footer);
        Some(CharacterPdf {
            name: format!("{} (Character Sheet).pdf", file_name(&c.name)),
            bytes: pdf::write(&c.name, pages),
            loses_letters: pdf::loses_letters(&c.name) || pdf::loses_letters(&self.notes_text()),
        })
    }

    /// A page with the name, class and species at the top.
    fn page(&self, c: &Character) -> Page {
        let mut page = Page::default();
        header(&mut page, &c.name, "CHARACTER NAME");
        let notes = self.notes_text();
        let background = self.background().map_or(&self.char_bg_name, |b| &b.name);
        for (x, y, width, label, value) in [
            (
                270.0,
                57.0,
                190.0,
                "CLASS & LEVEL",
                self.all_classes_display(),
            ),
            (470.0, 57.0, 98.0, "PLAYER NAME", story(&notes, &["Player"])),
            (270.0, 83.0, 105.0, "SPECIES", self.species_label()),
            (383.0, 83.0, 88.0, "BACKGROUND", background.clone()),
            (
                479.0,
                83.0,
                89.0,
                "EXPERIENCE POINTS",
                self.experience_label(),
            ),
        ] {
            page.fitted(x + 1.5, y, width, Style::new(8.5), &value);
            page.line((x, y + 4.0), (x + width, y + 4.0), 0.5, 0.6);
            page.text(x, y + 11.5, Style::new(6.5), label);
        }
        page
    }

    fn main_page(&self, c: &Character) -> Page {
        let mut page = self.page(c);
        let p = &mut page;
        let standing = self.standing();

        panel(p, Area::new(27.0, 126.0, 60.0, 481.0));
        for (i, ability) in ABILITIES.iter().enumerate() {
            let top = 144.0 + 76.7 * i as f32;
            box_frame(p, Area::new(32.0, top, 50.0, 57.0));
            let name = ability_full_name(ability).to_uppercase();
            p.fitted(57.0, top + 9.0, 41.0, LABEL.centered(), &name);
            let score = c.get_ability_score(ability).to_string();
            p.text(57.0, top + 32.0, Style::new(20.0).centered(), &score);
            p.ellipse(
                (57.0, top + 52.0),
                (14.0, 9.5),
                Some(pdf::WHITE),
                1.4,
                pdf::BLACK,
            );
            let modifier = format_modifier(c.ability_modifier(ability));
            p.text(57.0, top + 55.0, Style::new(8.5).centered(), &modifier);
        }

        let saves = Area::new(94.0, 126.0, 112.0, 159.0);
        frame(p, saves, "SAVING THROWS");
        for (i, ability) in ABILITIES.iter().enumerate() {
            let (proficient, expert, total) = self.saving_throw(c, ability);
            let y = 139.5 + 13.5 * i as f32;
            check_line(p, y, mark(proficient, expert), total);
            p.text(131.0, y, Style::new(7.0), ability_full_name(ability));
        }
        p.text(150.0, 226.0, CAPTION.centered(), "Saving Throw Modifiers");
        let column = Column {
            x: 101.0,
            top: 228.0,
            bottom: 275.0,
        };
        largest((7.0, 5.0), 98.0, column, |flow| {
            standing.saves.iter().for_each(|text| flow.text(text));
        })
        .pour(Some(p), &[column]);

        frame(p, Area::new(94.0, 295.0, 112.0, 310.0), "SKILLS");
        for (i, (skill, ability, _)) in SKILLS.iter().enumerate() {
            let (proficient, expert, total) = self.skill_check(c, skill, ability);
            let y = 309.5 + 13.5 * i as f32;
            check_line(p, y, mark(proficient, expert), total);
            p.text(131.0, y, Style::new(7.0), skill);
            let after = 134.5 + pdf::text_width(skill, pdf::Font::Regular, 7.0);
            p.text(after, y, Style::new(5.5).gray(0.3), ability);
        }
        for i in SKILLS.len()..SKILLS.len() + 3 {
            let y = 309.5 + 13.5 * i as f32;
            p.ellipse((104.5, y - 2.5), (3.4, 3.4), None, 0.8, pdf::BLACK);
            p.line((112.0, y + 1.5), (126.0, y + 1.5), 0.5, pdf::BLACK);
            p.line((132.0, y + 1.5), (192.0, y + 1.5), 0.5, 0.6);
        }

        self.combat_boxes(p, c, &standing.defenses);
        self.hit_point_boxes(p, c);

        frame(
            p,
            Area::new(409.0, 274.0, 177.0, 172.0),
            "PROFICIENCIES & TRAINING",
        );
        let column = Column {
            x: 416.0,
            top: 279.0,
            bottom: 436.0,
        };
        largest((8.0, 5.0), 163.0, column, |flow| self.trainings(flow)).pour(Some(p), &[column]);

        frame(p, Area::new(217.0, 456.0, 369.0, 149.0), "ACTIONS");
        let columns = [227.0, 406.0].map(|x| Column {
            x,
            top: 462.0,
            bottom: 591.0,
        });
        let mut actions = Flow::new(TEXT, 170.0);
        // The whole text is on the next page anyway.
        for sentences in [usize::MAX, 3, 2, 1, 0] {
            actions = Flow::new(TEXT, 170.0);
            self.actions(&mut actions, sentences);
            if actions.fits(&columns) {
                break;
            }
        }
        actions.pour(Some(p), &columns);

        frame(p, Area::new(27.0, 617.0, 179.0, 149.0), "SENSES");
        let names = ["PERCEPTION", "INSIGHT", "INVESTIGATION"];
        for (i, (name, value)) in names.iter().zip(self.passive_senses()).enumerate() {
            let y = 634.0 + 30.0 * i as f32;
            pill(p, Area::new(50.0, y - 9.0, 148.0, 18.0), 0.6);
            p.ellipse((50.0, y), (14.0, 12.0), Some(pdf::WHITE), 1.0, 0.6);
            let number = value.to_string();
            p.text(50.0, y + 4.0, Style::new(11.5).centered(), &number);
            p.text(77.0, y + 2.2, Style::new(6.5), &format!("PASSIVE {name}"));
        }
        if let Some(feet) = standing.darkvision {
            p.text(
                40.0,
                728.0,
                Style::new(8.0),
                &format!("Darkvision {feet} ft."),
            );
        }

        self.attack_table(p);
        page
    }

    /// Initiative, armor class, defenses and speed.
    fn combat_boxes(&self, p: &mut Page, c: &Character, defenses: &[String]) {
        panel(p, Area::new(217.0, 126.0, 180.0, 321.0));
        frame(p, Area::new(226.0, 136.0, 60.0, 58.0), "INITIATIVE");
        let initiative = format_modifier(self.initiative().modifier);
        p.text(256.0, 168.0, Style::new(15.0).centered(), &initiative);
        shield(p, (355.0, 132.0), (30.0, 66.0));
        p.text(355.0, 147.0, LABEL.centered(), "ARMOR");
        let armor = self.calc_ac(c.ability_modifier("dex")).to_string();
        p.text(355.0, 171.0, Style::new(15.0).centered(), &armor);
        p.text(355.0, 186.0, LABEL.centered(), "CLASS");

        frame(p, Area::new(226.0, 206.0, 162.0, 48.0), "DEFENSES");
        let column = Column {
            x: 234.0,
            top: 209.0,
            bottom: 245.0,
        };
        largest((8.0, 5.0), 146.0, column, |flow| {
            defenses.iter().for_each(|text| flow.text(text));
        })
        .pour(Some(p), &[column]);

        for (y, label) in [
            (280.0, "HEROIC INSPIRATION"),
            (317.5, "PROFICIENCY BONUS"),
            (358.5, "ABILITY SAVE DC"),
        ] {
            pill(p, Area::new(238.0, y - 11.0, 150.0, 22.0), pdf::BLACK);
            p.text(313.0, y + 2.5, LABEL.centered(), label);
        }
        let inspired = if c.inspiration { "X" } else { "" };
        value_box(p, (239.0, 280.0), inspired);
        p.ellipse(
            (239.0, 317.5),
            (15.5, 15.5),
            Some(pdf::WHITE),
            1.6,
            pdf::BLACK,
        );
        let bonus = format_modifier(self.proficiency());
        p.text(239.0, 321.0, Style::new(10.0).centered(), &bonus);
        let casting = self.casting();
        let (ability, dc) = casting
            .first()
            .map_or(("", String::new()), |c| (&c.1, c.3.to_string()));
        value_box(p, (239.0, 358.5), ability);
        value_box(p, (374.0, 358.5), &dc);

        frame(p, Area::new(226.0, 384.0, 162.0, 49.0), "SPEED");
        let column = Column {
            x: 238.0,
            top: 388.0,
            bottom: 424.0,
        };
        largest((8.0, 5.0), 140.0, column, |flow| {
            self.speed_lines().iter().for_each(|text| flow.text(text));
        })
        .pour(Some(p), &[column]);
    }

    /// Hit points, hit dice and death saves. What changes in play stays empty,
    /// to fill in with a pencil.
    fn hit_point_boxes(&self, p: &mut Page, c: &Character) {
        panel(p, Area::new(407.0, 126.0, 180.0, 137.0));
        frame(p, Area::new(415.0, 135.0, 164.0, 62.0), "HIT POINTS");
        let temporary = match c.temp_hp {
            0 => "--".to_string(),
            extra => extra.to_string(),
        };
        for (x, label, value) in [
            (444.0, "Max HP", Some(c.max_hp.to_string())),
            (497.0, "Current HP", None),
            (550.0, "Temp HP", Some(temporary)),
        ] {
            p.text(x, 146.0, Style::new(6.5).centered(), label);
            match value {
                Some(value) => {
                    frames::octagon(p, Area::new(x - 21.0, 149.0, 42.0, 33.0), 0.7);
                    p.fitted(x, 172.0, 36.0, Style::new(18.0).centered(), &value);
                }
                None => p.line((x - 24.0, 181.0), (x + 24.0, 181.0), 0.5, 0.5),
            }
        }
        frame(p, Area::new(415.0, 205.0, 79.0, 49.0), "HIT DICE");
        p.text(421.0, 219.0, Style::new(6.5).gray(0.5), "Total");
        let dice = self.hit_dice();
        let dice: Vec<_> = dice
            .iter()
            .map(|(die, n, _)| format!("{n}d{die}"))
            .collect();
        p.fitted(440.0, 218.5, 47.0, Style::new(9.0), &dice.join(" + "));
        p.line((438.0, 221.0), (488.0, 221.0), 0.5, 0.6);
        frame(p, Area::new(501.0, 205.0, 78.0, 49.0), "DEATH SAVES");
        for (y, label) in [(216.0, "SUCCESSES"), (231.0, "FAILURES")] {
            p.fitted(537.5, y + 2.0, 31.0, Style::new(5.8).right(), label);
            p.line((543.0, y), (568.0, y), 0.8, pdf::BLACK);
            for x in [543.0, 555.5, 568.0] {
                p.ellipse((x, y), (4.2, 4.2), Some(pdf::WHITE), 1.1, pdf::BLACK);
            }
        }
    }

    fn attack_table(&self, p: &mut Page) {
        frame(
            p,
            Area::new(217.0, 619.0, 369.0, 147.0),
            "WEAPON ATTACKS & CANTRIPS",
        );
        let columns = [
            (223.0, 114.0, "NAME"),
            (341.0, 32.0, "HIT / DC"),
            (377.0, 74.0, "DAMAGE/TYPE"),
            (455.0, 125.0, "NOTES"),
        ];
        for (x, _, label) in columns {
            p.text(x, 628.5, CAPTION, label);
        }
        let attacks = self.attacks();
        let rows = attacks.len().clamp(ATTACKS, MOST_ATTACKS);
        let pitch = 122.0 / rows as f32;
        for row in 0..rows {
            let top = 631.0 + pitch * row as f32;
            for (x, width, _) in columns {
                frames::cell(p, Area::new(x, top, width, pitch * 0.8), CELL_GRAY);
            }
            let Some(attack) = attacks.get(row) else {
                continue;
            };
            let texts = [&attack.name, &attack.hit, &attack.damage, &attack.notes];
            let style = Style::new((pitch * 0.5).min(8.5));
            for ((x, width, _), text) in columns.iter().zip(texts) {
                let y = top + pitch * 0.4 + style.size * 0.35;
                p.fitted(x + 4.0, y, width - 7.0, style, text);
            }
        }
        if attacks.len() > rows {
            let more = format!("and {} more", attacks.len() - rows);
            p.text(580.0, 762.0, CAPTION.right(), &more);
        }
    }

    // ── Features and equipment ─────────────────────────────────────────────

    fn feature_pages(&self, c: &Character, pages: &mut Vec<Page>) {
        let mut features = Flow::new(TEXT, TEXT_WIDTH);
        self.features(&mut features);
        let (mut items, attuned) = self.equipment();
        let columns = |bottom| {
            TEXT_LEFT.map(|x| Column {
                x,
                top: 134.0,
                bottom,
            })
        };

        let mut page = self.page(c);
        frame(
            &mut page,
            Area::new(28.0, 128.0, 556.0, 367.0),
            "FEATURES & TRAITS",
        );
        features.pour(Some(&mut page), &columns(482.0));
        self.equipment_box(&mut page, c, &mut items, attuned);
        pages.push(page);

        // The second page is there even when it is empty, for a pencil.
        let mut first = true;
        while first || !features.is_empty() || !items.is_empty() {
            let mut page = self.page(c);
            let with_items = first || !items.is_empty();
            let height = if with_items { 367.0 } else { 638.0 };
            let area = Area::new(28.0, 128.0, 556.0, height);
            frame(&mut page, area, "ADDITIONAL FEATURES & TRAITS");
            features.pour(Some(&mut page), &columns(area.y + height - 13.0));
            if with_items {
                let area = Area::new(28.0, 509.0, 556.0, 257.0);
                frame(&mut page, area, "ADDITIONAL EQUIPMENT");
                for x in [111.0, 349.0] {
                    item_captions(&mut page, x, 520.0, "NAME");
                    item_rows(&mut page, x, 534.0, take(&mut items, ITEM_ROWS));
                }
            }
            pages.push(page);
            first = false;
        }
    }

    /// Everything carried, and the magic items that are attuned.
    fn equipment(&self) -> (Vec<ItemRow>, Vec<ItemRow>) {
        let mut items = Vec::new();
        let mut attuned = Vec::new();
        for item in &self.char_inventory {
            let weight = self
                .item_weight(item.item_id)
                .map(|each| each * f64::from(item.quantity))
                .filter(|weight| *weight > 0.0)
                .map_or("--".to_string(), |weight| format!("{} lb.", pounds(weight)));
            let row = [
                self.item_name(item.item_id),
                item.quantity.to_string(),
                weight,
            ];
            if item.is_attuned && attuned.len() < ATTUNED_ROWS {
                attuned.push(row);
            } else {
                items.push(row);
            }
        }
        (items, attuned)
    }

    fn equipment_box(
        &self,
        p: &mut Page,
        c: &Character,
        items: &mut Vec<ItemRow>,
        attuned: Vec<ItemRow>,
    ) {
        frame(p, Area::new(28.0, 509.0, 556.0, 257.0), "EQUIPMENT");
        let coins = [
            ("CP", c.cp),
            ("SP", c.sp),
            ("EP", c.ep),
            ("GP", c.gp),
            ("PP", c.pp),
        ];
        for (i, (coin, amount)) in coins.into_iter().enumerate() {
            let y = 533.0 + 28.7 * i as f32;
            frames::octagon(p, Area::new(34.0, y - 11.5, 64.0, 23.0), pdf::BLACK);
            p.text(39.0, y + 2.0, Style::new(5.5).gray(0.45), coin);
            p.fitted(
                68.0,
                y + 4.0,
                46.0,
                Style::new(11.0).centered(),
                &amount.to_string(),
            );
        }
        let limits = self.carry_limits();
        let limit =
            |value: Option<f64>| value.map_or("--".into(), |v| format!("{} lb.", pounds(v)));
        for (i, (label, value)) in [
            ("WEIGHT CARRIED", limit(Some(self.carried_weight()))),
            ("ENCUMBERED", limit(limits.map(|l| l.carry))),
            ("PUSH/DRAG/LIFT", limit(limits.map(|l| l.push_drag_lift))),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 672.0 + 28.5 * i as f32;
            p.text(66.0, y, Style::new(6.0).centered(), label);
            frames::cell(p, Area::new(35.0, y + 4.0, 62.0, 16.0), CELL_GRAY);
            p.text(66.0, y + 15.0, Style::new(8.5).centered(), &value);
        }
        item_captions(p, 111.0, 520.0, "NAME");
        item_rows(p, 111.0, 534.0, take(items, ITEM_ROWS));
        item_captions(p, 349.0, 520.0, "NAME");
        item_rows(p, 349.0, 534.0, take(items, ITEM_ROWS_ABOVE_ATTUNED));
        item_captions(p, 349.0, 699.0, "ATTUNED MAGIC ITEMS");
        item_rows(p, 349.0, 713.0, attuned);
    }

    // ── Story ──────────────────────────────────────────────────────────────

    fn story_pages(&self, c: &Character, pages: &mut Vec<Page>) {
        let mut page = Page::default();
        let p = &mut page;
        header(p, &c.name, "CHARACTER NAME");
        let notes = self.notes_text();
        let size = match self.size_label().as_str() {
            "unknown" => String::new(),
            size => size.replace(" (not chosen)", ""),
        };
        let cells = [
            ("GENDER", story(&notes, &["Gender", "Pronouns"])),
            ("AGE", story(&notes, &["Age"])),
            ("SIZE", size),
            ("HEIGHT", story(&notes, &["Height"])),
            ("WEIGHT", story(&notes, &["Weight"])),
            ("ALIGNMENT", story(&notes, &["Alignment"])),
            ("FAITH", story(&notes, &["Faith"])),
            ("SKIN", story(&notes, &["Skin"])),
            ("EYES", story(&notes, &["Eyes"])),
            ("HAIR", story(&notes, &["Hair"])),
        ];
        for (i, (label, value)) in cells.iter().enumerate() {
            let (x, y) = (268.0 + 61.0 * (i % 5) as f32, 57.0 + 26.0 * (i / 5) as f32);
            p.fitted(x, y, 57.0, Style::new(8.0), value);
            p.line((x, y + 4.0), (x + 57.0, y + 4.0), 0.5, 0.6);
            p.text(x, y + 11.5, Style::new(6.5), label);
        }

        frame(
            p,
            Area::new(28.0, 121.0, 179.0, 238.0),
            "CHARACTER APPEARANCE",
        );
        // For a drawing.
        let picture = Area::new(39.0, 129.0, 157.0, 141.0);
        p.shape(&picture.outline(0.0), None, 1.0, 0.7);
        frame(
            p,
            Area::new(218.0, 121.0, 180.0, 238.0),
            "ALLIES & ORGANIZATIONS",
        );
        panel(p, Area::new(405.0, 117.0, 180.0, 246.0));
        frame(
            p,
            Area::new(28.0, 379.0, 180.0, 387.0),
            "CHARACTER BACKSTORY",
        );
        frame(p, Area::new(218.0, 379.0, 366.0, 387.0), "ADDITIONAL NOTES");

        let mut rest = Flow::new(TEXT, TEXT_WIDTH);
        let mut fill = |p: &mut Page, area: Area, width: f32, title: &str, text: &str| {
            let column = Column {
                x: area.x + 7.0,
                top: area.y + 4.0,
                bottom: area.y + area.height - 11.0,
            };
            let columns: Vec<Column> = (0..)
                .map(|i| column.x + i as f32 * (width + 10.0))
                .take_while(|x| x + width < area.x + area.width)
                .map(|x| Column { x, ..column })
                .collect();
            let mut flow = Flow::new(TEXT, width);
            text.lines().for_each(|line| flow.text(line));
            if flow.fits(&columns) {
                flow.pour(Some(p), &columns);
                return;
            }
            // Too long: all of it goes on a page of its own.
            let mut note = Flow::new(TEXT, width);
            note.text("On the next page.");
            note.pour(Some(p), &columns);
            rest.section(title);
            text.lines().for_each(|line| rest.text(line));
        };
        let appearance = Area::new(28.0, 272.0, 179.0, 87.0);
        fill(
            p,
            appearance,
            163.0,
            "Appearance",
            &story(&notes, &["Appearance"]),
        );
        let allies = Area::new(218.0, 121.0, 180.0, 238.0);
        fill(p, allies, 164.0, "Allies", &story(&notes, &["Allies"]));
        for (y, height, title, label, names) in [
            (
                127.0,
                63.0,
                "PERSONALITY TRAITS",
                "Personality",
                &["Personality", "Personality Traits"][..],
            ),
            (196.0, 49.0, "IDEALS", "Ideals", &["Ideal"]),
            (251.5, 49.0, "BONDS", "Bonds", &["Bond"]),
            (306.5, 49.0, "FLAWS", "Flaws", &["Flaw"]),
        ] {
            let area = Area::new(413.0, y, 164.0, height);
            frame(p, area, title);
            fill(p, area, 149.0, label, &story(&notes, names));
        }
        let backstory = Area::new(28.0, 379.0, 180.0, 387.0);
        fill(
            p,
            backstory,
            164.0,
            "Backstory",
            &story(&notes, &["Backstory"]),
        );
        let additional = Area::new(218.0, 379.0, 366.0, 387.0);
        fill(p, additional, TEXT_WIDTH, "Notes", &other_notes(&notes));
        pages.push(page);

        while !rest.is_empty() {
            let mut page = self.page(c);
            frame(
                &mut page,
                Area::new(28.0, 128.0, 556.0, 638.0),
                "ADDITIONAL NOTES",
            );
            let columns = TEXT_LEFT.map(|x| Column {
                x,
                top: 134.0,
                bottom: 753.0,
            });
            rest.pour(Some(&mut page), &columns);
            pages.push(page);
        }
    }

    // ── Spells ─────────────────────────────────────────────────────────────

    /// Class, ability ("CHA"), attack bonus and save DC of every casting class.
    fn casting(&self) -> Vec<(String, String, i32, i32)> {
        let abilities = self.spellcasting_sources();
        self.multiclass_spell_stats()
            .into_iter()
            .map(|(class, _, attack, dc)| {
                let known = abilities.iter().find(|(name, _)| *name == class);
                let ability = known.and_then(|(_, ability)| *ability);
                let ability = ability.or_else(|| self.spellcasting_ability());
                (class, ability.unwrap_or("--").to_uppercase(), attack, dc)
            })
            .collect()
    }

    /// Nothing for a character without spells.
    fn spell_pages(&self, pages: &mut Vec<Page>) {
        const FIRST: f32 = 160.0;
        const PITCH: f32 = 11.8;
        const ROWS: usize = 50;
        let lines = self.spell_lines();
        if lines.is_empty() {
            return;
        }
        let casting = self.casting();
        let join = |value: fn(&(String, String, i32, i32)) -> String| {
            let mut values: Vec<String> = casting.iter().map(value).collect();
            values.dedup();
            values.join(" / ")
        };
        let mut rest = &lines[..];
        while !rest.is_empty() {
            let mut page = Page::default();
            let p = &mut page;
            header(p, &join(|c| c.0.clone()), "SPELLCASTING CLASS");
            for (x, label, value) in [
                (317.0, "SPELLCASTING ABILITY", join(|c| c.1.clone())),
                (420.0, "SPELL SAVE DC", join(|c| c.3.to_string())),
                (523.0, "SPELL ATTACK BONUS", join(|c| format_modifier(c.2))),
            ] {
                frames::octagon(p, Area::new(x - 38.0, 48.0, 76.0, 32.0), pdf::BLACK);
                p.fitted(x, 67.5, 66.0, Style::new(10.0).centered(), &value);
                p.fitted(x, 91.0, 96.0, Style::new(6.5).centered(), label);
            }
            frame(p, Area::new(22.0, 131.0, 569.0, 632.0), "SPELLS");
            for (x, width, label, _) in SPELL_COLUMNS {
                p.fitted(x, 149.0, width, CAPTION, label);
            }
            let mut count = rest.len().min(ROWS);
            if count < rest.len() {
                // A level title stays with its first spell.
                while count > 1 && !matches!(rest[count - 1], SpellLine::Spell(_)) {
                    count -= 1;
                }
            }
            for (row, line) in rest[..count].iter().enumerate() {
                let y = FIRST + PITCH * row as f32;
                match line {
                    SpellLine::Gap => {}
                    SpellLine::Level(title, slots) => {
                        p.text(44.0, y, Style::new(6.5).bold(), title);
                        p.text(151.0, y, Style::new(6.5), slots);
                    }
                    SpellLine::Spell(spell) => {
                        for (x, width, _, text) in SPELL_COLUMNS {
                            p.fitted(x, y, width, Style::new(6.5), text(spell));
                        }
                    }
                }
            }
            rest = &rest[count..];
            while matches!(rest.first(), Some(SpellLine::Gap)) {
                rest = &rest[1..];
            }
            pages.push(page);
        }
    }
}

/// Left edge, width, caption and text of a column.
type SpellColumn = (f32, f32, &'static str, fn(&SpellRow) -> &str);

const SPELL_COLUMNS: [SpellColumn; 10] = [
    (29.0, 17.0, "PREP", |s| if s.prepared { "P" } else { "O" }),
    (48.0, 100.0, "SPELL NAME", |s| &s.name),
    (151.0, 82.0, "SOURCE", |s| &s.source),
    (236.0, 24.0, "HIT/DC", |s| &s.check),
    (263.0, 15.0, "TIME", |s| &s.time),
    (281.0, 51.0, "RANGE", |s| &s.range),
    (335.0, 20.0, "COMP", |s| &s.components),
    (358.0, 85.0, "DURATION", |s| &s.duration),
    (446.0, 35.0, "BOOK", |s| &s.book),
    (484.0, 101.0, "NOTES", |s| &s.notes),
];

/// What goes in the circle before a save or a skill.
fn mark(proficient: bool, expert: bool) -> &'static str {
    match (proficient, expert) {
        (_, true) => "E",
        (true, _) => "P",
        _ => "",
    }
}

/// The circle and the number before a save or a skill.
fn check_line(p: &mut Page, y: f32, mark: &str, total: i32) {
    p.ellipse((104.5, y - 2.5), (3.6, 3.6), None, 0.8, pdf::BLACK);
    p.text(104.5, y - 0.6, Style::new(5.2).bold().centered(), mark);
    p.text(
        119.0,
        y,
        Style::new(7.0).centered(),
        &format_modifier(total),
    );
    p.line((112.0, y + 1.5), (126.0, y + 1.5), 0.5, pdf::BLACK);
}

/// Lines of the notes with these labels.
fn story(notes: &str, labels: &[&str]) -> String {
    let lines: Vec<&str> = characteristics(notes)
        .into_iter()
        .filter(|(label, _)| labels.contains(label))
        .map(|(_, value)| value)
        .collect();
    lines.join("\n")
}

fn take(items: &mut Vec<ItemRow>, count: usize) -> Vec<ItemRow> {
    items.drain(..count.min(items.len())).collect()
}

fn item_captions(p: &mut Page, x: f32, y: f32, name: &str) {
    p.text(x, y, CAPTION, name);
    p.text(x + 162.0, y, CAPTION, "QTY");
    p.text(x + 196.0, y, CAPTION, "WEIGHT");
}

fn item_rows(p: &mut Page, x: f32, top: f32, items: Vec<ItemRow>) {
    for (row, [name, quantity, weight]) in items.iter().enumerate() {
        let y = top + ITEM_PITCH * row as f32;
        p.fitted(x + 2.0, y, 155.0, Style::new(7.0), name);
        p.text(x + 162.0, y, Style::new(7.0), quantity);
        p.text(x + 196.0, y, Style::new(7.0), weight);
    }
}

#[cfg(test)]
mod tests;
