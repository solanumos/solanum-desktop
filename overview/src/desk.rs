use solanum_common::sway::{Fallible, Sway, ipc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub name: String,
    pub number: Option<i32>,
    pub output: String,
    pub screen: Area,
    pub focused: bool,
}

#[derive(Default)]
pub struct Desk {
    pub spaces: Vec<Space>,
    pub output: Option<String>,
}

impl Desk {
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

pub fn read(sway: &mut Sway) -> Fallible<Desk> {
    let outputs = sway.outputs()?;
    let mut spaces: Vec<Space> = sway
        .workspaces()?
        .into_iter()
        .map(|workspace| Space {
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
    Ok(Desk {
        spaces,
        output: outputs
            .iter()
            .find(|output| output.focused)
            .map(|output| output.name.clone()),
    })
}
