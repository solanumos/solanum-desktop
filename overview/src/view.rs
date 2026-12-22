use std::collections::HashMap;
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gio, graphene, pango};
use solanum_common::look::{self, Hints};
use solanum_common::words::t;

use crate::desk::{Area, Desk, Space, Win};

const GAP: i32 = 32;
const CAPTION: i32 = 40;
const MARGIN: i32 = 48;
const HEAD: i32 = 112;
const FOOT: i32 = 144;
const SHELF: i32 = 112;
const SPACE: i32 = 8;
const LEAST: i32 = 28;
const LOWEST: i32 = 36;
const ICON: i32 = 16;
const NAMED: i32 = 56;
const KEPT: (i32, i32) = (160, 40);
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

pub struct View {
    pub root: gtk::Overlay,
    pub columns: usize,
    search: gtk::SearchEntry,
    heading: gtk::Label,
    detail: gtk::Label,
    boxes: Vec<(i64, gtk::Button)>,
    cells: Vec<(Target, gtk::Widget)>,
    shelf: Option<(gtk::ScrolledWindow, gtk::Box)>,
    air: gtk::Fixed,
}

fn fit(count: i32, wide: i32, high: i32, ratio: f64) -> (i32, i32) {
    let mut best = (1, 0.0);
    for columns in 1..=count.max(1) {
        let rows = (count + columns - 1) / columns;
        let across = f64::from(wide - (columns - 1) * GAP) / f64::from(columns);
        let down = f64::from(high - (rows - 1) * GAP) / f64::from(rows) - f64::from(CAPTION);
        let width = across.min(down * ratio);
        if width > best.1 {
            best = (columns, width);
        }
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

fn hints() -> Hints {
    let hints = Hints::new();
    hints.tell(
        &[
            ("Left Right", &t("move", &[])),
            ("Enter", &t("go to it", &[])),
            ("Ctrl 1…0", &t("move it to a workspace", &[])),
        ],
        &[("Esc", &t("close", &[]))],
    );
    hints
}

fn strip(title: &str, icon: Option<&gio::Icon>, wide: i32) -> gtk::Box {
    let strip = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    strip.add_css_class("strip");
    let picture = icon.map(|icon| {
        let image = gtk::Image::from_gicon(icon);
        image.set_pixel_size(ICON);
        image
    });
    let taken = picture.as_ref().map_or(0, |_| ICON + 8);
    let named = wide >= NAMED + taken;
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

fn window(win: &Win, name: &str, icon: Option<&gio::Icon>, size: (i32, i32)) -> gtk::Button {
    let strip = strip(&win.title, icon, size.0);
    let button = button(win, name, size, &strip);
    if size.1 >= LOWEST {
        strip.set_valign(gtk::Align::Start);
    } else {
        strip.set_valign(gtk::Align::Center);
        button.add_css_class("low");
    }
    button
}

impl View {
    pub fn build(desk: &Desk, names: &mut Names, size: (i32, i32), heard: &Heard) -> View {
        let root = gtk::Overlay::new();
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 16);
        inside.add_css_class("overview");
        inside.set_vexpand(true);
        let search = look::search();
        search.set_can_focus(false);
        search.set_can_target(false);
        search.set_halign(gtk::Align::Center);
        search.set_size_request(look::SIDE, -1);
        inside.append(&search);
        let mut view = View {
            root,
            columns: 1,
            search,
            heading: line("", "title"),
            detail: line("", "detail"),
            boxes: Vec::new(),
            cells: Vec::new(),
            shelf: None,
            air: gtk::Fixed::new(),
        };
        let screen = desk
            .spaces
            .iter()
            .find(|space| Some(&space.output) == desk.output.as_ref())
            .map_or(Area::default(), |space| space.screen);
        let several = desk.several();
        let count = desk.spaces.len() as i32 + 1;
        let shelf = if desk.hidden.is_empty() { 0 } else { SHELF };
        let wide = size.0 - 2 * MARGIN;
        let high = size.1 - HEAD - FOOT - shelf;
        let (columns, width) = fit(count, wide, high, ratio(screen));
        view.columns = columns as usize;
        let height = (f64::from(width) / ratio(screen)).round() as i32;
        let grid = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        grid.set_vexpand(true);
        grid.set_valign(gtk::Align::Center);
        let mut row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        for (at, space) in desk.spaces.iter().enumerate() {
            if at % view.columns == 0 {
                row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
                row.set_halign(gtk::Align::Center);
                grid.append(&row);
            }
            row.append(&view.cell(space, (width, height), several, names, heard));
        }
        if desk.spaces.len() % view.columns == 0 {
            row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
            row.set_halign(gtk::Align::Center);
            grid.append(&row);
        }
        let fresh = (1..).find(|number| {
            desk.spaces
                .iter()
                .all(|space| space.number != Some(*number))
        });
        row.append(&view.fresh(Target::Number(fresh.unwrap_or(1)), (width, height), heard));
        inside.append(&grid);
        if !desk.hidden.is_empty() {
            let shelf = gtk::Box::new(gtk::Orientation::Vertical, 8);
            shelf.add_css_class("shelf");
            shelf.set_halign(gtk::Align::Center);
            shelf.append(&label(&t("Hidden", &[]), "heading"));
            let row = gtk::Box::new(gtk::Orientation::Horizontal, SPACE);
            for win in &desk.hidden {
                let (name, icon) = names.of(&win.app);
                let strip = strip(&win.title, icon.as_ref(), KEPT.0);
                strip.set_halign(gtk::Align::Center);
                let button = button(win, &name, KEPT, &strip);
                button.add_css_class("kept");
                view.hear(&button, win.id, heard);
                row.append(&button);
            }
            let scrolled = gtk::ScrolledWindow::builder()
                .child(&row)
                .vscrollbar_policy(gtk::PolicyType::Never)
                .overlay_scrolling(false)
                .propagate_natural_width(true)
                .build();
            if desk.hidden.len() as i32 * (KEPT.0 + SPACE) - SPACE > wide {
                scrolled.set_size_request(-1, KEPT.1 + BAR);
            }
            shelf.append(&scrolled);
            inside.append(&shelf);
            view.shelf = Some((scrolled, row));
        }
        let info = gtk::Box::new(gtk::Orientation::Vertical, 8);
        info.append(&view.heading);
        info.append(&view.detail);
        inside.append(&info);
        whole.append(&inside);
        whole.append(hints().widget());
        view.air.set_can_target(false);
        view.root.set_child(Some(&whole));
        view.root.add_overlay(&view.air);
        view
    }

    fn hear(&mut self, button: &gtk::Button, id: i64, heard: &Heard) {
        let heard = Rc::clone(heard);
        button.connect_clicked(move |_| heard(Act::Go(id)));
        self.boxes.push((id, button.clone()));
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
        for (win, area, floats) in spread(space, wide, high) {
            let (app, icon) = names.of(&win.app);
            let button = window(win, &app, icon.as_ref(), (area.width, area.height));
            if floats {
                button.add_css_class("floats");
            }
            self.hear(&button, win.id, heard);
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
        let cell = gtk::Box::new(gtk::Orientation::Vertical, 8);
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

    fn fresh(&mut self, target: Target, size: (i32, i32), heard: &Heard) -> gtk::Box {
        let button = gtk::Button::new();
        button.set_child(Some(&gtk::Label::new(Some("+"))));
        button.add_css_class("fresh");
        button.set_focusable(false);
        button.set_size_request(size.0, size.1);
        let name = t("New workspace", &[]);
        button.update_property(&[gtk::accessible::Property::Label(&name)]);
        let (heard, aim) = (Rc::clone(heard), target.clone());
        button.connect_clicked(move |_| heard(Act::Visit(aim.clone())));
        let cell = gtk::Box::new(gtk::Orientation::Vertical, 8);
        cell.append(&button);
        let caption = label(&name, "heading");
        caption.set_height_request(CAPTION - 8);
        cell.append(&caption);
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
        self.search.set_text(filter);
        for (id, button) in &self.boxes {
            set(button, "chosen", Some(*id) == chosen);
            set(button, "dim", !shown.contains(id));
        }
        self.heading.set_text(heading);
        self.detail.set_text(detail);
        self.reveal(chosen);
    }

    fn reveal(&self, chosen: Option<i64>) {
        let Some((scrolled, row)) = &self.shelf else {
            return;
        };
        let found = self.boxes.iter().find(|(id, _)| Some(*id) == chosen);
        let Some((_, button)) = found.filter(|(_, button)| button.is_ancestor(row)) else {
            return;
        };
        let Some(bounds) = button.compute_bounds(row) else {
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
            .find(|(_, button)| {
                &widget == button.upcast_ref::<gtk::Widget>() || widget.is_ancestor(button)
            })
            .map(|(id, _)| *id)
    }

    pub fn target_at(&self, x: f64, y: f64) -> Option<Target> {
        let point = graphene::Point::new(x as f32, y as f32);
        self.cells
            .iter()
            .find(|(_, cell)| {
                cell.compute_bounds(&self.root)
                    .is_some_and(|bounds| bounds.contains_point(&point))
            })
            .map(|(target, _)| target.clone())
    }

    pub fn lift(&self, id: i64, title: &str, icon: Option<&gio::Icon>) {
        let carried = strip(title, icon, CARRIED);
        carried.add_css_class("carried");
        carried.set_size_request(CARRIED, -1);
        self.air.put(&carried, 0.0, 0.0);
        self.root.add_css_class("carrying");
        for (each, button) in &self.boxes {
            set(button, "lifted", *each == id);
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
        for (_, button) in &self.boxes {
            button.remove_css_class("lifted");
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
