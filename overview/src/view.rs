use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use desktop_shared::scale;
use desktop_shared::search::Search;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gio, glib, graphene, pango};
use solanum_common::look::{Hints, Slide, Stops};
use solanum_common::words::t;

use crate::desk::{Area, Desk, Space, Win};

const LOW: i32 = 440;
const SMALL: f64 = 72.0;
const PART: i32 = 16;
const NUMBER: i32 = 32;
const SPACE: i32 = 8;
const LEAST: i32 = 28;
const LOWEST: i32 = 36;
const ICON: i32 = 16;
const NAMED: i32 = 40;
const KEPT: (i32, i32) = (160, 24);
const BAR: i32 = 12;
const CARRIED: i32 = 200;
const HAND: f64 = 12.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Number(i32),
    Name(String),
}

pub enum Act {
    Go(i64),
    Visit(Target),
    Search(String),
}

pub type Heard = Rc<dyn Fn(Act)>;

#[derive(Default)]
pub struct Names(HashMap<String, (String, Option<gio::Icon>)>);

impl Names {
    pub fn of(&mut self, app: &str) -> (String, Option<gio::Icon>) {
        let found = self.0.entry(app.to_string()).or_insert_with(|| {
            let lower = app.to_lowercase();
            let info = [app, lower.as_str()]
                .into_iter()
                .filter(|id| !id.is_empty() && !id.contains('/'))
                .find_map(|id| gio::DesktopAppInfo::new(&format!("{id}.desktop")));
            match info {
                Some(info) => (info.name().to_string(), info.icon()),
                None => (app.to_string(), None),
            }
        });
        found.clone()
    }
}

#[derive(Clone, Copy)]
struct Sizes {
    scale: f64,
    tight: bool,
    margin: i32,
    gap: i32,
    air: i32,
}

impl Sizes {
    fn on(high: i32) -> Sizes {
        let scale = scale();
        let tight = f64::from(high) < f64::from(LOW) * scale;
        let (margin, gap, air) = if tight { (24, 16, 4) } else { (48, 32, 36) };
        Sizes {
            scale,
            tight,
            margin,
            gap,
            air,
        }
    }

    fn text(&self, size: i32) -> i32 {
        (f64::from(size) * self.scale).round() as i32
    }
}

struct Shown {
    id: i64,
    button: gtk::Button,
    around: gtk::Widget,
}

