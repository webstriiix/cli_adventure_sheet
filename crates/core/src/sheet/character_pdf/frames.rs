//! The boxes and shapes of the sheet.

use crate::pdf::{BLACK, HEIGHT, Page, Step, Style, WHITE, WIDTH};

/// Titles of boxes.
pub const LABEL: Style = Style::new(6.3).bold();

const PANEL_GRAY: f32 = 0.88;

#[derive(Debug, Clone, Copy)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn shrunk(self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.width - 2.0 * by,
            self.height - 2.0 * by,
        )
    }

    /// With the corners cut off.
    pub fn outline(self, cut: f32) -> Vec<Step> {
        let (left, top) = (self.x, self.y);
        let (right, bottom) = (left + self.width, top + self.height);
        vec![
            Step::To(left + cut, top),
            Step::To(right - cut, top),
            Step::To(right, top + cut),
            Step::To(right, bottom - cut),
            Step::To(right - cut, bottom),
            Step::To(left + cut, bottom),
            Step::To(left, bottom - cut),
            Step::To(left, top + cut),
        ]
    }
}

/// A white box with a double line and small diamonds on its corners.
pub fn box_frame(p: &mut Page, area: Area) {
    p.shape(&area.outline(5.0), Some(WHITE), 1.4, BLACK);
    p.shape(&area.shrunk(2.4).outline(4.0), None, 0.4, BLACK);
    for x in [area.x + 2.0, area.x + area.width - 2.0] {
        for y in [area.y + 2.0, area.y + area.height - 2.0] {
            let diamond = [
                Step::To(x, y - 2.2),
                Step::To(x + 2.2, y),
                Step::To(x, y + 2.2),
                Step::To(x - 2.2, y),
            ];
            p.shape(&diamond, Some(BLACK), 0.0, BLACK);
        }
    }
}

/// Such a box with a title at the bottom.
pub fn frame(p: &mut Page, area: Area, title: &str) {
    box_frame(p, area);
    let (x, y) = (area.x + area.width / 2.0, area.y + area.height - 5.0);
    p.fitted(x, y, area.width - 10.0, LABEL.centered(), title);
}

/// The gray background of a group of boxes.
pub fn panel(p: &mut Page, area: Area) {
    p.shape(&area.outline(7.0), Some(PANEL_GRAY), 0.0, BLACK);
    p.shape(&area.shrunk(2.5).outline(6.0), None, 0.7, WHITE);
}

/// A row of a table.
pub fn cell(p: &mut Page, area: Area, gray: f32) {
    p.shape(&area.outline(2.0), Some(gray), 0.0, BLACK);
}

pub fn octagon(p: &mut Page, area: Area, gray: f32) {
    let cut = area.height / 3.5;
    p.shape(&area.outline(cut), Some(WHITE), 1.2, gray);
    p.shape(&area.shrunk(2.0).outline(cut), None, 0.4, gray);
}

/// A label with a pointed right end.
pub fn pill(p: &mut Page, area: Area, gray: f32) {
    let pointed = |area: Area| {
        let (right, middle) = (area.x + area.width, area.y + area.height / 2.0);
        let tip = area.height / 3.0;
        [
            Step::To(area.x, area.y),
            Step::To(right - tip, area.y),
            Step::To(right, middle),
            Step::To(right - tip, area.y + area.height),
            Step::To(area.x, area.y + area.height),
        ]
    };
    p.shape(&pointed(area), Some(WHITE), 1.1, gray);
    p.shape(&pointed(area.shrunk(2.2)), None, 0.4, gray);
}

/// A small square with a value, on the end of a [`pill`].
pub fn value_box(p: &mut Page, (x, y): (f32, f32), value: &str) {
    let area = Area::new(x - 14.5, y - 14.0, 29.0, 28.0);
    p.shape(&area.outline(4.0), Some(WHITE), 1.6, BLACK);
    p.fitted(x, y + 3.6, 24.0, Style::new(10.0).centered(), value);
}

