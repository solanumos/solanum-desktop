use std::process::ExitCode;

use solanum_common::sway::{self, Fallible, GAP, Node, Rect, Sway, ZONES, Zone};
use solanum_common::words::t;
use solanum_common::{log, run};

const PICK: &str = "/usr/lib/solanum/pick";

fn usage() -> ExitCode {
    let names: Vec<&str> = ZONES.iter().map(|zone| zone.name).collect();
    eprintln!("usage: solanum-snap menu|{}", names.join("|"));
    ExitCode::FAILURE
}

fn focused(node: &Node) -> Option<&Node> {
    if node.focused && node.pid.is_some() {
        return Some(node);
    }
    node.nodes
        .iter()
        .chain(&node.floating_nodes)
        .find_map(focused)
}

fn snap(zone: &str) -> Fallible<()> {
    let mut sway = Sway::connect()?;
    let tree = sway.tree()?;
    let Some(window) = focused(&tree) else {
        return Ok(());
    };
    let id = window.id;
    let workspaces = sway.workspaces()?;
    let Some(workspace) = workspaces.iter().find(|workspace| workspace.focused) else {
        return Ok(());
    };
    let Some(area) = sway::zone(zone, Rect::from(workspace.rect), GAP) else {
        return Ok(());
    };
    sway.run(&format!(
        "[con_id={id}] fullscreen disable, floating enable, resize set width {} px height {} px, move absolute position {} px {} px",
        area.width, area.height, area.x, area.y
    ))
}

fn pick() -> Option<&'static Zone> {
    let labels: Vec<String> = ZONES.iter().map(|zone| t(zone.label, &[])).collect();
    let mut list = labels.join("\n");
    list.push('\n');
    let picked = match run::Limit::secs(600)
        .feed(list)
        .capture(PICK, &[t("layouts", &[])])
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
    let (Some(wanted), None) = (args.next(), args.next()) else {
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
    match snap(zone.name) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error(format_args!("{} can't be snapped: {error}", zone.name));
            ExitCode::FAILURE
        }
    }
}
