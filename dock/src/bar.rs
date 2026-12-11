use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, gio, glib};
use solanum_common::look::layer_shell::{Edge as Side, KeyboardMode, LayerShell};
use solanum_common::look::{self, Edge, Layer};
use solanum_common::words::t;

use crate::apps::App;
use crate::desk::Screen;
use crate::settings::Show;

const WAIT: Duration = Duration::from_millis(400);
const MARKS: usize = 3;

pub enum Act {
    Press(String),
    Scroll(String, i32),
}

pub type Heard = Rc<dyn Fn(Act)>;

struct Tile {
    key: String,
    button: gtk::Button,
    marks: gtk::Box,
}

pub struct Bar {
    pub output: String,
    window: gtk::ApplicationWindow,
    row: gtk::Box,
    edge: gtk::DrawingArea,
    tiles: RefCell<Vec<Tile>>,
    show: Show,
    screen: Cell<Screen>,
    hovered: Cell<bool>,
    wait: RefCell<Option<glib::SourceId>>,
    heard: Heard,
}

fn class(widget: &impl IsA<gtk::Widget>, name: &str, on: bool) {
    if on {
        widget.add_css_class(name);
    } else {
        widget.remove_css_class(name);
    }
}

fn said(app: &App) -> String {
    let mut parts = Vec::new();
    if app.pinned {
        parts.push(t("Pinned", &[]));
    }
    match app.windows.len() {
        0 => {}
        1 => parts.push(t("1 window", &[])),
        count => parts.push(t("%s windows", &[&count])),
    }
    if app.focused().is_some() {
        parts.push(t("Focused", &[]));
    }
    if app.urgent() {
        parts.push(t("Urgent", &[]));
    }
    parts.join(", ")
}

fn picture(app: &App, display: &gdk::Display) -> gtk::Widget {
    let theme = gtk::IconTheme::for_display(display);
    let icon = app
        .entry
        .as_ref()
        .and_then(|entry| entry.icon.as_deref())
        .and_then(|icon| gio::Icon::for_string(icon).ok())
        .filter(|icon| theme.has_gicon(icon));
    if let Some(icon) = icon {
        let image = gtk::Image::from_gicon(&icon);
        image.set_pixel_size(32);
        return image.upcast();
    }
    let letter: String = app
        .name
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    let label = gtk::Label::new(Some(&letter));
    label.add_css_class("word");
    label.add_css_class("letter");
    label.upcast()
}

impl Tile {
    fn update(&self, app: &App) {
        class(&self.button, "focused", app.focused().is_some());
        class(&self.button, "urgent", app.urgent());
        while let Some(child) = self.marks.first_child() {
            self.marks.remove(&child);
        }
        if app.urgent() {
            let hatch = look::hatch();
            hatch.set_content_width(24);
            hatch.set_content_height(4);
            self.marks.append(&hatch);
        } else {
            for _ in 0..app.windows.len().min(MARKS) {
                let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                dot.add_css_class("dot");
                self.marks.append(&dot);
            }
        }
        self.button.update_property(&[
            gtk::accessible::Property::Label(&app.name),
            gtk::accessible::Property::Description(&said(app)),
        ]);
    }
}