/// The shield around the armor class. `at` is the middle of its top.
pub fn shield(p: &mut Page, at: (f32, f32), (half, height): (f32, f32)) {
    let outline = |by: f32| {
        let (x, top) = (at.0, at.1 + by);
        let (half, bottom) = (half - by, at.1 + height - by * 1.4);
        let shoulder = top + 8.0;
        [
            Step::To(x, top),
            Step::Curve([
                (x + half * 0.35, top + 6.0),
                (x + half * 0.7, shoulder),
                (x + half, shoulder),
            ]),
            Step::Curve([
                (x + half * 1.05, bottom - 26.0),
                (x + half * 0.6, bottom - 9.0),
                (x, bottom),
            ]),
            Step::Curve([
                (x - half * 0.6, bottom - 9.0),
                (x - half * 1.05, bottom - 26.0),
                (x - half, shoulder),
            ]),
            Step::Curve([
                (x - half * 0.7, shoulder),
                (x - half * 0.35, top + 6.0),
                (x, top),
            ]),
        ]
    };
    p.shape(&outline(0.0), Some(WHITE), 1.6, BLACK);
    p.shape(&outline(2.8), None, 0.5, BLACK);
}

/// The top of a page: the ribbon with a name, and the empty box beside it.
pub fn header(p: &mut Page, name: &str, label: &str) {
    let band = [
        Step::To(12.0, 34.0),
        Step::To(300.0, 26.0),
        Step::To(600.0, 38.0),
        Step::To(560.0, 58.0),
        Step::To(600.0, 92.0),
        Step::To(330.0, 111.0),
        Step::To(40.0, 98.0),
    ];
    p.shape(&band, Some(0.93), 0.0, BLACK);

    // The ends of the ribbon that hang behind it.
    let tail = [
        Step::To(30.0, 61.0),
        Step::To(66.0, 58.0),
        Step::To(66.0, 96.0),
        Step::To(30.0, 99.0),
        Step::To(36.0, 80.0),
    ];
    p.shape(&tail, Some(WHITE), 1.2, BLACK);
    let ribbon = [
        Step::To(42.0, 52.0),
        Step::Curve([(120.0, 47.0), (190.0, 60.0), (270.0, 54.0)]),
        Step::To(270.0, 89.0),
        Step::Curve([(190.0, 95.0), (120.0, 82.0), (42.0, 87.0)]),
    ];
    p.shape(&ribbon, Some(WHITE), 1.4, BLACK);
    p.fitted(50.0, 76.0, 205.0, Style::new(15.0), name);
    p.text(70.0, 97.0, Style::new(6.5), label);

    d20(p, (64.0, 32.0), 19.0);
    p.text(90.0, 41.0, Style::new(15.0).bold(), "ADVENTURE SHEET");
    box_frame(p, Area::new(262.0, 41.0, 315.0, 62.0));
}

/// A twenty-sided die, seen from the front.
fn d20(p: &mut Page, (x, y): (f32, f32), radius: f32) {
    let at = |dx: f32, dy: f32| (x + dx * radius, y + dy * radius);
    let rim = [
        at(0.0, -1.0),
        at(0.87, -0.5),
        at(0.87, 0.5),
        at(0.0, 1.0),
        at(-0.87, 0.5),
        at(-0.87, -0.5),
    ];
    let face = [at(0.0, -0.56), at(0.5, 0.3), at(-0.5, 0.3)];
    p.shape(&rim.map(|(x, y)| Step::To(x, y)), Some(BLACK), 1.0, BLACK);
    p.shape(&face.map(|(x, y)| Step::To(x, y)), None, 0.8, WHITE);
    for (corner, ends) in [(0, [5, 0, 1]), (1, [1, 2, 3]), (2, [3, 4, 5])] {
        for end in ends {
            p.line(face[corner], rim[end], 0.8, WHITE);
        }
    }
    let number = Style::new(radius * 0.42).bold().gray(WHITE).centered();
    p.text(x, y + radius * 0.2, number, "20");
}

pub fn footer(p: &mut Page) {
    let text = "Made with Adventure Sheet";
    let style = Style::new(5.5).gray(0.6).centered();
    p.text(WIDTH / 2.0, HEIGHT - 11.0, style, text);
}
