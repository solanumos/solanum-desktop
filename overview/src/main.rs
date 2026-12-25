mod card;
mod desk;
mod taken;
mod view;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use desktop_shared::events;
use solanum_common::log;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib, graphene};
use solanum_common::look::{self, Layer};
use solanum_common::sway::{Fallible, Sway};
use solanum_common::words::t;

use card::Names;
use desk::{Desk, Space, Win};
use taken::{Press, Taken, aimed};
use view::{Act, Heard, Spot, Target, View, place};

const ID: &str = "org.solanumos.Overview";
const DRAG: f64 = 10.0;
const CUT: Duration = Duration::from_millis(100);
const HERE: &str = "--no-auto-back-and-forth";

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', r#""'"'""#))
}

fn workspace(target: &Target) -> String {
    match target {
        Target::Number(number) => format!("number {number}"),
        Target::Name(name) => quote(name),
    }
}

fn across(space: &Space) -> Vec<&Win> {
    let mut windows: Vec<&Win> = space.windows.iter().collect();
    windows.sort_by_key(|win| (win.area.y, win.area.x * onward() as i32));
    windows
}

fn order(desk: &Desk) -> Vec<&Win> {
    let mut all: Vec<&Win> = desk.spaces.iter().flat_map(across).collect();
    all.extend(&desk.hidden);
    all
}

fn spots(space: &Space) -> Vec<Spot> {
    if space.windows.is_empty() {
        return vec![Spot::Empty(space.name.clone())];
    }
    let windows = across(space);
    windows.iter().map(|win| Spot::Win(win.id)).collect()
}

fn start(desk: &Desk) -> Option<Spot> {
    if let Some(id) = desk.focused {
        return Some(Spot::Win(id));
    }
    if desk.empty() && desk.spaces.len() < 2 {
        return Some(Spot::Fresh);
    }
    let here = desk.spaces.iter().find(|space| space.focused)?;
    spots(here).into_iter().next()
}

fn onward() -> isize {
    match gtk::Widget::default_direction() {
        gtk::TextDirection::Rtl => -1,
        _ => 1,
    }
}

struct Overview {
    window: gtk::ApplicationWindow,
    output: Option<String>,
    sway: RefCell<Sway>,
    names: RefCell<Names>,
    desk: RefCell<Desk>,
    view: RefCell<Option<View>>,
    filter: RefCell<String>,
    chosen: RefCell<Option<Spot>>,
    lifted: Cell<Option<(i64, f64, f64)>>,
    moving: Cell<bool>,
    cut: Cell<Option<Instant>>,
    held: Cell<(f64, f64)>,
    late: Cell<bool>,
    gone: Cell<bool>,
    taken: OnceCell<Rc<Taken>>,
}

impl Overview {
    fn open(app: &gtk::Application) -> Fallible<Rc<Overview>> {
        let mut sway = Sway::connect()?;
        let desk = desk::read(&mut sway)?;
        let output = desk.output.clone();
        let monitor = gdk::Display::default().and_then(|display| {
            display
                .monitors()
                .iter::<gdk::Monitor>()
                .flatten()
                .find(|monitor| monitor.connector().as_deref() == output.as_deref())
        });
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Overview", &[])));
        look::layer(&window, Layer::Overlay, monitor.as_ref());
        let overview = Rc::new(Overview {
            window,
            output,
            sway: RefCell::new(sway),
            names: RefCell::default(),
            chosen: RefCell::new(start(&desk)),
            desk: RefCell::new(desk),
            view: RefCell::default(),
            filter: RefCell::default(),
            lifted: Cell::default(),
            moving: Cell::new(false),
            cut: Cell::default(),
            held: Cell::default(),
            late: Cell::new(false),
            gone: Cell::new(false),
            taken: OnceCell::new(),
        });
        overview.listen();
        overview.build();
        overview.window.present();
        overview.follow();
        Ok(overview)
    }

