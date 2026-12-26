mod settings;
mod spots;

use std::cell::RefCell;
use std::collections::HashMap;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use solanum_common::pixels::{
    self, Act, Canvas, Edge, Input, Place, Program, Screen, Sender, Surface,
};
use solanum_common::sway::ipc::{WindowChange, WorkspaceChange};
use solanum_common::sway::{
    self, Event, EventType, Fallible, Node, NodeType, Rect, Sway, Workspace,
};
use solanum_common::{log, run};

use settings::{Action, Settings};
use spots::{Corner, Spot};

const SETTLE: Duration = Duration::from_millis(100);
const BACK: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(8);
const FRESH: Duration = Duration::from_millis(100);
const LONGEST_REST: Duration = Duration::from_secs(32);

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

fn first(node: &Node) -> Option<&Node> {
    let id = node.focus.first()?;
    children(node).find(|child| child.id == *id)
}

fn floating(node: &Node, found: &mut HashMap<i64, Rect>) {
    if node.node_type == NodeType::FloatingCon {
        found.insert(node.id, frame(node));
    }
    for child in children(node) {
        floating(child, found);
    }
}

fn full(node: &Node, mode: u8) -> bool {
    children(node).any(|child| child.fullscreen_mode == Some(mode) || full(child, mode))
}

fn named<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    if node.node_type == NodeType::Workspace && node.name.as_deref() == Some(name) {
        return Some(node);
    }
    children(node).find_map(|child| named(child, name))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct View {
    floating: bool,
    full: Vec<String>,
}

