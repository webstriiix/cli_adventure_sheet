use std::collections::{BinaryHeap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

/// Feet per square.
pub(crate) const FEET: u32 = 5;
/// The biggest step up or down between two squares, in height units.
const STEP: i32 = 2;
/// How high the eyes and the middle of a creature are, in height units.
const EYES: f32 = 4.0;
const MIDDLE: f32 = 2.0;
/// How high something low is: enough for cover, but one can look over it.
const LOW: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Square {
    pub x: i32,
    pub y: i32,
}

impl Square {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Distance in feet, where a diagonal counts as one square.
    pub fn feet_to(self, other: Self) -> u32 {
        (self.x - other.x).abs().max((self.y - other.y).abs()) as u32 * FEET
    }

    fn around(self) -> impl Iterator<Item = Self> {
        (-1..=1)
            .flat_map(move |y| (-1..=1).map(move |x| Self::new(self.x + x, self.y + y)))
            .filter(move |s| *s != self)
    }
}

/// What a thing on the map stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    /// Nothing, it is only there to look at.
    None,
    /// Movement. It gives cover.
    Low,
    /// Movement and sight.
    High,
}

/// Something that stands on a square, such as a barrel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    /// The model that an app draws for it.
    pub look: String,
    pub block: Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sight {
    Clear,
    /// Half cover: +2 to AC and Dexterity saves.
    Cover,
    Blocked,
}

/// A map of squares. Four units of height are 5 feet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Map {
    pub name: String,
    pub width: i32,
    pub height: i32,
    /// Height of the floor, `None` for a wall.
    floor: Vec<Option<i32>>,
    things: Vec<Option<Thing>>,
    pub party_start: Vec<Square>,
    pub foes_start: Vec<Square>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapError {
    pub line: usize,
    pub reason: String,
}

impl std::fmt::Display for MapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for MapError {}

/// The squares that a creature can get to, and how.
#[derive(Debug, Clone, Default)]
pub struct Steps {
    start: Option<Square>,
    /// Feet from the start, and the square before.
    reached: HashMap<Square, (u32, Square)>,
    /// Those of them where one can stay. The others only lie on the way.
    ends: HashSet<Square>,
}

impl Steps {
    pub fn feet(&self, to: Square) -> Option<u32> {
        self.ends.get(&to).map(|to| self.reached[to].0)
    }

    pub fn squares(&self) -> impl Iterator<Item = Square> {
        self.ends.iter().copied()
    }

    /// The way to a square, from the first step to the square itself.
    pub fn path(&self, to: Square) -> Option<Vec<Square>> {
        self.ends.get(&to)?;
        let mut path = vec![];
        let mut at = to;
        while Some(at) != self.start {
            path.push(at);
            at = self.reached.get(&at)?.1;
        }
        path.reverse();
        Some(path)
    }
}

impl Map {
    /// Reads a map file. Its format is described in `vtt/README.md`.
    pub fn parse(text: &str) -> Result<Self, MapError> {
        #[derive(PartialEq)]
        enum Part {
            Head,
            Ground,
            Things,
        }
        let mut part = Part::Head;
        let mut name = String::new();
        let mut legend = HashMap::new();
        let mut ground: Vec<(usize, &str)> = vec![];
        let mut above: Vec<(usize, &str)> = vec![];
        for (line, row) in text.lines().enumerate() {
            let line = line + 1;
            let fail = |reason: &str| MapError {
                line,
                reason: reason.into(),
            };
            let row = row.trim_end();
            if row.is_empty() || (part == Part::Head && row.starts_with("//")) {
                continue;
            }
            match row {
                "ground" => part = Part::Ground,
                "things" => part = Part::Things,
                _ if part == Part::Ground => ground.push((line, row)),
                _ if part == Part::Things => above.push((line, row)),
                _ => {
                    let words: Vec<_> = row.split_whitespace().collect();
                    match words[..] {
                        ["name", ..] => name = row["name".len()..].trim().to_string(),
                        ["thing", key, look, block] => {
                            let mut key = key.chars();
                            let (Some(key), None) = (key.next(), key.next()) else {
                                return Err(fail("a thing has one letter"));
                            };
                            let block = match block {
                                "none" => Block::None,
                                "low" => Block::Low,
                                "high" => Block::High,
                                _ => return Err(fail("a thing is none, low or high")),
                            };
                            legend.insert(
                                key,
                                Thing {
                                    look: look.to_string(),
                                    block,
                                },
                            );
                        }
                        _ => return Err(fail("expected a name, a thing, or the ground")),
                    }
                }
            }
        }

        let last = text.lines().count();
        if ground.is_empty() {
            return Err(MapError {
                line: last,
                reason: "the map has no ground".into(),
            });
        }
        if above.len() != ground.len() {
            return Err(MapError {
                line: last,
                reason: format!(
                    "{} rows of ground but {} of things",
                    ground.len(),
                    above.len()
                ),
            });
        }
        let width = ground[0].1.chars().count();
        let mut map = Self {
            name,
            width: width as i32,
            height: ground.len() as i32,
            floor: vec![],
            things: vec![],
            party_start: vec![],
            foes_start: vec![],
        };
        for (line, row) in ground {
            if row.chars().count() != width {
                return Err(MapError {
                    line,
                    reason: format!("the row is not {width} long"),
                });
            }
            for c in row.chars() {
                map.floor.push(match c {
                    '#' => None,
                    '.' => Some(0),
                    _ => Some(c.to_digit(10).ok_or_else(|| MapError {
                        line,
                        reason: format!("'{c}' is not ground"),
                    })? as i32),
                });
            }
        }
        for (y, (line, row)) in above.into_iter().enumerate() {
            if row.chars().count() != width {
                return Err(MapError {
                    line,
                    reason: format!("the row is not {width} long"),
                });
            }
            for (x, c) in row.chars().enumerate() {
                let square = Square::new(x as i32, y as i32);
                let thing = match c {
                    '.' | '#' => None,
                    '@' => {
                        map.party_start.push(square);
                        None
                    }
                    '!' => {
                        map.foes_start.push(square);
                        None
                    }
                    _ => Some(legend.get(&c).cloned().ok_or_else(|| MapError {
                        line,
                        reason: format!("'{c}' is not in the list of things"),
                    })?),
                };
                map.things.push(thing);
            }
        }
        for start in map.party_start.iter().chain(&map.foes_start) {
            if !map.is_open(*start) {
                return Err(MapError {
                    line: last,
                    reason: format!("a creature starts in the wall at {}, {}", start.x, start.y),
                });
            }
        }
        Ok(map)
    }

