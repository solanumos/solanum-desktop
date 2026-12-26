use std::process::ExitCode;

use solanum_common::sway::{self, Fallible, Node, NodeType, Rect, Sway, ZONES, Zone};
use solanum_common::words::t;
use solanum_common::{log, run};

const PICK: &str = "/usr/lib/solanum/pick";

fn usage() -> ExitCode {
    let names: Vec<&str> = ZONES.iter().map(|zone| zone.name).collect();
    eprintln!("usage: solanum-snap menu|{} [WINDOW]", names.join("|"));
    ExitCode::FAILURE
}

fn found<'a>(node: &'a Node, home: Option<&'a str>, id: Option<i64>) -> Option<(i64, &'a str)> {
    let wanted = id.map_or(node.focused, |id| node.id == id);
    if wanted && node.pid.is_some() {
        return Some((node.id, home?));
    }
    let home = match node.node_type {
        NodeType::Workspace => node.name.as_deref(),
        _ => home,
    };
    let mut children = node.nodes.iter().chain(&node.floating_nodes);
    children.find_map(|child| found(child, home, id))
}

fn snap(zone: &str, id: Option<i64>) -> Fallible<()> {
    let mut sway = Sway::connect()?;
    let tree = sway.tree()?;
    let Some((id, home)) = found(&tree, None, id) else {
        return Ok(());
    };
    let workspaces = sway.workspaces()?;
    let Some(workspace) = workspaces.iter().find(|each| each.name == home) else {
        return Ok(());
    };
    let outputs = sway.outputs()?;
    let Some(screen) = outputs.iter().find(|each| each.name == workspace.output) else {
        return Ok(());
    };
    let room = Rect::from(workspace.rect);
    let gap = solanum_snap::gap(room, Rect::from(screen.rect));
    let Some(area) = sway::zone(zone, room, gap) else {
        return Ok(());
    };
    let home = home.replace('"', r#""'"'""#);
    sway.run(&format!(
        "[con_id={id}] fullscreen disable, floating enable, resize set width {} px height {} px, move absolute position {} px {} px, move --no-auto-back-and-forth container to workspace \"{home}\"",
        area.width, area.height, area.x, area.y
    ))
}

fn pick() -> Option<&'static Zone> {
    let labels: Vec<String> = ZONES.iter().map(|zone| t(zone.label, &[])).collect();
    let mut list = labels.join("\n");
    list.push('\n');
    let picked = match run::Limit::secs(600)
        .feed(list)
        .capture(PICK, &[t("place the window", &[])])
    {
        Ok(picked) if picked.ok() => picked.text(),
        Ok(_) => return None,
        Err(error) => {
            log::error(format_args!("{PICK} can't start: {error}"));
            return None;
        }
    };
    let picked = picked.strip_suffix('\n').unwrap_or(&picked);
    let at = labels.iter().position(|label| label == picked)?;
    ZONES.get(at)
}

fn main() -> ExitCode {
    log::start("snap");
    let mut args = std::env::args().skip(1);
    let (Some(wanted), id, None) = (args.next(), args.next(), args.next()) else {
        return usage();
    };
    let Ok(id) = id.map(|id| id.parse()).transpose() else {
        return usage();
    };
    let zone = if wanted == "menu" {
        match pick() {
            Some(zone) => zone,
            None => return ExitCode::SUCCESS,
        }
    } else {
        match ZONES.iter().find(|zone| zone.name == wanted) {
            Some(zone) => zone,
            None => return usage(),
        }
    };
    match snap(zone.name, id) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(format_args!("{} can't be snapped: {error}", zone.name));
            ExitCode::FAILURE
        }
    }
}
