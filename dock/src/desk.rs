use solanum_common::sway::{Fallible, Node, Sway};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: i64,
    pub app: String,
    pub title: String,
    pub focused: bool,
    pub urgent: bool,
}

#[derive(Default)]
pub struct Desk {
    pub windows: Vec<Window>,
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
    Ok(Desk { windows })
}