pub struct View {
    pub root: gtk::Overlay,
    pub columns: usize,
    sizes: Sizes,
    search: Search,
    heading: gtk::Label,
    detail: gtk::Label,
    hints: Hints,
    told: Cell<Option<(bool, &'static str)>>,
    boxes: Vec<Shown>,
    cells: Vec<(Target, gtk::Widget)>,
    slide: Slide,
    seen: Rc<glib::WeakRef<gtk::Widget>>,
    shelf: Option<(gtk::ScrolledWindow, gtk::Box)>,
    air: gtk::Fixed,
}

fn tall(widget: &impl IsA<gtk::Widget>, wide: i32) -> i32 {
    widget.measure(gtk::Orientation::Vertical, wide).1
}

fn fit(count: i32, room: (i32, i32), gap: i32, caption: i32, ratio: f64) -> (i32, i32) {
    let across = |columns: i32| f64::from(room.0 - (columns - 1) * gap) / f64::from(columns);
    let mut best = (1, 0.0);
    for columns in 1..=count {
        let rows = (count + columns - 1) / columns;
        let down = f64::from(room.1 - (rows - 1) * gap) / f64::from(rows) - f64::from(caption);
        let width = across(columns).min(down * ratio);
        if width > best.1 {
            best = (columns, width);
        }
    }
    let least = (SMALL * ratio.max(1.0)).min(across(1));
    if best.1 < least {
        let most = (1..=count).rev().find(|each| across(*each) >= least);
        best = (most.unwrap_or(1), least);
    }
    (best.0, best.1.max(1.0) as i32)
}

fn ratio(screen: Area) -> f64 {
    if screen.width > 0 && screen.height > 0 {
        f64::from(screen.width) / f64::from(screen.height)
    } else {
        16.0 / 9.0
    }
}

fn within(area: Area, screen: Area, room: Area) -> Area {
    let side = |from: i32, long: i32, whole: i32, room: i32| {
        let scaled = |at: i32| {
            let at = f64::from(at) * f64::from(room) / f64::from(whole.max(1));
            (at.round() as i32).clamp(0, room)
        };
        let least = LEAST.min(room);
        let start = scaled(from).min(room - least);
        let end = scaled(from + long).max(start + least);
        (start, end - start)
    };
    let (x, width) = side(area.x - screen.x, area.width, screen.width, room.width);
    let (y, height) = side(area.y - screen.y, area.height, screen.height, room.height);
    Area {
        x: room.x + x,
        y: room.y + y,
        width,
        height,
    }
}

fn spread(space: &Space, wide: i32, high: i32) -> Vec<(&Win, Area, bool)> {
    let room = Area {
        x: SPACE,
        y: SPACE,
        width: (wide - 2 * SPACE).max(0),
        height: (high - 2 * SPACE).max(0),
    };
    let tiled = match &space.tiles {
        Some(tiles) => tiles.lay(room, SPACE),
        None => Vec::new(),
    };
    space
        .windows
        .iter()
        .map(|win| {
            let found = tiled.iter().find(|(id, _)| *id == win.id);
            match found {
                Some((_, area)) => (win, *area, false),
                None => (win, within(win.area, space.screen, room), true),
            }
        })
        .collect()
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label
}

fn line(text: &str, class: &str) -> gtk::Label {
    let line = label(text, class);
    line.set_ellipsize(pango::EllipsizeMode::End);
    line
}

fn strip(title: &str, icon: Option<&gio::Icon>, wide: i32, sizes: Sizes) -> gtk::Box {
    let strip = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    strip.add_css_class("strip");
    let picture = icon.map(|icon| {
        let image = gtk::Image::from_gicon(icon);
        image.set_pixel_size(ICON);
        image
    });
    let taken = picture.as_ref().map_or(0, |_| ICON + 8);
    let named = wide >= PART + sizes.text(NAMED) + taken;
    if let Some(picture) = picture {
        picture.set_hexpand(!named);
        strip.append(&picture);
    } else if !named {
        let first: String = title.chars().take(1).flat_map(char::to_uppercase).collect();
        let first = gtk::Label::new(Some(&first));
        first.set_hexpand(true);
        strip.append(&first);
    }
    if named {
        let name = gtk::Label::new(Some(title));
        name.set_ellipsize(pango::EllipsizeMode::End);
        strip.append(&name);
    } else {
        strip.add_css_class("narrow");
    }
    strip
}

fn button(win: &Win, name: &str, size: (i32, i32), strip: &gtk::Box) -> gtk::Button {
    let inside = gtk::Overlay::new();
    inside.add_overlay(strip);
    let button = gtk::Button::new();
    button.add_css_class("window");
    button.set_focusable(false);
    button.set_size_request(size.0, size.1);
    button.set_overflow(gtk::Overflow::Hidden);
    button.set_child(Some(&inside));
    button.update_property(&[
        gtk::accessible::Property::Label(&win.title),
        gtk::accessible::Property::Description(name),
    ]);
    button
}

fn window(
    win: &Win,
    name: &str,
    icon: Option<&gio::Icon>,
    size: (i32, i32),
    sizes: Sizes,
) -> gtk::Button {
    let strip = strip(&win.title, icon, size.0, sizes);
    let button = button(win, name, size, &strip);
    if size.1 >= sizes.text(LOWEST) {
        strip.set_valign(gtk::Align::Start);
    } else {
        strip.set_valign(gtk::Align::Center);
        button.add_css_class("low");
    }
    button
}

impl View {
    pub fn build(
        window: &gtk::ApplicationWindow,
        output: Option<&str>,
        desk: &Desk,
        names: &mut Names,
        heard: &Heard,
    ) -> View {
        let screen = desk.screen(output);
        let sizes = Sizes::on(screen.height);
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let inside = gtk::Box::new(gtk::Orientation::Vertical, PART);
        inside.add_css_class("overview");
        inside.set_vexpand(true);
        let typed = Rc::clone(heard);
        let search = Search::default();
        search.on_typed(move |text| typed(Act::Search(text.to_string())));
        search.widget().set_halign(gtk::Align::Center);
        inside.append(search.widget());
        let content = gtk::Box::new(gtk::Orientation::Vertical, PART);
        content.add_css_class("cells");
        let mut view = View {
            root: gtk::Overlay::new(),
            columns: 1,
            sizes,
            search,
            heading: line("", "title"),
            detail: line("", "detail"),
            hints: Hints::new(),
            told: Cell::default(),
            boxes: Vec::new(),
            cells: Vec::new(),
            slide: Slide::new(&content),
            seen: Rc::default(),
            shelf: None,
            air: gtk::Fixed::new(),
        };
        inside.append(view.slide.widget());
        inside.append(&view.info());
        whole.append(&inside);
        let hints = view.hints.widget();
        whole.append(hints);
        view.tell(true, "close");
        if sizes.tight {
            whole.add_css_class("tight");
        }
        view.air.set_can_target(false);
        view.root.set_child(Some(&whole));
        view.root.add_overlay(&view.air);
        window.set_child(Some(&view.root));
        hints.set_height_request(tall(hints, screen.width));
        let ratio = ratio(screen);
        let room = screen.width - 2 * sizes.margin;
        let mut taken = tall(&whole, screen.width) + sizes.air;
        let shelf = view.shelve(desk, names, room, heard);
        if let Some(shelf) = &shelf {
            content.append(shelf);
            taken += tall(shelf, room) + PART;
        }
        let caption = SPACE + NUMBER.max(tall(&view.heading, -1));
        let count = desk.spaces.len() as i32 + 1;
        let room = (room, screen.height - taken);
        let (columns, width) = fit(count, room, sizes.gap, caption, ratio);
        let height = (f64::from(width) / ratio).round() as i32;
        view.columns = columns as usize;
        let rows = view.rows(desk, (width, height), caption, names, heard);
        let grid = gtk::Box::new(gtk::Orientation::Vertical, sizes.gap);
        grid.set_vexpand(true);
        grid.set_valign(gtk::Align::Center);
        for row in &rows {
            grid.append(row);
        }
        content.prepend(&grid);
        view.stop(rows.into_iter().chain(shelf));
        view
    }

