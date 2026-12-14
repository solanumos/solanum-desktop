use std::collections::HashMap;

use solanum_common::sway::{Fallible, Node, NodeType, Sway};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: i64,
    pub app: String,
    pub title: String,
    pub focused: bool,
    pub urgent: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    pub empty: bool,
    pub full: bool,
}

#[derive(Default)]
pub struct Desk {
    pub windows: Vec<Window>,
    pub screens: HashMap<String, Screen>,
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

fn named<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    if node.node_type == NodeType::Workspace && node.name.as_deref() == Some(name) {
        return Some(node);
    }
    children(node).find_map(|child| named(child, name))
}

fn app(node: &Node) -> String {
    let class = node
        .window_properties
        .as_ref()
        .and_then(|properties| properties.class.clone());
    node.app_id
        .clone()
        .filter(|id| !id.is_empty())
        .or(class)
        .unwrap_or_default()
}

pub fn read(sway: &mut Sway) -> Fallible<Desk> {
    let tree = sway.tree()?;
    let mut all = Vec::new();
    views(&tree, &mut all);
    let windows = all
        .iter()
        .map(|node| Window {
            id: node.id,
            app: app(node),
            title: node.name.clone().unwrap_or_default(),
            focused: node.focused,
            urgent: node.urgent,
        })
        .collect();
    let everywhere = all.iter().any(|node| node.fullscreen_mode == Some(2));
    let mut screens = HashMap::new();
    for workspace in sway.workspaces()? {
        if !workspace.visible {
            continue;
        }
        let mut inside = Vec::new();
        if let Some(node) = named(&tree, &workspace.name) {
            views(node, &mut inside);
        }
        let full = everywhere || inside.iter().any(|node| node.fullscreen_mode == Some(1));
        let screen = Screen {
            empty: inside.is_empty(),
            full,
        };
        screens.insert(workspace.output, screen);
    }
    Ok(Desk { windows, screens })
}
