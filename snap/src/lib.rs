use solanum_common::sway::Rect;

const WIDEST: i32 = 64;

pub fn gap(workspace: Rect, screen: Rect) -> i32 {
    let sides = [
        workspace.x - screen.x,
        workspace.y - screen.y,
        screen.x + screen.width - workspace.x - workspace.width,
        screen.y + screen.height - workspace.y - workspace.height,
    ];
    let least = sides.into_iter().min().unwrap_or(0);
    least.clamp(0, WIDEST)
}