    fn index(&self, at: Square) -> Option<usize> {
        ((0..self.width).contains(&at.x) && (0..self.height).contains(&at.y))
            .then_some((at.y * self.width + at.x) as usize)
    }

    pub fn squares(&self) -> impl Iterator<Item = Square> + use<> {
        let width = self.width;
        (0..self.height).flat_map(move |y| (0..width).map(move |x| Square::new(x, y)))
    }

    /// Height of the floor, or `None` where there is a wall or nothing at all.
    pub fn floor(&self, at: Square) -> Option<i32> {
        self.floor[self.index(at)?]
    }

    pub fn thing(&self, at: Square) -> Option<&Thing> {
        self.things[self.index(at)?].as_ref()
    }

    /// Whether a creature can stand there.
    pub fn is_open(&self, at: Square) -> bool {
        self.floor(at).is_some() && self.thing(at).is_none_or(|t| t.block == Block::None)
    }

    /// Whether one step leads from a square to the one next to it.
    pub fn joined(&self, from: Square, to: Square) -> bool {
        let level = |a: Square, b: Square| match (self.floor(a), self.floor(b)) {
            (Some(a), Some(b)) => (a - b).abs() <= STEP,
            _ => false,
        };
        if !self.is_open(to) || !level(from, to) {
            return false;
        }
        // Not diagonally past a corner.
        let (a, b) = (Square::new(from.x, to.y), Square::new(to.x, from.y));
        from.x == to.x
            || from.y == to.y
            || [a, b]
                .iter()
                .all(|s| self.is_open(*s) && level(from, *s) && level(*s, to))
    }

    /// Everywhere one can walk within some feet. `through` says which squares can be
    /// crossed, `stop` where one can also stay.
    pub fn steps(
        &self,
        start: Square,
        feet: u32,
        through: impl Fn(Square) -> bool,
        stop: impl Fn(Square) -> bool,
    ) -> Steps {
        let mut reached: HashMap<Square, (u32, Square)> = HashMap::new();
        // Straight steps first, so that a way does not zigzag for nothing.
        let mut open = BinaryHeap::from([std::cmp::Reverse((0, 0, start))]);
        let mut turns: HashMap<Square, (u32, u32)> = HashMap::from([(start, (0, 0))]);
        while let Some(std::cmp::Reverse((far, bends, at))) = open.pop() {
            if turns.get(&at).is_some_and(|best| *best < (far, bends)) {
                continue;
            }
            for next in at.around() {
                let diagonal = next.x != at.x && next.y != at.y;
                let cost = (far + FEET, bends + u32::from(diagonal));
                if cost.0 > feet || !through(next) || !self.joined(at, next) {
                    continue;
                }
                if turns.get(&next).is_none_or(|best| cost < *best) {
                    turns.insert(next, cost);
                    reached.insert(next, (cost.0, at));
                    open.push(std::cmp::Reverse((cost.0, cost.1, next)));
                }
            }
        }
        reached.remove(&start);
        let ends = reached.keys().copied().filter(|s| stop(*s)).collect();
        Steps {
            start: Some(start),
            reached,
            ends,
        }
    }

    /// Whether a melee attack is stopped by neither a ledge nor a wall.
    pub fn within_arms(&self, from: Square, to: Square) -> bool {
        let (Some(a), Some(b)) = (self.floor(from), self.floor(to)) else {
            return false;
        };
        (a - b).abs() <= STEP && self.sight(from, to) != Sight::Blocked
    }

    /// What is in the way from the eyes of one creature to the middle of another.
    pub fn sight(&self, from: Square, to: Square) -> Sight {
        let (Some(a), Some(b)) = (self.floor(from), self.floor(to)) else {
            return Sight::Blocked;
        };
        let (a, b) = (a as f32 + EYES, b as f32 + MIDDLE);
        let (dx, dy) = ((to.x - from.x) as f32, (to.y - from.y) as f32);
        let count = (dx.abs().max(dy.abs()) * 16.0) as i32;
        let mut sight = Sight::Clear;
        for i in 1..count {
            let t = i as f32 / count as f32;
            let at = Square::new(
                (from.x as f32 + dx * t).round() as i32,
                (from.y as f32 + dy * t).round() as i32,
            );
            if at == from || at == to {
                continue;
            }
            let line = a + (b - a) * t;
            let Some(floor) = self.floor(at) else {
                return Sight::Blocked;
            };
            if line < floor as f32 {
                return Sight::Blocked;
            }
            match self.thing(at).map(|t| t.block) {
                Some(Block::High) => return Sight::Blocked,
                Some(Block::Low) if line < floor as f32 + LOW => sight = Sight::Cover,
                _ => {}
            }
        }
        sight
    }
}
