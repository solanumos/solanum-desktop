use std::collections::HashMap;

use solanum_common::sway::ipc::{self, NodeLayout};
use solanum_common::sway::{Fallible, Node, NodeType, Sway};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tile {
    Win(i64),
    Split { down: bool, parts: Vec<(f64, Tile)> },
}

impl Tile {
    pub fn lay(&self, room: Area, space: i32) -> Vec<(i64, Area)> {
        let (down, parts) = match self {
            Tile::Win(id) => return vec![(*id, room)],
            Tile::Split { down, parts } => (*down, parts),
        };
        let long = if down { room.height } else { room.width };
        let count = parts.len() as i32;
        let tight = long < 3 * space * count;
        let space = if tight { space / 2 } else { space };
        let free = f64::from((long - space * (count - 1)).max(count));
        let whole: f64 = parts.iter().map(|(share, _)| share).sum();
        let edge = |past: f64| (past / whole * free).round() as i32;
        let mut placed = Vec::new();
        let mut past = 0.0;
        for (at, (share, part)) in (0..).zip(parts) {
            let (start, end) = (edge(past), edge(past + share));
            past += share;
            let mut own = room;
            if down {
                own.y += start + space * at;
                own.height = end - start;
            } else {
                own.x += start + space * at;
                own.width = end - start;
            }
            placed.extend(part.lay(own, space));
        }
        placed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Win {
    pub id: i64,
    pub app: String,
    pub title: String,
    pub area: Area,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub name: String,
    pub number: Option<i32>,
    pub output: String,
    pub screen: Area,
    pub focused: bool,
    pub tiles: Option<Tile>,
    pub floats: Vec<(Area, Tile)>,
    pub windows: Vec<Win>,
}

#[derive(Default, PartialEq)]
pub struct Desk {
    pub spaces: Vec<Space>,
    pub hidden: Vec<Win>,
    pub screens: HashMap<String, Area>,
    pub output: Option<String>,
    pub focused: Option<i64>,
}

impl Desk {
    pub fn fresh(&self) -> i32 {
        let taken = |number: &i32| {
            self.spaces
                .iter()
                .any(|space| space.number == Some(*number))
        };
        (1..).find(|number| !taken(number)).unwrap_or(1)
    }

    pub fn empty(&self) -> bool {
        self.hidden.is_empty() && self.spaces.iter().all(|space| space.windows.is_empty())
    }

    pub fn space_of(&self, id: i64) -> Option<&Space> {
        self.spaces
            .iter()
            .find(|space| space.windows.iter().any(|win| win.id == id))
    }

    pub fn has(&self, id: i64) -> bool {
        self.space_of(id).is_some() || self.hidden.iter().any(|win| win.id == id)
    }

    pub fn screen(&self, output: Option<&str>) -> Area {
        let screen = output.and_then(|output| self.screens.get(output)).copied();
        let empty = |screen: &Area| screen.width < 1 || screen.height < 1;
        screen.filter(|screen| !empty(screen)).unwrap_or(Area {
            width: 1280,
            height: 720,
            ..Area::default()
        })
    }

    pub fn several(&self) -> bool {
        self.spaces
            .iter()
            .any(|space| space.output != self.spaces[0].output)
    }
}

fn area(rect: &ipc::Rect) -> Area {
    Area {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

fn children(node: &Node) -> impl Iterator<Item = &Node> {
    node.nodes.iter().chain(&node.floating_nodes)
}

fn views<'a>(node: &'a Node, found: &mut Vec<&'a Node>) {
    if node.pid.is_some() {
        found.push(node);
    }
    for child in children(node) {
        views(child, found);
    }
}

fn focused(node: &Node) -> Option<i64> {
    if node.pid.is_some() {
        return Some(node.id);
    }
    let first = node.focus.first()?;
    focused(children(node).find(|child| child.id == *first)?)
}

fn named<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    if node.node_type == NodeType::Workspace && node.name.as_deref() == Some(name) {
        return Some(node);
    }
    children(node).find_map(|child| named(child, name))
}

fn full(node: &Node) -> bool {
    node.fullscreen_mode.unwrap_or(0) != 0
}

fn tile(node: &Node) -> Option<Tile> {
    if node.pid.is_some() {
        return Some(Tile::Win(node.id));
    }
    let down = matches!(node.layout, NodeLayout::SplitV | NodeLayout::Stacked);
    let even = matches!(node.layout, NodeLayout::Tabbed | NodeLayout::Stacked);
    let long = |node: &Node| {
        if down {
            node.rect.height
        } else {
            node.rect.width
        }
    };
    let taken: i32 = node.nodes.iter().filter(|each| !full(each)).map(long).sum();
    let least = long(node) / (2 * node.nodes.len().max(1) as i32);
    let share = |each: &Node| match (even, full(each)) {
        (true, _) => 1.0,
        (_, true) => f64::from((long(node) - taken).max(least).max(1)),
        _ => f64::from(long(each).max(1)),
    };
    let mut parts: Vec<(f64, Tile)> = node
        .nodes
        .iter()
        .filter_map(|each| Some((share(each), tile(each)?)))
        .collect();
    match parts.len() {
        0 => None,
        1 => parts.pop().map(|(_, only)| only),
        _ => Some(Tile::Split { down, parts }),
    }
}

fn win(node: &Node) -> Win {
    let class = node
        .window_properties
        .as_ref()
        .and_then(|properties| properties.class.clone());
    let app = node.app_id.clone().filter(|id| !id.is_empty()).or(class);
    let app = app.unwrap_or_default();
    let title: String = node
        .name
        .iter()
        .flat_map(|name| name.chars())
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    Win {
        id: node.id,
        title,
        app,
        area: area(&node.rect),
    }
}

fn inside(node: Option<&Node>) -> Vec<Win> {
    let mut found = Vec::new();
    if let Some(node) = node {
        views(node, &mut found);
    }
    found.into_iter().map(win).collect()
}

fn float(node: &Node, screen: &ipc::Rect) -> Option<(Area, Tile)> {
    let tile = tile(node)?;
    if !full(node) {
        return Some((area(&node.rect), tile));
    }
    let screen = area(screen);
    let middle = Area {
        x: screen.x + screen.width / 5,
        y: screen.y + screen.height / 5,
        width: screen.width * 3 / 5,
        height: screen.height * 3 / 5,
    };
    Some((middle, tile))
}

fn laid(node: Option<&Node>, tiles: Option<&Tile>, floats: &[(Area, Tile)]) -> Vec<Win> {
    let mut windows = inside(node);
    let tiled = node.zip(tiles);
    let tiled = tiled.map(|(node, tiles)| tiles.lay(area(&node.rect), 0));
    let floating = floats.iter().flat_map(|(area, tile)| tile.lay(*area, 0));
    for (id, area) in tiled.into_iter().flatten().chain(floating) {
        if let Some(win) = windows.iter_mut().find(|win| win.id == id) {
            win.area = area;
        }
    }
    windows
}

pub fn read(sway: &mut Sway) -> Fallible<Desk> {
    let tree = sway.tree()?;
    let outputs = sway.outputs()?;
    let screens: HashMap<String, Area> = outputs
        .iter()
        .map(|output| (output.name.clone(), area(&output.rect)))
        .collect();
    let mut spaces: Vec<Space> = sway
        .workspaces()?
        .into_iter()
        .map(|workspace| {
            let node = named(&tree, &workspace.name);
            let tiles = node.and_then(tile);
            let floats = node.map(|node| {
                let each = node.floating_nodes.iter();
                each.filter_map(|each| float(each, &node.rect)).collect()
            });
            let floats: Vec<(Area, Tile)> = floats.unwrap_or_default();
            Space {
                windows: laid(node, tiles.as_ref(), &floats),
                tiles,
                floats,
                screen: screens.get(&workspace.output).copied().unwrap_or_default(),
                number: (workspace.num >= 0).then_some(workspace.num),
                name: workspace.name,
                output: workspace.output,
                focused: workspace.focused,
            }
        })
        .collect();
    spaces.sort_by(|one, other| {
        (one.number.is_none(), one.number, &one.name).cmp(&(
            other.number.is_none(),
            other.number,
            &other.name,
        ))
    });
    Ok(Desk {
        spaces,
        hidden: inside(named(&tree, "__i3_scratch")),
        screens,
        output: outputs
            .iter()
            .find(|output| output.focused)
            .map(|output| output.name.clone()),
        focused: focused(&tree),
    })
}
