use solanum_common::pixels::{Edge, Layer, Screen, Surface};
use solanum_common::sway::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Strip(Edge),
}

impl Spot {
    pub fn surface(self) -> Surface {
        let surface = Surface::new(Layer::Overlay).exclusive(-1);
        match self {
            Spot::Strip(edge @ (Edge::Top | Edge::Bottom)) => {
                surface.edges(&[edge, Edge::Left, Edge::Right]).size(0, 1)
            }
            Spot::Strip(edge) => surface.edges(&[edge, Edge::Top, Edge::Bottom]).size(1, 0),
        }
    }

    pub fn origin(self, area: Rect) -> (i32, i32) {
        match self {
            Spot::Strip(Edge::Bottom) => (area.x, area.y + area.height - 1),
            Spot::Strip(Edge::Right) => (area.x + area.width - 1, area.y),
            Spot::Strip(_) => (area.x, area.y),
        }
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

pub fn outer(edge: Edge, screen: &Screen, screens: &[Screen], x: i32, y: i32) -> bool {
    !elsewhere(screen, screens, beyond(edge, screen.area, x, y))
}

pub fn strips(screen: &Screen, screens: &[Screen]) -> Vec<Spot> {
    let area = screen.area;
    let (right, bottom) = (area.x + area.width - 1, area.y + area.height - 1);
    Edge::ALL
        .into_iter()
        .filter(|&edge| {
            outer(edge, screen, screens, area.x, area.y)
                || outer(edge, screen, screens, right, bottom)
        })
        .map(Spot::Strip)
        .collect()
}

pub fn zone(edge: Edge) -> &'static str {
    match edge {
        Edge::Left => "left",
        Edge::Right => "right",
        Edge::Top => "full",
        Edge::Bottom => "bottom",
    }
}