    fn follow(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let wanted = events::more_than_a_title;
        let heard =
            events::follow(
                &self.sway.borrow(),
                &events::DESK,
                wanted,
                move |gone| match weak.upgrade() {
                    Some(overview) if gone => overview.close(),
                    Some(overview) => overview.refresh(),
                    None => {}
                },
            );
        if let Err(error) = heard {
            log::warn(format_args!("Sway's windows couldn't be followed: {error}"));
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(overview) = weak.upgrade() {
                overview.refresh();
            }
        });
    }

    fn take(self: &Rc<Self>, keys: &gtk::EventControllerKey) {
        let weak = Rc::downgrade(self);
        let taken = Taken::over(&self.window, keys, move |command| {
            if let Some(overview) = weak.upgrade() {
                overview.obey(command);
            }
        });
        let _ = self.taken.set(taken);
    }

    fn listen(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, state| match weak.upgrade() {
            Some(overview) => overview.key(key, code, state),
            None => glib::Propagation::Proceed,
        });
        self.take(&keys);
        self.window.add_controller(keys);
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |_, _, x, y| {
            if let Some(overview) = weak.upgrade() {
                match overview.target(x, y, None) {
                    Some(target) => overview.visit(&target),
                    None if overview.searches(x, y) => {}
                    None => overview.close(),
                }
            }
        });
        self.window.add_controller(click);
        let flags =
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE;
        let scroll = gtk::EventControllerScroll::new(flags);
        scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        scroll.connect_scroll(move |_, _, dy| match weak.upgrade() {
            Some(overview) if !overview.scrolls() => {
                if dy != 0.0 {
                    overview.step(if dy > 0.0 { 1 } else { -1 });
                }
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        self.window.add_controller(scroll);
        self.window.add_controller(self.drag());
    }

    fn drag(self: &Rc<Self>) -> gtk::GestureDrag {
        let drag = gtk::GestureDrag::new();
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        drag.connect_drag_begin(move |gesture, x, y| {
            let Some(overview) = weak.upgrade() else {
                return;
            };
            overview.moving.set(false);
            let found = overview.inside(x, y).and_then(|(x, y)| {
                let view = overview.view.borrow();
                view.as_ref()?.window_at(x, y)
            });
            match found {
                Some(id) => overview.lifted.set(Some((id, x, y))),
                None => {
                    overview.lifted.set(None);
                    gesture.set_state(gtk::EventSequenceState::Denied);
                }
            }
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_update(move |gesture, dx, dy| {
            let Some(overview) = weak.upgrade() else {
                return;
            };
            let Some((id, x, y)) = overview.lifted.get() else {
                return;
            };
            if !overview.moving.get() {
                if dx.hypot(dy) < DRAG {
                    return;
                }
                overview.moving.set(true);
                gesture.set_state(gtk::EventSequenceState::Claimed);
                overview.lift(id);
            } else if overview.held.get() == (dx, dy) {
                return;
            }
            overview.held.set((dx, dy));
            let target = overview.target(x + dx, y + dy, Some(id));
            if let Some(view) = overview.view.borrow().as_ref() {
                view.carry(target.as_ref(), x + dx, y + dy);
            }
        });
        let weak = Rc::downgrade(self);
        drag.connect_cancel(move |_, _| {
            if let Some(overview) = weak.upgrade() {
                let moved = overview.moving.get();
                overview.cut.set(moved.then(Instant::now));
                overview.put_back();
            }
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_end(move |_, dx, dy| {
            let Some(overview) = weak.upgrade() else {
                return;
            };
            let carried = overview.lifted.get().filter(|_| overview.moving.get());
            let dropped = carried.and_then(|(id, x, y)| {
                let target = overview.target(x + dx, y + dy, Some(id))?;
                Some((id, target))
            });
            overview.put_back();
            if let Some((id, target)) = dropped {
                overview.send(id, &target);
            }
        });
        drag
    }

    fn put_back(self: &Rc<Self>) {
        self.lifted.set(None);
        if self.moving.replace(false) {
            if let Some(view) = self.view.borrow().as_ref() {
                view.let_go();
            }
            self.mark();
        }
        if self.late.take() {
            self.refresh();
        }
    }

    fn lift(&self, id: i64) {
        let desk = self.desk.borrow();
        let all = order(&desk);
        let Some(win) = all.into_iter().find(|win| win.id == id) else {
            return;
        };
        let app = self.names.borrow_mut().of(win).app;
        if let Some(view) = self.view.borrow().as_ref() {
            view.lift(id, &app);
        }
    }

    fn inside(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let view = self.view.borrow();
        let root = &view.as_ref()?.root;
        let point = graphene::Point::new(x as f32, y as f32);
        let point = self.window.compute_point(root, &point)?;
        Some((f64::from(point.x()), f64::from(point.y())))
    }

    fn scrolls(&self) -> bool {
        self.view.borrow().as_ref().is_some_and(View::scrolls)
    }

    fn searches(&self, x: f64, y: f64) -> bool {
        let view = self.view.borrow();
        let at = self.inside(x, y).zip(view.as_ref());
        at.is_some_and(|((x, y), view)| view.search_at(x, y))
    }

    fn target(&self, x: f64, y: f64, lifted: Option<i64>) -> Option<Target> {
        let (x, y) = self.inside(x, y)?;
        let target = self.view.borrow().as_ref()?.target_at(x, y)?;
        let desk = self.desk.borrow();
        let home = lifted.and_then(|id| desk.space_of(id));
        match (&target, home) {
            (Target::Name(name), Some(space)) if *name == space.name => None,
            _ => Some(target),
        }
    }

    fn build(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let heard: Heard = Rc::new(move |act| {
            if let Some(overview) = weak.upgrade() {
                match act {
                    Act::Go(id) => overview.go(id),
                    Act::Visit(target) => overview.visit(&target),
                    Act::Search(text) => {
                        overview.filter.replace(text);
                        overview.mark();
                    }
                }
            }
        });
        let view = View::build(
            &self.window,
            self.output.as_deref(),
            &self.desk.borrow(),
            &mut self.names.borrow_mut(),
            &heard,
        );
        *self.view.borrow_mut() = Some(view);
        self.mark();
    }

    fn refresh(self: &Rc<Self>) {
        if self.gone.get() {
            return;
        }
        if self.lifted.get().is_some() {
            self.late.set(true);
            return;
        }
        let desk = match desk::read(&mut self.sway.borrow_mut()) {
            Ok(desk) => desk,
            Err(error) => {
                log::warn(format_args!("Sway's windows couldn't be read: {error}"));
                return;
            }
        };
        if *self.desk.borrow() == desk {
            return;
        }
        let here = self.output.as_ref();
        if here.is_some_and(|here| !desk.screens.contains_key(here)) {
            return;
        }
        let was = self.shown();
        let marked = self.current(&was);
        let opened = desk.focused.filter(|id| !self.desk.borrow().has(*id));
        let opened = opened.map(Spot::Win);
        *self.desk.borrow_mut() = desk;
        let now = self.shown();
        let next = marked
            .filter(|spot| !now.contains(spot))
            .and_then(|marked| {
                let at = was.iter().position(|spot| *spot == marked)?;
                let mut near = was[at..].iter().chain(was[..at].iter().rev());
                near.find(|spot| now.contains(spot)).cloned()
            });
        if let Some(next) = opened.or(next) {
            self.chosen.replace(Some(next));
        }
        self.build();
    }

    fn shown(&self) -> Vec<Spot> {
        let desk = self.desk.borrow();
        let filter = self.filter.borrow().to_lowercase();
        let words: Vec<&str> = filter.split_whitespace().collect();
        if words.is_empty() {
            let hidden = desk.hidden.iter().map(|win| Spot::Win(win.id));
            let spaces = desk.spaces.iter().flat_map(spots);
            return spaces.chain([Spot::Fresh]).chain(hidden).collect();
        }
        let mut names = self.names.borrow_mut();
        let hidden = t("Hidden", &[]);
        order(&desk)
            .into_iter()
            .filter(|win| {
                let place = desk.space_of(win.id).map_or(&hidden, |space| &space.name);
                let name = names.of(win).app;
                let text = format!("{} {} {name} {place}", win.title, win.app).to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
            .map(|win| Spot::Win(win.id))
            .collect()
    }

    fn current(&self, shown: &[Spot]) -> Option<Spot> {
        let chosen = self.chosen.borrow();
        let chosen = chosen.as_ref().filter(|spot| shown.contains(spot));
        chosen.or_else(|| shown.first()).cloned()
    }

    fn window(&self) -> Option<i64> {
        match self.current(&self.shown())? {
            Spot::Win(id) => Some(id),
            _ => None,
        }
    }

    fn mark(&self) {
        let shown = self.shown();
        let current = self.current(&shown);
        let desk = self.desk.borrow();
        let filter = self.filter.borrow();
        let [heading, title, detail] = match &current {
            Some(Spot::Win(id)) => match order(&desk).into_iter().find(|win| win.id == *id) {
                Some(win) => {
                    let told = self.names.borrow_mut().of(win);
                    [told.app, told.title, place(win, &desk)]
                }
                None => Default::default(),
            },
            Some(spot) => {
                let heading = match spot {
                    Spot::Empty(name) => t("Workspace %s", &[name]),
                    _ => t("New workspace", &[]),
                };
                let detail = match (desk.empty(), spot) {
                    (true, _) => t("No windows are open", &[]),
                    (_, Spot::Empty(_)) => t("Empty", &[]),
                    _ => String::new(),
                };
                [heading, String::new(), detail]
            }
            None => Default::default(),
        };
        if let Some(view) = self.view.borrow().as_ref() {
            let words = [&*heading, &*title, &*detail];
            view.mark(current.as_ref(), &shown, &filter, words);
        }
    }

    fn step(&self, by: isize) {
        let shown = self.shown();
        let Some(last) = shown.len().checked_sub(1) else {
            return;
        };
        let at = self
            .current(&shown)
            .and_then(|spot| shown.iter().position(|each| *each == spot))
            .unwrap_or(0);
        let next = at.saturating_add_signed(by).min(last);
        self.chosen.replace(Some(shown[next].clone()));
        self.mark();
    }

    fn climb(&self, by: isize) {
        let shown = self.shown();
        let Some(current) = self.current(&shown) else {
            return;
        };
        let columns = self
            .view
            .borrow()
            .as_ref()
            .map_or(1, |view| view.columns.max(1));
        let desk = self.desk.borrow();
        let mut cells: Vec<Vec<Spot>> = desk.spaces.iter().map(spots).collect();
        cells.push(vec![Spot::Fresh]);
        drop(desk);
        let count = cells.len();
        let rows = count.div_ceil(columns);
        let slot = cells.iter().position(|cell| cell.contains(&current));
        let (row, column) = slot.map_or((rows, 0), |slot| (slot / columns, slot % columns));
        let mut next = row.checked_add_signed(by);
        while let Some(row) = next.filter(|row| *row <= rows) {
            let found = if row == rows {
                let placed = |spot: &&Spot| cells.iter().any(|cell| cell.contains(spot));
                shown.iter().find(|spot| !placed(spot))
            } else {
                let mut slots: Vec<usize> =
                    (row * columns..((row + 1) * columns).min(count)).collect();
                slots.sort_by_key(|slot| (slot % columns).abs_diff(column));
                slots
                    .into_iter()
                    .find_map(|slot| shown.iter().find(|spot| cells[slot].contains(spot)))
            };
            if let Some(spot) = found {
                self.chosen.replace(Some(spot.clone()));
                self.mark();
                return;
            }
            next = row.checked_add_signed(by);
        }
    }

    fn key(
        self: &Rc<Self>,
        key: gdk::Key,
        code: u32,
        state: gdk::ModifierType,
    ) -> glib::Propagation {
        let control = state.contains(gdk::ModifierType::CONTROL_MASK);
        let held = gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK
            | gdk::ModifierType::META_MASK;
        let cut = self.cut.take().is_some_and(|at| at.elapsed() < CUT);
        let digit = key
            .to_unicode()
            .and_then(|typed| typed.to_digit(10))
            .map(|digit| if digit == 0 { 10 } else { digit as i32 })
            .or_else(|| (10..=19).contains(&code).then(|| code as i32 - 9));
        match key {
            _ if control && digit.is_some() => {
                if let (Some(id), Some(number)) = (self.window(), digit) {
                    self.send(id, &Target::Number(number));
                }
            }
            gdk::Key::Left => self.step(-onward()),
            gdk::Key::Right => self.step(onward()),
            gdk::Key::ISO_Left_Tab => self.step(-1),
            gdk::Key::Tab => self.step(1),
            gdk::Key::Home => self.step(isize::MIN),
            gdk::Key::End => self.step(isize::MAX),
            gdk::Key::Up => self.climb(-1),
            gdk::Key::Down => self.climb(1),
            _ if self.passed(key, code, state) => {}
            gdk::Key::Escape if self.moving.get() || cut => self.put_back(),
            gdk::Key::Escape if !self.filter.borrow().is_empty() => {
                self.filter.borrow_mut().clear();
                self.mark();
            }
            gdk::Key::Escape => self.close(),
            gdk::Key::Return | gdk::Key::KP_Enter => {
                let shown = self.shown();
                match self.current(&shown) {
                    Some(Spot::Win(id)) => self.go(id),
                    Some(Spot::Empty(name)) => self.visit(&Target::Name(name)),
                    Some(Spot::Fresh) => {
                        let number = self.desk.borrow().fresh();
                        self.visit(&Target::Number(number));
                    }
                    None => {}
                }
            }
            gdk::Key::BackSpace => {
                self.filter.borrow_mut().pop();
                self.mark();
            }
            _ => {
                let typed = key.to_unicode().filter(|c| !c.is_control());
                let Some(typed) = typed.filter(|_| !state.intersects(held)) else {
                    return glib::Propagation::Proceed;
                };
                let mut filter = self.filter.borrow_mut();
                if typed != ' ' || !(filter.is_empty() || filter.ends_with(' ')) {
                    filter.push(typed);
                }
                drop(filter);
                self.mark();
            }
        }
        glib::Propagation::Stop
    }

    fn passed(&self, key: gdk::Key, code: u32, state: gdk::ModifierType) -> bool {
        let Some(taken) = self.taken.get() else {
            return false;
        };
        match taken.press(&WidgetExt::display(&self.window), key, code, state) {
            Press::Own => return false,
            Press::Bound(Some(command)) => self.obey(&command),
            Press::Bound(None) | Press::Again => {}
        }
        true
    }

    fn obey(&self, command: &str) {
        let words: Vec<&str> = command.split_whitespace().collect();
        let marked = self.window();
        match (&words[..], aimed(command), marked) {
            (["focus", "left"], ..) => self.step(-onward()),
            (["focus", "right"], ..) => self.step(onward()),
            (["focus", "up"], ..) => self.climb(-1),
            (["focus", "down"], ..) => self.climb(1),
            (["exec", "solanum-hide" | "solanum-snap", _], _, Some(id)) => {
                self.run(&format!("{command} {id}"));
            }
            (["exec", "solanum-hide" | "solanum-snap", _], _, None) => {}
            (_, Some(act), Some(id)) => self.run(&format!("[con_id={id}] {act}")),
            (_, Some(_), None) => {}
            _ => self.run(command),
        }
    }

    fn run(&self, command: &str) {
        if let Err(error) = self.sway.borrow_mut().run(command) {
            log::warn(format_args!("{command}: {error}"));
        }
    }

    fn go(&self, id: i64) {
        self.run(&format!("[con_id={id}] focus"));
        self.close();
    }

    fn visit(&self, target: &Target) {
        self.run(&format!("workspace {HERE} {}", workspace(target)));
        self.close();
    }

    fn send(self: &Rc<Self>, id: i64, target: &Target) {
        self.run(&format!(
            "[con_id={id}] move {HERE} container to workspace {}",
            workspace(target)
        ));
        self.chosen.replace(Some(Spot::Win(id)));
        self.refresh();
        self.mark();
    }

    fn close(&self) {
        self.gone.set(true);
        self.lifted.set(None);
        self.moving.set(false);
        self.late.set(false);
        self.window.destroy();
    }
}

fn main() -> glib::ExitCode {
    log::start("overview");
    desktop_renderer::choose();
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "overview");
    let open: RefCell<Option<Rc<Overview>>> = RefCell::default();
    app.connect_activate(move |app| {
        if let Some(overview) = open.borrow().as_ref() {
            overview.close();
            return;
        }
        match Overview::open(app) {
            Ok(overview) => *open.borrow_mut() = Some(overview),
            Err(error) => log::error(format_args!("Sway can't be reached: {error}")),
        }
    });
    app.run()
}
