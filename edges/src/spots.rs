use solanum_common::pixels::{Edge, Layer, Screen, Surface};
use solanum_common::sway::Rect;

const SQUARE: i32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    fn right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }

    fn bottom(self) -> bool {
        matches!(self, Corner::BottomLeft | Corner::BottomRight)
    }

    pub fn zone(self) -> &'static str {
        match self {
            Corner::TopLeft => "top-left",
            Corner::TopRight => "top-right",
            Corner::BottomLeft => "bottom-left",
            Corner::BottomRight => "bottom-right",
        }
    }

    pub fn origin(self, area: Rect) -> (i32, i32) {
        let x = if self.right() {
            area.x + area.width - SQUARE
        } else {
            area.x
        };
        let y = if self.bottom() {
            area.y + area.height - SQUARE
        } else {
            area.y
        };
        (x, y)
    }

    pub fn holds(self, area: Rect, x: i32, y: i32) -> bool {
        let (left, top) = self.origin(area);
        (left..left + SQUARE).contains(&x) && (top..top + SQUARE).contains(&y)
    }

    fn edges(self) -> [Edge; 2] {
        let down = if self.bottom() {
            Edge::Bottom
        } else {
            Edge::Top
        };
        let side = if self.right() {
            Edge::Right
        } else {
            Edge::Left
        };
        [down, side]
    }

    fn outer(self, screen: &Screen, screens: &[Screen]) -> bool {
        let area = screen.area;
        let (x, past_x) = match self.right() {
            true => (area.x + area.width - 1, area.x + area.width),
            false => (area.x, area.x - 1),
        };
        let (y, past_y) = match self.bottom() {
            true => (area.y + area.height - 1, area.y + area.height),
            false => (area.y, area.y - 1),
        };
        [(past_x, y), (x, past_y), (past_x, past_y)]
            .into_iter()
            .all(|point| !elsewhere(screen, screens, point))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Whole,
    First(i32),
    Last(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Strip(Edge, Part),
    Corner(Corner),
}

impl Spot {
    pub fn surface(self) -> Surface {
        let surface = Surface::new(Layer::Overlay).exclusive(-1);
        match self {
            Spot::Strip(edge, part) => {
                let (first, last) = match flat(edge) {
                    true => (Edge::Left, Edge::Right),
                    false => (Edge::Top, Edge::Bottom),
                };
                let (surface, length) = match part {
                    Part::Whole => (surface.edges(&[edge, first, last]), 0),
                    Part::First(length) => (surface.edges(&[edge, first]), length as u32),
                    Part::Last(length) => (surface.edges(&[edge, last]), length as u32),
                };
                match flat(edge) {
                    true => surface.size(length, 1),
                    false => surface.size(1, length),
                }
            }
            Spot::Corner(corner) => surface
                .edges(&corner.edges())
                .size(SQUARE as u32, SQUARE as u32),
        }
    }

    pub fn origin(self, area: Rect) -> (i32, i32) {
        let (edge, part) = match self {
            Spot::Strip(edge, part) => (edge, part),
            Spot::Corner(corner) => return corner.origin(area),
        };
        let skipped = match part {
            Part::Last(length) => long(edge, area) - length,
            Part::Whole | Part::First(_) => 0,
        };
        match edge {
            Edge::Top => (area.x + skipped, area.y),
            Edge::Bottom => (area.x + skipped, area.y + area.height - 1),
            Edge::Left => (area.x, area.y + skipped),
            Edge::Right => (area.x + area.width - 1, area.y + skipped),
        }
    }

    pub fn edges(self) -> Vec<Edge> {
        match self {
            Spot::Strip(edge, _) => vec![edge],
            Spot::Corner(corner) => corner.edges().to_vec(),
        }
    }
}

fn flat(edge: Edge) -> bool {
    matches!(edge, Edge::Top | Edge::Bottom)
}

fn long(edge: Edge, area: Rect) -> i32 {
    if flat(edge) { area.width } else { area.height }
}

pub fn past(edge: Edge, frame: Rect, area: Rect) -> i32 {
    match edge {
        Edge::Top => area.y - frame.y,
        Edge::Bottom => frame.y + frame.height - area.y - area.height,
        Edge::Left => area.x - frame.x,
        Edge::Right => frame.x + frame.width - area.x - area.width,
    }
}

pub fn far(edge: Edge, frame: Rect) -> i32 {
    match edge {
        Edge::Top => frame.y + frame.height,
        Edge::Bottom => frame.y,
        Edge::Left => frame.x + frame.width,
        Edge::Right => frame.x,
    }
}

fn elsewhere(screen: &Screen, screens: &[Screen], (x, y): (i32, i32)) -> bool {
    screens
        .iter()
        .any(|other| other.name != screen.name && other.area.contains(x, y))
}

fn beyond(edge: Edge, area: Rect, x: i32, y: i32) -> (i32, i32) {
    match edge {
        Edge::Top => (x, area.y - 1),
        Edge::Bottom => (x, area.y + area.height),
        Edge::Left => (area.x - 1, y),
        Edge::Right => (area.x + area.width, y),
    }
}

fn parts(edge: Edge, screen: &Screen, screens: &[Screen]) -> Vec<Part> {
    let area = screen.area;
    let length = long(edge, area);
    let outer = |at: &i32| {
        let point = beyond(edge, area, area.x + at, area.y + at);
        !elsewhere(screen, screens, point)
    };
    let first = (0..length).take_while(outer).count() as i32;
    if first == length {
        return vec![Part::Whole];
    }
    let last = (0..length).rev().take_while(outer).count() as i32;
    [(first, Part::First(first)), (last, Part::Last(last))]
        .into_iter()
        .filter_map(|(length, part)| (length > 0).then_some(part))
        .collect()
}

pub fn strips(screen: &Screen, screens: &[Screen]) -> Vec<Spot> {
    let parts = |edge| {
        let parts = parts(edge, screen, screens);
        parts.into_iter().map(move |part| Spot::Strip(edge, part))
    };
    Edge::ALL.into_iter().flat_map(parts).collect()
}

pub fn corners(screen: &Screen, screens: &[Screen], armed: impl Fn(Corner) -> bool) -> Vec<Spot> {
    Corner::ALL
        .into_iter()
        .filter(|&corner| armed(corner) && corner.outer(screen, screens))
        .map(Spot::Corner)
        .collect()
}

pub fn zone(edge: Edge, area: Rect, x: i32, y: i32, top: &'static str) -> &'static str {
    let near = |from: i32, length: i32| i64::from(from) * 4 < i64::from(length);
    let (left, right) = (x - area.x, area.x + area.width - x);
    let (up, down) = (y - area.y, area.y + area.height - y);
    match edge {
        Edge::Left if near(up, area.height) => "top-left",
        Edge::Left if near(down, area.height) => "bottom-left",
        Edge::Left => "left",
        Edge::Right if near(up, area.height) => "top-right",
        Edge::Right if near(down, area.height) => "bottom-right",
        Edge::Right => "right",
        Edge::Top if near(left, area.width) => "top-left",
        Edge::Top if near(right, area.width) => "top-right",
        Edge::Top => top,
        Edge::Bottom if near(left, area.width) => "bottom-left",
        Edge::Bottom if near(right, area.width) => "bottom-right",
        Edge::Bottom => "bottom",
    }
}