fn view(tree: &Node, workspaces: &[Workspace]) -> View {
    let floating = focused(tree).is_some_and(|window| {
        window.node_type == NodeType::FloatingCon && window.fullscreen_mode.unwrap_or(0) == 0
    });
    let everywhere = full(tree, 2);
    let mut covered: Vec<String> = workspaces
        .iter()
        .filter(|workspace| workspace.visible)
        .filter(|workspace| {
            everywhere || named(tree, &workspace.name).is_some_and(|node| full(node, 1))
        })
        .map(|workspace| workspace.output.clone())
        .collect();
    covered.sort();
    View {
        floating,
        full: covered,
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

struct Wait {
    until: Option<Instant>,
    pause: Duration,
    rest: Duration,
}

struct Edges {
    sway: Sway,
    settings: Settings,
    inbox: Arc<Mutex<Inbox>>,
    gone: bool,
    view: View,
    screens: Vec<Screen>,
    spots: HashMap<String, Vec<Spot>>,
    seen: HashMap<i64, Rect>,
    resting: Option<(String, Corner)>,
    dwell: Option<(Instant, String, Corner)>,
    settle: Option<Instant>,
    waits: HashMap<(String, Edge), Wait>,
    drawn: Option<Instant>,
    back: HashMap<String, String>,
    count: usize,
    connected: usize,
}

fn lid(verb: &str) {
    if let Err(error) = run::detach("solanum-lid", &[verb]) {
        log::warn(format_args!("solanum-lid can't run: {error}"));
    }
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', r#""'"'""#))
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
            view: View::default(),
            screens: Vec::new(),
            spots: HashMap::new(),
            seen: HashMap::new(),
            resting: None,
            dwell: None,
            settle: None,
            waits: HashMap::new(),
            drawn: None,
            back: HashMap::new(),
            count: 0,
            connected: 0,
        };
        let tree = edges.sway.tree()?;
        edges.count = tree.nodes.len();
        edges.connected = edges.sway.outputs().map_or(0, |screens| screens.len());
        edges.remember(&tree);
        edges.view = view(&tree, &edges.sway.workspaces()?);
        Ok(edges)
    }

    fn refresh(&mut self) -> Fallible<bool> {
        let events = {
            let mut held = inbox(&self.inbox);
            self.gone = held.gone;
            std::mem::take(&mut held.events)
        };
        let relevant = events.iter().any(|event| match event {
            Event::Window(event) => !matches!(
                event.change,
                WindowChange::Title | WindowChange::Mark | WindowChange::Urgent
            ),
            Event::Workspace(_) => true,
            _ => false,
        });
        let placed = events.iter().any(|event| match event {
            Event::Window(event) => matches!(
                event.change,
                WindowChange::New
                    | WindowChange::Close
                    | WindowChange::Focus
                    | WindowChange::Floating
                    | WindowChange::FullscreenMode
                    | WindowChange::Move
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
        if !relevant && !placed {
            return Ok(false);
        }
        if events.iter().any(|event| matches!(event, Event::Output(_))) {
            lid(if self.unlit() { "dark" } else { "screens" });
        }
        let tree = self.sway.tree()?;
        self.keys_back(&tree)?;
        if placed {
            self.remember(&tree);
        }
        if !relevant {
            return Ok(false);
        }
        let now = view(&tree, &self.sway.workspaces()?);
        let back = self.waits.drain().any(|(_, wait)| wait.until.is_some());
        let changed = now != self.view;
        self.view = now;
        Ok(changed || back)
    }

    fn wake(&mut self, restart: bool) -> Act {
        match self.refresh() {
            _ if self.gone => Act::QUIT,
            Ok(true) if restart => Act::QUIT,
            Ok(_) => Act::NONE,
            Err(error) => {
                log::warn(format_args!("Sway's tree can't be read: {error}"));
                Act::NONE
            }
        }
    }

    fn unlit(&mut self) -> bool {
        let Ok(screens) = self.sway.outputs() else {
            return false;
        };
        let fewer = screens.len() < std::mem::replace(&mut self.connected, screens.len());
        fewer && !screens.iter().any(|screen| screen.active)
    }

    fn keys_back(&mut self, tree: &Node) -> Fallible<()> {
        let screens = tree.nodes.len();
        let fewer = screens < std::mem::replace(&mut self.count, screens);
        let Some(screen) = first(tree).filter(|_| fewer && focused(tree).is_none()) else {
            return Ok(());
        };
        let mut last = screen;
        while let Some(next) = first(last) {
            last = next;
        }
        self.sway.run(&match &screen.name {
            Some(name) if last.pid.is_none() => format!("focus output {}", quote(name)),
            _ => format!("[con_id={}] focus", last.id),
        })
    }

    fn remember(&mut self, tree: &Node) {
        self.seen.clear();
        floating(tree, &mut self.seen);
    }

    fn dropped(&self, window: &Node, spot: Spot, area: Rect, x: i32, y: i32) -> bool {
        let now = frame(window);
        let reach = window.current_border_width.max(1);
        window.node_type == NodeType::FloatingCon
            && window.fullscreen_mode.unwrap_or(0) == 0
            && now.contains(x, y)
            && self.seen.get(&window.id).is_some_and(|&was| {
                (was.x, was.y) != (now.x, now.y)
                    && ((was.width, was.height) == (now.width, now.height)
                        || spot.edges().into_iter().any(|edge| {
                            spots::past(edge, now, area) >= reach
                                && spots::far(edge, now) != spots::far(edge, was)
                        }))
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
        let outputs = self.sway.outputs()?;
        let Some(screen) = outputs.iter().find(|each| each.name == output) else {
            return Ok(());
        };
        let room = Rect::from(workspace.rect);
        let gap = solanum_snap::gap(room, Rect::from(screen.rect));
        let Some(area) = sway::zone(zone, room, gap) else {
            return Ok(());
        };
        self.sway.run(&format!(
            "[con_id={id}] resize set width {} px height {} px, move absolute position {} px {} px",
            area.width, area.height, area.x, area.y
        ))
    }

    fn arrive(&mut self, corner: Option<(String, Corner)>, dropped: bool) {
        self.settle = None;
        if corner.is_some() && corner == self.resting {
            return;
        }
        self.resting = None;
        self.dwell = None;
        match corner {
            Some(corner) if dropped => self.resting = Some(corner),
            Some((screen, corner)) => {
                self.dwell = Some((Instant::now() + self.settings.wait, screen, corner));
            }
            None => {}
        }
    }

    fn left(&mut self) {
        self.dwell = None;
        if self.resting.is_some() {
            self.settle = Some(Instant::now() + SETTLE);
        }
    }

    fn tick(&mut self) -> Act {
        let now = Instant::now();
        if self.settle.take_if(|at| *at <= now).is_some() {
            self.resting = None;
        }
        if let Some((_, screen, corner)) = self.dwell.take_if(|(at, ..)| *at <= now) {
            if let Err(error) = self.fire(&screen, corner) {
                log::warn(format_args!("a hot corner can't run: {error}"));
            }
            self.resting = Some((screen, corner));
        }
        let waits = self.waits.values_mut();
        let back = waits.filter_map(|wait| wait.until.take_if(|at| *at <= now));
        if back.count() > 0 {
            return Act::QUIT;
        }
        Act::NONE
    }

    fn give_way(&mut self, screen: String, edge: Edge) -> Act {
        let resting = self.drawn.is_some_and(|at| at.elapsed() < FRESH);
        let wait = self.waits.entry((screen, edge)).or_insert(Wait {
            until: None,
            pause: BACK,
            rest: BACK,
        });
        if resting {
            wait.rest = (wait.rest * 2).min(LONGEST_REST);
        } else {
            wait.rest = wait.pause;
            wait.pause = (wait.pause * 2).min(LONGEST);
        }
        wait.until = Some(Instant::now() + wait.rest);
        Act::QUIT
    }

    fn away(&self, screen: &str, spot: &Spot) -> bool {
        self.waits.iter().any(|((name, edge), wait)| {
            name == screen
                && matches!(spot, Spot::Strip(met, _) if met == edge)
                && wait.until.is_some()
        })
    }

    fn timed(&self, act: Act) -> Act {
        let next = [self.dwell.as_ref().map(|(at, ..)| *at), self.settle]
            .into_iter()
            .chain(self.waits.values().map(|wait| wait.until))
            .flatten()
            .min();
        match next {
            Some(at) => act.after(at.saturating_duration_since(Instant::now())),
            None => act,
        }
    }

    fn fire(&mut self, screen: &str, corner: Corner) -> Fallible<()> {
        let Some(action) = self.settings.action(corner) else {
            return Ok(());
        };
        let now = view(&self.sway.tree()?, &self.sway.workspaces()?);
        if !self.settings.full_screen && now.full.iter().any(|name| name == screen) {
            return Ok(());
        }
        let (program, args): (&str, &[&str]) = match action {
            Action::Desktop => return self.desktop(screen, corner),
            Action::Launcher => ("solanum-launcher", &["apps"]),
            Action::Lock => ("solanum-lock", &[]),
            Action::Notifications => ("/usr/lib/solanum/bar/notifications", &["pick"]),
            Action::Overview => ("solanum-overview", &[]),
        };
        Ok(run::detach(program, args)?)
    }

    fn desktop(&mut self, output: &str, corner: Corner) -> Fallible<()> {
        let tree = self.sway.tree()?;
        let workspaces = self.sway.workspaces()?;
        let Some(here) = workspaces
            .iter()
            .find(|workspace| workspace.visible && workspace.output == output)
        else {
            return Ok(());
        };
        let empty =
            named(&tree, &here.name).is_none_or(|node| children(node).all(|window| window.sticky));
        let workspace = if empty {
            let back = self.back.remove(output);
            let back = workspaces
                .iter()
                .find(|each| Some(&each.name) == back.as_ref());
            match back {
                Some(back) if back.num >= 0 => format!("number {}", back.num),
                Some(back) => quote(&back.name),
                None => return Ok(()),
            }
        } else {
            self.back.insert(output.to_string(), here.name.clone());
            let free =
                (1..).find(|number| workspaces.iter().all(|workspace| workspace.num != *number));
            format!("number {}", free.unwrap_or(1))
        };
        let areas = || {
            self.screens
                .iter()
                .map(|screen| (&screen.name, screen.area))
        };
        let Some((_, area)) = areas().find(|(name, _)| *name == output) else {
            return Ok(());
        };
        let left = areas().map(|(_, area)| area.x).min().unwrap_or(0);
        let top = areas().map(|(_, area)| area.y).min().unwrap_or(0);
        let (x, y) = corner.origin(area);
        self.sway.run(&format!(
            "focus output {}; workspace {workspace}; seat - cursor set {} {}",
            quote(output),
            x - left,
            y - top
        ))
    }

    fn entered(&mut self, place: &Place, x: f64, y: f64) -> Fallible<Act> {
        let Some(screen) = self
            .screens
            .iter()
            .find(|screen| screen.name == place.screen)
        else {
            return Ok(Act::NONE);
        };
        let Some(&spot) = self
            .spots
            .get(&screen.name)
            .and_then(|spots| spots.get(place.index))
        else {
            return Ok(Act::NONE);
        };
        let (left, top) = spot.origin(screen.area);
        let (x, y) = (left + x.floor() as i32, top + y.floor() as i32);
        let zone = match spot {
            Spot::Strip(edge, _) => spots::zone(edge, screen.area, x, y, self.settings.top),
            Spot::Corner(corner) => corner.zone(),
        };
        let output = screen.name.clone();
        let corner = self.spots[&output].iter().find_map(|spot| match *spot {
            Spot::Corner(corner) if corner.holds(screen.area, x, y) => {
                Some((output.clone(), corner))
            }
            _ => None,
        });
        let area = screen.area;
        let tree = self.sway.tree()?;
        let window = focused(&tree)
            .filter(|window| self.dropped(window, spot, area, x, y))
            .map(|window| window.id);
        let strip = match spot {
            Spot::Strip(edge, _) if corner.is_none() => Some(edge),
            _ => None,
        };
        self.arrive(corner, window.is_some());
        let Some(id) = window else {
            self.remember(&tree);
            return Ok(strip.map_or(Act::NONE, |edge| self.give_way(output, edge)));
        };
        self.waits.values_mut().for_each(|wait| wait.pause = BACK);
        self.snap(id, zone, &output)?;
        let tree = self.sway.tree()?;
        self.remember(&tree);
        Ok(Act::NONE)
    }

    fn surfaces(&mut self, screen: &Screen, screens: &[Screen]) -> Vec<Surface> {
        self.screens = screens.to_vec();
        let full = self.view.full.contains(&screen.name);
        let mut spots = if self.view.floating && !full {
            spots::strips(screen, screens)
        } else {
            Vec::new()
        };
        spots.retain(|spot| !self.away(&screen.name, spot));
        let settings = &self.settings;
        spots.extend(spots::corners(screen, screens, |corner| {
            settings.action(corner).is_some() && (!full || settings.full_screen)
        }));
        let surfaces = spots.iter().map(|spot| spot.surface()).collect();
        self.spots.insert(screen.name.clone(), spots);
        surfaces
    }

    fn input(&mut self, input: &Input) -> Act {
        match input {
            Input::Enter { place, x, y } => match self.entered(place, *x, *y) {
                Ok(act) => act,
                Err(error) => {
                    log::warn(format_args!("an edge can't be read: {error}"));
                    Act::NONE
                }
            },
            Input::Leave { .. } => {
                self.left();
                Act::NONE
            }
            _ => Act::NONE,
        }
    }
}

struct Loop(Rc<RefCell<Edges>>);

impl Loop {
    fn with(&self, run: impl FnOnce(&mut Edges) -> Act) -> Act {
        let mut edges = self.0.borrow_mut();
        let act = run(&mut edges);
        edges.timed(act)
    }
}

impl Program for Loop {
    type Message = ();

    fn draw(&mut self, _place: &Place, canvas: &mut Canvas<'_>) {
        self.0.borrow_mut().drawn = Some(Instant::now());
        canvas.clear();
    }

    fn start(&mut self, sender: Sender<()>) -> Act {
        self.with(|edges| {
            inbox(&edges.inbox).ping = Some(sender);
            edges.dwell = None;
            edges.wake(false)
        })
    }

    fn surfaces(&mut self, screen: &Screen, screens: &[Screen]) -> Vec<Surface> {
        self.0.borrow_mut().surfaces(screen, screens)
    }

    fn input(&mut self, input: &Input) -> Act {
        self.with(|edges| edges.input(input))
    }

    fn tick(&mut self) -> Act {
        self.with(Edges::tick)
    }

    fn message(&mut self, (): ()) -> Act {
        self.with(|edges| edges.wake(true))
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
    lid("screens");
    let edges = Rc::new(RefCell::new(edges));
    loop {
        if let Err(error) = pixels::layers("solanum-edges", Loop(Rc::clone(&edges))) {
            log::error(format_args!("the edges can't be shown: {error}"));
            return ExitCode::FAILURE;
        }
        if edges.borrow().gone {
            log::error("Sway's events stopped");
            return ExitCode::FAILURE;
        }
    }
}