    fn tell(&self, marked: bool, esc: &'static str) {
        let now = Some((marked, esc));
        if self.told.replace(now) == now {
            return;
        }
        let own = [
            ("Left Right", &*t("move", &[])),
            ("Enter", &t("go to it", &[])),
            ("Ctrl 1…0", &t("move it to a workspace", &[])),
        ];
        let own = if marked { own.as_slice() } else { &[] };
        self.hints.tell(own, &[("Esc", &t(esc, &[]))]);
    }

    fn info(&self) -> gtk::Box {
        let info = if self.sizes.tight {
            gtk::Box::new(gtk::Orientation::Horizontal, PART)
        } else {
            gtk::Box::new(gtk::Orientation::Vertical, SPACE)
        };
        info.add_css_class("info");
        for each in [&self.heading, &self.detail] {
            if self.sizes.tight {
                each.set_valign(gtk::Align::BaselineFill);
            }
            info.append(each);
        }
        if self.sizes.tight {
            info.set_halign(gtk::Align::Center);
        }
        info
    }

    fn rows(
        &mut self,
        desk: &Desk,
        size: (i32, i32),
        caption: i32,
        names: &mut Names,
        heard: &Heard,
    ) -> Vec<gtk::Box> {
        let several = desk.several();
        let fresh = (1..).find(|number| {
            desk.spaces
                .iter()
                .all(|space| space.number != Some(*number))
        });
        let mut cells: Vec<gtk::Box> = desk
            .spaces
            .iter()
            .map(|space| self.cell(space, size, several, names, heard))
            .collect();
        cells.push(self.fresh(Target::Number(fresh.unwrap_or(1)), size, caption, heard));
        cells
            .chunks(self.columns)
            .map(|cells| {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, self.sizes.gap);
                row.set_halign(gtk::Align::Center);
                for cell in cells {
                    row.append(cell);
                }
                row
            })
            .collect()
    }

