use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, gio, glib, pango};
use solanum_common::look::layer_shell::{Edge as LayerEdge, LayerShell};
use solanum_common::look::{self, Edge, Layer};
use solanum_common::words::t;

use crate::apps::App;
use crate::desk::Screen;
use crate::middle::Middle;
use crate::settings::Show;

const WAIT: Duration = Duration::from_millis(400);
const MARKS: usize = 3;
const LONGEST: i32 = 32;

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

#[derive(Clone)]
struct Caption {
    whole: gtk::Box,
    name: gtk::Label,
    middle: Middle,
    shown: Rc<Cell<bool>>,
    wait: Rc<RefCell<Option<glib::SourceId>>>,
}

pub struct Bar {
    pub output: String,
    window: gtk::ApplicationWindow,
    row: gtk::Box,
    caption: Caption,
    strip: gtk::ApplicationWindow,
    span: gtk::DrawingArea,
    tiles: RefCell<Vec<Tile>>,
    show: Show,
    kept: Cell<i32>,
    screen: Cell<Screen>,
    hovered: Cell<bool>,
    wait: RefCell<Option<glib::SourceId>>,
    heard: Heard,
}

fn across(window: &gtk::ApplicationWindow) {
    for edge in [LayerEdge::Left, LayerEdge::Right] {
        window.set_anchor(edge, true);
    }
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

impl Caption {
    fn put(&self, tile: &gtk::Button, name: &str) {
        let Some(bounds) = tile.compute_bounds(&self.whole) else {
            return;
        };
        self.name.set_text(name);
        self.shown.set(true);
        self.middle
            .name_at(Some((bounds.x() + bounds.width() / 2.0) as i32));
    }

    fn say(&self, tile: &gtk::Button, name: &str) {
        if self.shown.get() {
            self.put(tile, name);
            return;
        }
        self.hush();
        let (caption, tile, name) = (self.clone(), tile.downgrade(), name.to_string());
        let wait = glib::timeout_add_local_once(WAIT, move || {
            caption.wait.take();
            if let Some(tile) = tile.upgrade().filter(|tile| tile.is_mapped()) {
                caption.put(&tile, &name);
            }
        });
        *self.wait.borrow_mut() = Some(wait);
    }

    fn hush(&self) {
        if let Some(wait) = self.wait.take() {
            wait.remove();
        }
        if self.shown.replace(false) {
            self.middle.name_at(None);
        }
    }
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
        look::layer(&window, Layer::Dock(Edge::Bottom), Some(monitor));
        across(&window);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.add_css_class("apps");
        let whole = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        whole.add_css_class("whole");
        whole.append(&row);
        let name = gtk::Label::new(None);
        name.set_ellipsize(pango::EllipsizeMode::End);
        name.set_max_width_chars(LONGEST);
        let tag = gtk::Box::builder()
            .accessible_role(gtk::AccessibleRole::Tooltip)
            .can_target(false)
            .build();
        tag.add_css_class("caption");
        tag.append(&name);
        let (held, middle) = Middle::holding(&[whole.upcast_ref(), tag.upcast_ref()]);
        window.set_child(Some(&held));
        let strip = gtk::ApplicationWindow::new(app);
        strip.set_title(Some(&t("Dock's edge", &[])));
        strip.set_default_size(1, 1);
        look::layer(&strip, Layer::Dock(Edge::Bottom), Some(monitor));
        strip.set_exclusive_zone(-1);
        across(&strip);
        strip.add_css_class("strip");
        let span = gtk::DrawingArea::new();
        span.set_draw_func(|_, _, _, _| {});
        strip.set_child(Some(&Middle::holding(&[span.upcast_ref()]).0));
        let bar = Rc::new(Bar {
            output,
            window,
            row,
            caption: Caption {
                whole,
                name,
                middle,
                shown: Rc::default(),
                wait: Rc::default(),
            },
            strip,
            span,
            tiles: RefCell::default(),
            show,
            kept: Cell::new(0),
            screen: Cell::default(),
            hovered: Cell::new(false),
            wait: RefCell::default(),
            heard,
        });
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&bar);
        motion.connect_enter(move |_, _, _| {
            if let Some(bar) = weak.upgrade() {
                bar.stay();
            }
        });
        let weak = Rc::downgrade(&bar);
        motion.connect_leave(move |_| {
            if let Some(bar) = weak.upgrade() {
                bar.caption.hush();
                bar.leave();
            }
        });
        bar.window.add_controller(motion);
        let reach = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&bar);
        reach.connect_enter(move |_, _, _| {
            if let Some(bar) = weak.upgrade() {
                bar.hovered.set(true);
                bar.apply();
                bar.leave();
            }
        });
        bar.strip.add_controller(reach);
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
            self.caption.hush();
            self.clear();
            let tiles = apps.iter().map(|app| self.tile(app)).collect();
            *self.tiles.borrow_mut() = tiles;
        }
        for (tile, app) in self.tiles.borrow().iter().zip(apps) {
            tile.update(app);
        }
        self.row.set_visible(!apps.is_empty());
    }

    fn clear(&self) {
        while let Some(child) = self.row.first_child() {
            self.row.remove(&child);
        }
    }

    fn tile(&self, app: &App) -> Tile {
        let button = gtk::Button::new();
        button.add_css_class("app");
        let motion = gtk::EventControllerMotion::new();
        let (caption, tile, name) = (self.caption.clone(), button.downgrade(), app.name.clone());
        motion.connect_enter(move |_, _, _| {
            if let Some(tile) = tile.upgrade() {
                caption.say(&tile, &name);
            }
        });
        button.add_controller(motion);
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 4);
        inside.add_css_class("face");
        let display = WidgetExt::display(&self.window);
        inside.append(&picture(app, &display));
        let marks = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        marks.add_css_class("marks");
        marks.set_halign(gtk::Align::Center);
        inside.append(&marks);
        button.set_child(Some(&inside));
        let (heard, key) = (Rc::clone(&self.heard), app.key.clone());
        let caption = self.caption.clone();
        button.connect_clicked(move |_| {
            caption.hush();
            heard(Act::Press(key.clone()));
        });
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
            self.caption.hush();
            self.hovered.set(false);
            if let Some(wait) = self.wait.take() {
                wait.remove();
            }
        }
        let usual = |way| self.caption.whole.measure(way, -1).1;
        self.span
            .set_content_width(usual(gtk::Orientation::Horizontal));
        let tall = usual(gtk::Orientation::Vertical);
        if self.show == Show::Always && self.kept.replace(tall) != tall {
            self.window.set_exclusive_zone(tall);
        }
        self.strip
            .set_visible(!screen.full && self.show == Show::Auto);
        self.window.set_visible(up);
    }

    fn stay(&self) {
        if let Some(wait) = self.wait.take() {
            wait.remove();
        }
        self.hovered.set(true);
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
        self.caption.hush();
        self.clear();
        self.window.destroy();
        self.strip.destroy();
    }
}
