mod settings;
mod spots;

use std::collections::HashMap;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use solanum_common::log;
use solanum_common::pixels::{self, Act, Canvas, Input, Place, Program, Screen, Sender, Surface};
use solanum_common::sway::ipc::{WindowChange, WorkspaceChange};
use solanum_common::sway::{self, Event, EventType, Fallible, GAP, Node, NodeType, Rect, Sway};

use settings::Settings;
use spots::Spot;

fn frame(node: &Node) -> Rect {
    let rect = Rect::from(node.rect);
    let title = node.deco_rect.height;
    Rect {
        y: rect.y - title,
        height: rect.height + title,
        ..rect
    }
}

fn children(node: &Node) -> impl Iterator<Item = &Node> {
    node.nodes.iter().chain(&node.floating_nodes)
}

fn focused(node: &Node) -> Option<&Node> {
    if node.focused {
        return Some(node);
    }
    children(node).find_map(focused)
}

fn floating(node: &Node, found: &mut HashMap<i64, Rect>) {
    if node.node_type == NodeType::FloatingCon {
        found.insert(node.id, frame(node));
    }
    for child in children(node) {
        floating(child, found);
    }
}

#[derive(Default)]
struct Inbox {
    events: Vec<Event>,
    gone: bool,
    ping: Option<Sender<()>>,
}

fn inbox(inbox: &Mutex<Inbox>) -> MutexGuard<'_, Inbox> {
    inbox.lock().unwrap_or_else(PoisonError::into_inner)
}

fn listen(sway: &Sway, shared: &Arc<Mutex<Inbox>>) -> Fallible<()> {
    let kinds = [
        EventType::Window,
        EventType::Workspace,
        EventType::Output,
        EventType::Binding,
    ];
    let events = sway.events(&kinds)?;
    let shared = Arc::clone(shared);
    thread::Builder::new()
        .name(String::from("edges-events"))
        .spawn(move || {
            for event in events {
                let mut held = inbox(&shared);
                held.events.push(event);
                if let Some(ping) = &held.ping {
                    ping.send(());
                }
            }
            let mut held = inbox(&shared);
            held.gone = true;
            if let Some(ping) = &held.ping {
                ping.send(());
            }
        })?;
    Ok(())
}

struct Edges {
    sway: Sway,
    settings: Settings,
    inbox: Arc<Mutex<Inbox>>,
    gone: bool,
    screens: Vec<Screen>,
    spots: HashMap<String, Vec<Spot>>,
    seen: HashMap<i64, Rect>,
}

impl Edges {
    fn new() -> Fallible<Edges> {
        let sway = Sway::connect()?;
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        listen(&sway, &inbox)?;
        let mut edges = Edges {
            sway,
            settings: Settings::load(),
            inbox,
            gone: false,
            screens: Vec::new(),
            spots: HashMap::new(),
            seen: HashMap::new(),
        };
        edges.look()?;
        Ok(edges)
    }

    fn refresh(&mut self) -> Fallible<()> {
        let events = {
            let mut held = inbox(&self.inbox);
            self.gone = held.gone;
            std::mem::take(&mut held.events)
        };
        let relevant = events.iter().any(|event| match event {
            Event::Window(event) => matches!(
                event.change,
                WindowChange::New
                    | WindowChange::Close
                    | WindowChange::Focus
                    | WindowChange::Floating
                    | WindowChange::FullscreenMode
            ),
            Event::Workspace(event) => {
                matches!(
                    event.change,
                    WorkspaceChange::Move | WorkspaceChange::Reload
                )
            }
            Event::Output(_) | Event::Binding(_) => true,
            _ => false,
        });
        if relevant { self.look() } else { Ok(()) }
    }

    fn wake(&mut self) -> Act {
        match self.refresh() {
            _ if self.gone => Act::QUIT,
            Ok(()) => Act::NONE,
            Err(error) => {
                log::warn(format_args!("Sway's tree can't be read: {error}"));
                Act::NONE
            }
        }
    }

    fn look(&mut self) -> Fallible<()> {
        let tree = self.sway.tree()?;
        self.seen.clear();
        floating(&tree, &mut self.seen);
        Ok(())
    }

    fn dropped(&self, window: &Node, x: i32, y: i32) -> bool {
        let now = frame(window);
        window.node_type == NodeType::FloatingCon
            && window.fullscreen_mode.unwrap_or(0) == 0
            && now.contains(x, y)
            && self.seen.get(&window.id).is_some_and(|was| {
                (was.width, was.height) == (now.width, now.height)
                    && (was.x, was.y) != (now.x, now.y)
            })
    }

    fn snap(&mut self, id: i64, zone: &str, output: &str) -> Fallible<()> {
        let workspaces = self.sway.workspaces()?;
        let Some(workspace) = workspaces
            .iter()
            .find(|workspace| workspace.visible && workspace.output == output)
        else {
            return Ok(());
        };
        let Some(area) = sway::zone(zone, Rect::from(workspace.rect), GAP) else {
            return Ok(());
        };
        self.sway.run(&format!(
            "[con_id={id}] resize set width {} px height {} px, move absolute position {} px {} px",
            area.width, area.height, area.x, area.y
        ))
    }

    fn entered(&mut self, place: &Place, x: f64, y: f64) -> Fallible<()> {
        let Some(screen) = self
            .screens
            .iter()
            .find(|screen| screen.name == place.screen)
        else {
            return Ok(());
        };
        let Some(&spot) = self
            .spots
            .get(&screen.name)
            .and_then(|spots| spots.get(place.index))
        else {
            return Ok(());
        };
        let (left, top) = spot.origin(screen.area);
        let (x, y) = (left + x.floor() as i32, top + y.floor() as i32);
        let Spot::Strip(edge) = spot;
        let outer = spots::outer(edge, screen, &self.screens, x, y);
        let zone = spots::zone(edge, screen.area, x, y, self.settings.top);
        let output = screen.name.clone();
        let tree = self.sway.tree()?;
        let window = focused(&tree).filter(|window| outer && self.dropped(window, x, y));
        if let Some(window) = window {
            self.snap(window.id, zone, &output)?;
        }
        self.look()
    }
}

impl Program for Edges {
    type Message = ();

    fn draw(&mut self, _place: &Place, canvas: &mut Canvas<'_>) {
        canvas.clear();
    }

    fn start(&mut self, sender: Sender<()>) -> Act {
        inbox(&self.inbox).ping = Some(sender);
        self.wake()
    }

    fn surfaces(&mut self, screen: &Screen, screens: &[Screen]) -> Vec<Surface> {
        self.screens = screens.to_vec();
        let spots = spots::strips(screen, screens);
        let surfaces = spots.iter().map(|spot| spot.surface()).collect();
        self.spots.insert(screen.name.clone(), spots);
        surfaces
    }

    fn input(&mut self, input: &Input) -> Act {
        if let Input::Enter { place, x, y } = input {
            if let Err(error) = self.entered(place, *x, *y) {
                log::warn(format_args!("an edge can't be read: {error}"));
            }
        }
        Act::NONE
    }

    fn message(&mut self, (): ()) -> Act {
        self.wake()
    }
}

fn main() -> ExitCode {
    log::start("edges");
    let edges = match Edges::new() {
        Ok(edges) => edges,
        Err(error) => {
            log::error(format_args!("Sway can't be reached: {error}"));
            return ExitCode::FAILURE;
        }
    };
    match pixels::layers("solanum-edges", edges) {
        Ok(()) => log::error("Sway's events stopped"),
        Err(error) => log::error(format_args!("the edges can't be shown: {error}")),
    }
    ExitCode::FAILURE
}