    fn shelve(
        &mut self,
        desk: &Desk,
        names: &mut Names,
        wide: i32,
        heard: &Heard,
    ) -> Option<gtk::Box> {
        if desk.hidden.is_empty() {
            return None;
        }
        let shelf = gtk::Box::new(gtk::Orientation::Vertical, SPACE);
        shelf.add_css_class("shelf");
        shelf.set_halign(gtk::Align::Center);
        shelf.append(&label(&t("Hidden", &[]), "heading"));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, SPACE);
        let sizes = self.sizes;
        let size = (sizes.text(KEPT.0), sizes.text(KEPT.1) + PART);
        for win in &desk.hidden {
            let (name, icon) = names.of(&win.app);
            let strip = strip(&win.title, icon.as_ref(), size.0, sizes);
            strip.set_halign(gtk::Align::Center);
            let button = button(win, &name, size, &strip);
            button.add_css_class("kept");
            self.hear(&button, win.id, &shelf, heard);
            row.append(&button);
        }
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&row)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .overlay_scrolling(false)
            .propagate_natural_width(true)
            .build();
        if desk.hidden.len() as i32 * (size.0 + SPACE) - SPACE > wide {
            scrolled.set_size_request(-1, size.1 + BAR);
        }
        shelf.append(&scrolled);
        self.shelf = Some((scrolled, row));
        Some(shelf)
    }

    fn stop(&self, at: impl Iterator<Item = gtk::Box>) {
        let at: Vec<_> = at.map(|each| each.downgrade()).collect();
        let seen = Rc::clone(&self.seen);
        self.slide.stop_at(move |slide| Stops {
            at: at
                .iter()
                .filter_map(|each| slide.span(&each.upgrade()?))
                .map(|(top, _)| top)
                .collect(),
            held: seen.upgrade().and_then(|seen| slide.span(&seen)),
        });
    }

    fn hear(&mut self, button: &gtk::Button, id: i64, around: &gtk::Box, heard: &Heard) {
        let heard = Rc::clone(heard);
        button.connect_clicked(move |_| heard(Act::Go(id)));
        self.boxes.push(Shown {
            id,
            button: button.clone(),
            around: around.clone().upcast(),
        });
    }

    fn cell(
        &mut self,
        space: &Space,
        size: (i32, i32),
        several: bool,
        names: &mut Names,
        heard: &Heard,
    ) -> gtk::Box {
        let (width, height) = size;
        let own = ratio(space.screen);
        let tall = (f64::from(width) / own).round() as i32;
        let (wide, high) = if tall <= height {
            (width, tall)
        } else {
            ((f64::from(height) * own).round() as i32, height)
        };
        let screen = gtk::Fixed::builder()
            .accessible_role(gtk::AccessibleRole::Group)
            .build();
        screen.set_size_request(wide, high);
        screen.set_halign(gtk::Align::Center);
        screen.set_valign(gtk::Align::Center);
        screen.add_css_class("screen");
        let name = t("Workspace %s", &[&space.name]);
        screen.update_property(&[gtk::accessible::Property::Label(&name)]);
        let cell = gtk::Box::new(gtk::Orientation::Vertical, SPACE);
        for (win, area, floats) in spread(space, wide, high) {
            let (app, icon) = names.of(&win.app);
            let size = (area.width, area.height);
            let button = window(win, &app, icon.as_ref(), size, self.sizes);
            if floats {
                button.add_css_class("floats");
            }
            self.hear(&button, win.id, &cell, heard);
            screen.put(&button, f64::from(area.x), f64::from(area.y));
        }
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.set_size_request(width, height);
        frame.append(&screen);
        let caption = if several {
            format!("{} · {}", space.name, space.output)
        } else {
            space.name.clone()
        };
        cell.append(&frame);
        let number = line(&caption, "title");
        number.add_css_class("number");
        number.set_halign(gtk::Align::Center);
        if space.focused {
            number.add_css_class("inverted");
        }
        cell.append(&number);
        self.cells
            .push((Target::Name(space.name.clone()), screen.upcast()));
        cell
    }

    fn fresh(&mut self, target: Target, size: (i32, i32), caption: i32, heard: &Heard) -> gtk::Box {
        let button = gtk::Button::new();
        button.set_child(Some(&gtk::Label::new(Some("+"))));
        button.add_css_class("fresh");
        button.set_focusable(false);
        button.set_size_request(size.0, size.1);
        let name = t("New workspace", &[]);
        button.update_property(&[gtk::accessible::Property::Label(&name)]);
        let (heard, aim) = (Rc::clone(heard), target.clone());
        button.connect_clicked(move |_| heard(Act::Visit(aim.clone())));
        let cell = gtk::Box::new(gtk::Orientation::Vertical, SPACE);
        cell.append(&button);
        let heading = label(&name, "heading");
        heading.set_height_request(caption - SPACE);
        cell.append(&heading);
        self.cells.push((target, button.upcast()));
        cell
    }

    pub fn mark(
        &self,
        chosen: Option<i64>,
        shown: &[i64],
        filter: &str,
        heading: &str,
        detail: &str,
    ) {
        self.search.show(filter);
        for each in &self.boxes {
            set(&each.button, "chosen", Some(each.id) == chosen);
            set(&each.button, "dim", !shown.contains(&each.id));
        }
        self.heading.set_text(heading);
        self.detail.set_text(detail);
        let esc = if self.root.has_css_class("carrying") {
            "cancel"
        } else if filter.is_empty() {
            "close"
        } else {
            "clear"
        };
        self.tell(chosen.is_some(), esc);
        let found = self.boxes.iter().find(|each| Some(each.id) == chosen);
        self.seen.set(found.map(|each| &each.around));
        if let Some(found) = found {
            self.reveal(found);
        }
    }

    fn reveal(&self, found: &Shown) {
        let around = self.slide.span(&found.around);
        if let Some((around, own)) = around.zip(self.slide.span(&found.button)) {
            self.slide.see(around, own);
        }
        let shelf = self.shelf.as_ref();
        let Some((scrolled, row)) = shelf.filter(|(_, row)| found.button.is_ancestor(row)) else {
            return;
        };
        let Some(bounds) = found.button.compute_bounds(row) else {
            return;
        };
        let adjustment = scrolled.hadjustment();
        let left = f64::from(bounds.x());
        let right = left + f64::from(bounds.width());
        let (value, page) = (adjustment.value(), adjustment.page_size());
        if left < value {
            adjustment.set_value(left);
        } else if right > value + page {
            adjustment.set_value(right - page);
        }
    }

    fn picked(&self, x: f64, y: f64) -> Option<gtk::Widget> {
        self.root.pick(x, y, gtk::PickFlags::DEFAULT)
    }

    pub fn window_at(&self, x: f64, y: f64) -> Option<i64> {
        let widget = self.picked(x, y)?;
        self.boxes
            .iter()
            .find(|each| {
                &widget == each.button.upcast_ref::<gtk::Widget>()
                    || widget.is_ancestor(&each.button)
            })
            .map(|each| each.id)
    }

    pub fn scrolls(&self) -> bool {
        let along = self.slide.view().vadjustment();
        along.upper() - along.page_size() >= 1.0
    }

    pub fn search_at(&self, x: f64, y: f64) -> bool {
        let search = self.search.widget().upcast_ref::<gtk::Widget>();
        let picked = self.picked(x, y);
        picked.is_some_and(|picked| &picked == search || picked.is_ancestor(search))
    }

    pub fn target_at(&self, x: f64, y: f64) -> Option<Target> {
        let point = graphene::Point::new(x as f32, y as f32);
        let holds = |widget: &gtk::Widget| {
            let bounds = widget.compute_bounds(&self.root);
            bounds.is_some_and(|bounds| bounds.contains_point(&point))
        };
        self.cells
            .iter()
            .find(|(_, cell)| holds(cell) && holds(self.slide.widget().upcast_ref()))
            .map(|(target, _)| target.clone())
    }

    pub fn lift(&self, id: i64, title: &str, icon: Option<&gio::Icon>) {
        let wide = self.sizes.text(CARRIED);
        let carried = strip(title, icon, wide, self.sizes);
        carried.add_css_class("carried");
        carried.set_size_request(wide, -1);
        self.air.put(&carried, 0.0, 0.0);
        self.root.add_css_class("carrying");
        self.tell(true, "cancel");
        for each in &self.boxes {
            set(&each.button, "lifted", each.id == id);
        }
    }

    pub fn carry(&self, target: Option<&Target>, x: f64, y: f64) {
        if let Some(carried) = self.air.first_child() {
            self.air.move_(&carried, x + HAND, y + HAND);
        }
        for (each, cell) in &self.cells {
            set(cell, "aimed", Some(each) == target);
        }
    }

    pub fn let_go(&self) {
        if let Some(carried) = self.air.first_child() {
            self.air.remove(&carried);
        }
        self.root.remove_css_class("carrying");
        for each in &self.boxes {
            each.button.remove_css_class("lifted");
        }
        for (_, cell) in &self.cells {
            cell.remove_css_class("aimed");
        }
    }
}

fn set(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}