impl Bar {
    pub fn new(
        app: &gtk::Application,
        monitor: &gdk::Monitor,
        output: String,
        show: Show,
        heard: Heard,
    ) -> Rc<Bar> {
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Dock", &[])));
        window.set_default_size(1, 1);
        look::layer(&window, Layer::Dock(Edge::Bottom), Some(monitor));
        window.set_keyboard_mode(KeyboardMode::None);
        look::reserve(&window, show == Show::Always);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.add_css_class("apps");
        let edge = gtk::DrawingArea::new();
        edge.set_draw_func(|_, _, _, _| {});
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 0);
        inside.append(&row);
        inside.append(&edge);
        window.set_child(Some(&inside));
        let bar = Rc::new(Bar {
            output,
            window,
            row,
            edge,
            tiles: RefCell::default(),
            show,
            screen: Cell::default(),
            hovered: Cell::new(false),
            wait: RefCell::default(),
            heard,
        });
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&bar);
        motion.connect_enter(move |_, x, _| {
            if let Some(bar) = weak.upgrade() {
                bar.reach(x);
            }
        });
        let weak = Rc::downgrade(&bar);
        motion.connect_motion(move |_, x, _| {
            if let Some(bar) = weak.upgrade() {
                bar.reach(x);
            }
        });
        let weak = Rc::downgrade(&bar);
        motion.connect_leave(move |_| {
            if let Some(bar) = weak.upgrade() {
                bar.leave();
            }
        });
        bar.window.add_controller(motion);
        bar
    }

    pub fn show(&self, apps: &[App]) {
        let same = {
            let tiles = self.tiles.borrow();
            tiles.len() == apps.len()
                && tiles
                    .iter()
                    .zip(apps)
                    .all(|(tile, app)| tile.key == app.key)
        };
        if !same {
            while let Some(child) = self.row.first_child() {
                self.row.remove(&child);
            }
            let tiles = apps.iter().map(|app| self.tile(app)).collect();
            *self.tiles.borrow_mut() = tiles;
        }
        for (tile, app) in self.tiles.borrow().iter().zip(apps) {
            tile.update(app);
        }
    }

    fn tile(&self, app: &App) -> Tile {
        let button = gtk::Button::new();
        button.add_css_class("app");
        button.set_tooltip_text(Some(&app.name));
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let display = WidgetExt::display(&self.window);
        inside.append(&picture(app, &display));
        let marks = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        marks.add_css_class("marks");
        marks.set_halign(gtk::Align::Center);
        inside.append(&marks);
        button.set_child(Some(&inside));
        let (heard, key) = (Rc::clone(&self.heard), app.key.clone());
        button.connect_clicked(move |_| heard(Act::Press(key.clone())));
        let flags =
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE;
        let scroll = gtk::EventControllerScroll::new(flags);
        let (heard, key) = (Rc::clone(&self.heard), app.key.clone());
        scroll.connect_scroll(move |_, _, dy| {
            if dy != 0.0 {
                heard(Act::Scroll(key.clone(), if dy > 0.0 { 1 } else { -1 }));
            }
            glib::Propagation::Stop
        });
        button.add_controller(scroll);
        self.row.append(&button);
        Tile {
            key: app.key.clone(),
            button,
            marks,
        }
    }

    pub fn place(&self, screen: Screen) {
        self.screen.set(screen);
        self.apply();
    }

    fn apply(&self) {
        let screen = self.screen.get();
        let up = !screen.full
            && match self.show {
                Show::Always => true,
                Show::Auto => screen.empty || self.hovered.get(),
                Show::Off => false,
            };
        if !up {
            self.hovered.set(false);
            if let Some(wait) = self.wait.take() {
                wait.remove();
            }
        }
        let edge = !up && !screen.full && self.show == Show::Auto;
        self.window.set_anchor(Side::Left, edge);
        self.window.set_anchor(Side::Right, edge);
        self.row.set_visible(!edge);
        self.edge.set_visible(edge);
        class(&self.window, "edge", edge);
        self.window.set_visible(up || edge);
    }

    fn reach(&self, x: f64) {
        if let Some(wait) = self.wait.take() {
            wait.remove();
        }
        if self.hovered.get() || !self.window.has_css_class("edge") {
            self.hovered.set(true);
            return;
        }
        let mut wide = 0;
        let mut tile = self.row.first_child();
        while let Some(button) = tile {
            wide += button.measure(gtk::Orientation::Horizontal, -1).1;
            tile = button.next_sibling();
        }
        let across = f64::from(self.window.width());
        if (x - across / 2.0).abs() <= f64::from(wide) / 2.0 {
            self.hovered.set(true);
            self.apply();
        }
    }

    fn leave(self: &Rc<Self>) {
        if let Some(wait) = self.wait.take() {
            wait.remove();
        }
        let weak = Rc::downgrade(self);
        let wait = glib::timeout_add_local_once(WAIT, move || {
            if let Some(bar) = weak.upgrade() {
                bar.wait.take();
                bar.hovered.set(false);
                bar.apply();
            }
        });
        *self.wait.borrow_mut() = Some(wait);
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}
