use solanum_common::sway::{Fallible, Sway};

#[derive(Default)]
pub struct Desk {
    pub output: Option<String>,
}

pub fn read(sway: &mut Sway) -> Fallible<Desk> {
    let outputs = sway.outputs()?;
    Ok(Desk {
        output: outputs
            .iter()
            .find(|output| output.focused)
            .map(|output| output.name.clone()),
    })
}
