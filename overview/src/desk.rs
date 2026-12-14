use solanum_common::sway::{Fallible, Node, NodeType, Sway, ipc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Win {
    pub id: i64,
    pub app: String,
    pub title: String,
    pub area: Area,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub name: String,
    pub number: Option<i32>,
    pub output: String,
    pub screen: Area,
    pub focused: bool,
    pub windows: Vec<Win>,
}

#[derive(Default)]
pub struct Desk {
    pub spaces: Vec<Space>,
    pub hidden: Vec<Win>,
    pub output: Option<String>,
    pub focused: Option<i64>,
}

impl Desk {
    pub fn space_of(&self, id: i64) -> Option<&Space> {
        self.spaces
            .iter()
            .find(|space| space.windows.iter().any(|win| win.id == id))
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

fn named<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    if node.node_type == NodeType::Workspace && node.name.as_deref() == Some(name) {
        return Some(node);
    }
    children(node).find_map(|child| named(child, name))
}

fn win(node: &Node) -> Win {
    let class = node
        .window_properties
        .as_ref()
        .and_then(|properties| properties.class.clone());
    let app = node.app_id.clone().filter(|id| !id.is_empty()).or(class);
    Win {
        id: node.id,
        app: app.unwrap_or_default(),
        title: node
            .name
            .iter()
            .flat_map(|name| name.chars())
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect(),
        area: area(&node.rect),
    }
}

fn inside(tree: &Node, name: &str) -> Vec<Win> {
    let mut found = Vec::new();
    if let Some(node) = named(tree, name) {
        views(node, &mut found);
    }
    found.into_iter().map(win).collect()
}

pub fn read(sway: &mut Sway) -> Fallible<Desk> {
    let tree = sway.tree()?;
    let outputs = sway.outputs()?;
    let mut spaces: Vec<Space> = sway
        .workspaces()?
        .into_iter()
        .map(|workspace| Space {
            windows: inside(&tree, &workspace.name),
            screen: outputs
                .iter()
                .find(|output| output.name == workspace.output)
                .map(|output| area(&output.rect))
                .unwrap_or_default(),
            number: (workspace.num >= 0).then_some(workspace.num),
            name: workspace.name,
            output: workspace.output,
            focused: workspace.focused,
        })
        .collect();
    spaces.sort_by(|one, other| {
        (one.number.is_none(), one.number, &one.name).cmp(&(
            other.number.is_none(),
            other.number,
            &other.name,
        ))
    });
    let mut all = Vec::new();
    views(&tree, &mut all);
    Ok(Desk {
        spaces,
        hidden: inside(&tree, "__i3_scratch"),
        output: outputs
            .iter()
            .find(|output| output.focused)
            .map(|output| output.name.clone()),
        focused: all.iter().find(|node| node.focused).map(|node| node.id),
    })
}
