use std::cell::Cell;
use std::rc::Rc;

use desktop_shared::Sizes;
use desktop_shared::search::Search;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, glib, graphene, pango};
use solanum_common::look::{Hints, Slide, Stops};
use solanum_common::words::t;

use crate::card::{Card, Faces, Names, Told};
use crate::desk::{Area, Desk, Space, Win};

const SMALL: f64 = 72.0;
const PART: i32 = 16;
const NUMBER: i32 = 32;
const SPACE: i32 = 8;
const GAP: i32 = 4;
const LEAST: i32 = 28;
const KEPT: (i32, i32) = (160, 24);
const BAR: i32 = 12;
const LONGEST: i32 = 24;
const HAND: f64 = 12.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Number(i32),
    Name(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    Win(i64),
    Empty(String),
    Fresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marked {
    Nothing,
    Win,
    Empty,
    Fresh,
}

pub enum Act {
    Go(i64),
    Visit(Target),
    Search(String),
}

pub type Heard = Rc<dyn Fn(Act)>;

struct Place {
    target: Target,
    spot: Option<Spot>,
    screen: gtk::Widget,
    name: gtk::Label,
    whole: gtk::Box,
}

struct Shown {
    id: i64,
    button: gtk::Button,
    around: gtk::Widget,
}

pub struct View {
    pub root: gtk::Overlay,
    pub columns: usize,
    climbs: bool,
    sizes: Sizes,
    search: Search,
    nothing: gtk::Label,
    faces: Faces,
    heading: gtk::Label,
    title: gtk::Label,
    detail: gtk::Label,
    hints: Hints,
    told: Cell<Option<(Marked, &'static str)>>,
    boxes: Vec<Shown>,
    places: Vec<Place>,
    slide: Slide,
    seen: Rc<glib::WeakRef<gtk::Widget>>,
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

struct Laid<'a> {
    win: &'a Win,
    area: Area,
    floats: bool,
    card: Card,
}

fn shape(space: &Space, (width, height): (i32, i32)) -> (i32, i32) {
    let own = ratio(space.screen);
    let tall = (f64::from(width) / own).round() as i32;
    if tall <= height {
        (width, tall)
    } else {
        ((f64::from(height) * own).round() as i32, height)
    }
}

fn spread<'a>(space: &'a Space, (wide, high): (i32, i32), names: &mut Names) -> Vec<Laid<'a>> {
    let room = Area {
        x: SPACE,
        y: SPACE,
        width: (wide - 2 * SPACE).max(0),
        height: (high - 2 * SPACE).max(0),
    };
    let tiled = space.tiles.iter().flat_map(|tiles| tiles.lay(room, SPACE));
    let floating = space.floats.iter().flat_map(|(area, tile)| {
        let own = within(*area, space.screen, room);
        tile.lay(own, SPACE)
    });
    let tiled = tiled.map(|(id, area)| (id, area, false));
    let placed: Vec<_> = tiled
        .chain(floating.map(|(id, area)| (id, area, true)))
        .collect();
    let areas: Vec<Area> = placed.iter().map(|(_, area, _)| *area).collect();
    let laid = placed.into_iter().enumerate();
    let laid = laid.filter_map(|(at, (id, area, floats))| {
        let win = space.windows.iter().find(|win| win.id == id)?;
        let card = Card::new(names.of(win), area, &areas[at + 1..]);
        Some(Laid {
            win,
            area,
            floats,
            card,
        })
    });
    laid.collect()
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

pub fn place(win: &Win, desk: &Desk) -> String {
    match desk.space_of(win.id) {
        Some(space) if desk.several() => t("Workspace %s on %s", &[&space.name, &space.output]),
        Some(space) => t("Workspace %s", &[&space.name]),
        None => t("Hidden", &[]),
    }
}

fn button(card: &Card, place: &str, size: (i32, i32)) -> gtk::Button {
    let Told { app, title } = &card.told;
    let (said, about) = match title.is_empty() {
        true => (app, place.to_string()),
        false => (title, format!("{app} · {place}")),
    };
    let inside = gtk::Overlay::new();
    inside.add_overlay(&card.root);
    let button = gtk::Button::new();
    button.add_css_class("window");
    button.set_size_request(size.0, size.1);
    button.set_overflow(gtk::Overflow::Hidden);
    button.set_child(Some(&inside));
    button.update_property(&[
        gtk::accessible::Property::Label(said),
        gtk::accessible::Property::Description(&about),
    ]);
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
        let (gap, air) = if sizes.tight { (16, 4) } else { (32, 36) };
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let inside = gtk::Box::new(gtk::Orientation::Vertical, PART);
        inside.add_css_class("overview");
        inside.set_vexpand(true);
        let typed = Rc::clone(heard);
        let search = Search::default();
        search.on_typed(move |text| typed(Act::Search(text.to_string())));
        search.widget().set_halign(gtk::Align::Center);
        let wide = search.widget().measure(gtk::Orientation::Horizontal, -1).1;
        let nothing = line("", "nothing");
        nothing.set_halign(gtk::Align::Start);
        nothing.set_valign(gtk::Align::Center);
        nothing.set_margin_start((screen.width + wide) / 2 + PART);
        nothing.set_margin_end(sizes.margin);
        nothing.set_margin_bottom(2);
        let top = gtk::Overlay::new();
        top.set_child(Some(search.widget()));
        top.add_overlay(&nothing);
        inside.append(&top);
        let content = gtk::Box::new(gtk::Orientation::Vertical, PART);
        content.add_css_class("cells");
        let detail = line("", "detail");
        let mut view = View {
            root: gtk::Overlay::new(),
            columns: 1,
            climbs: true,
            sizes,
            search,
            nothing,
            faces: Faces::new(sizes, &detail),
            heading: line("", "title"),
            title: line("", "detail"),
            detail,
            hints: Hints::new(),
            told: Cell::default(),
            boxes: Vec::new(),
            places: Vec::new(),
            slide: Slide::new(&content),
            seen: Rc::default(),
            air: gtk::Fixed::new(),
        };
        inside.append(view.slide.widget());
        inside.append(&view.info());
        whole.append(&inside);
        let hints = view.hints.widget();
        whole.append(hints);
        view.tell(Marked::Win, "close");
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
        let mut taken = tall(&whole, screen.width) + air;
        let shelf = view.shelve(desk, names, room, heard);
        if let Some(shelf) = &shelf {
            content.append(shelf);
            taken += tall(shelf, room) + PART;
        }
        let caption = SPACE + NUMBER.max(tall(&view.heading, -1));
        let count = desk.spaces.len() as i32 + 1;
        let room = (room, screen.height - taken);
        let (columns, width) = fit(count, room, gap, caption, ratio);
        let height = (f64::from(width) / ratio).round() as i32;
        view.columns = columns as usize;
        view.climbs = count > columns || shelf.is_some();
        view.told.set(None);
        let cells = view.cells(desk, (width, height), caption, names, heard);
        let rows = cells.chunks(view.columns).map(|cells| {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, gap);
            row.set_halign(gtk::Align::Center);
            for cell in cells {
                row.append(cell);
            }
            row
        });
        let rows: Vec<gtk::Box> = rows.collect();
        let grid = gtk::Box::new(gtk::Orientation::Vertical, gap);
        grid.set_vexpand(true);
        grid.set_valign(gtk::Align::Center);
        for row in &rows {
            grid.append(row);
        }
        content.prepend(&grid);
        view.stop(rows.into_iter().chain(shelf));
        view
    }

    fn tell(&self, marked: Marked, esc: &'static str) {
        let now = Some((marked, esc));
        if self.told.replace(now) == now {
            return;
        }
        let ways = match self.climbs {
            true => "Left Right Up Down",
            false => "Left Right",
        };
        let enter = match marked {
            Marked::Fresh => t("open it", &[]),
            _ => t("go to it", &[]),
        };
        let own: [(&str, &str); 3] = [
            (ways, &t("move", &[])),
            ("Enter", &enter),
            ("Ctrl 1…0", &t("move it to a workspace", &[])),
        ];
        let own: &[(&str, &str)] = match marked {
            Marked::Nothing => &[],
            Marked::Win => &own,
            Marked::Empty | Marked::Fresh => &own[..2],
        };
        self.hints.tell(own, &[("Esc", &t(esc, &[]))]);
    }

    fn info(&self) -> gtk::Box {
        let info = if self.sizes.tight {
            gtk::Box::new(gtk::Orientation::Horizontal, PART)
        } else {
            gtk::Box::new(gtk::Orientation::Vertical, SPACE)
        };
        info.add_css_class("info");
        let about = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        about.append(&self.title);
        about.append(&self.detail);
        about.set_halign(gtk::Align::Center);
        info.append(&self.heading);
        info.append(&about);
        if self.sizes.tight {
            for each in [self.heading.upcast_ref::<gtk::Widget>(), about.upcast_ref()] {
                each.set_valign(gtk::Align::BaselineFill);
            }
            info.set_halign(gtk::Align::Center);
        }
        info
    }

    fn cells(
        &mut self,
        desk: &Desk,
        size: (i32, i32),
        caption: i32,
        names: &mut Names,
        heard: &Heard,
    ) -> Vec<gtk::Box> {
        let laid = desk.spaces.iter().map(|space| {
            let own = shape(space, size);
            (own, spread(space, own, names))
        });
        let laid: Vec<((i32, i32), Vec<Laid>)> = laid.collect();
        let cards = laid.iter().map(|(_, laid)| {
            let cards = laid.iter().map(|laid| &laid.card);
            cards.collect()
        });
        self.faces.fit(&cards.collect::<Vec<Vec<&Card>>>());
        let cells = desk.spaces.iter().zip(laid);
        let cells =
            cells.map(|(space, (own, laid))| self.cell(space, size, own, laid, desk, heard));
        let mut cells: Vec<gtk::Box> = cells.collect();
        cells.push(self.fresh(Target::Number(desk.fresh()), size, caption, heard));
        cells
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
        let own = Area {
            width: size.0,
            height: size.1,
            ..Area::default()
        };
        let cards = desk.hidden.iter();
        let cards = cards.map(|win| Card::new(names.of(win), own, &[]));
        let cards: Vec<Card> = cards.collect();
        self.faces.fit(&[cards.iter().collect()]);
        for (win, card) in desk.hidden.iter().zip(&cards) {
            let button = button(card, &place(win, desk), size);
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
        (width, height): (i32, i32),
        (wide, high): (i32, i32),
        laid: Vec<Laid>,
        desk: &Desk,
        heard: &Heard,
    ) -> gtk::Box {
        let screen = gtk::Fixed::builder()
            .accessible_role(gtk::AccessibleRole::Group)
            .build();
        screen.set_size_request(wide, high);
        screen.set_halign(gtk::Align::Center);
        screen.set_valign(gtk::Align::Center);
        screen.add_css_class("screen");
        let empty = space.windows.is_empty();
        screen.set_focusable(empty);
        let name = match empty {
            true => t("Workspace %s, empty", &[&space.name]),
            false => t("Workspace %s", &[&space.name]),
        };
        screen.update_property(&[gtk::accessible::Property::Label(&name)]);
        let cell = gtk::Box::new(gtk::Orientation::Vertical, SPACE);
        for Laid {
            win,
            area,
            floats,
            card,
        } in laid
        {
            let size = (area.width, area.height);
            let button = button(&card, &place(win, desk), size);
            if floats {
                button.add_css_class("floats");
            }
            if self.faces.whole(size) {
                button.add_css_class("whole");
            }
            self.hear(&button, win.id, &cell, heard);
            screen.put(&button, f64::from(area.x), f64::from(area.y));
        }
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.set_size_request(width, height);
        frame.append(&screen);
        let caption = if desk.several() {
            format!("{} · {}", space.name, space.output)
        } else {
            space.name.clone()
        };
        cell.append(&frame);
        let number = line(&caption, "title");
        number.add_css_class("number");
        number.set_halign(gtk::Align::Center);
        if space.focused {
            number.add_css_class("here");
        }
        cell.append(&number);
        self.places.push(Place {
            target: Target::Name(space.name.clone()),
            spot: empty.then(|| Spot::Empty(space.name.clone())),
            screen: screen.upcast(),
            name: number,
            whole: cell.clone(),
        });
        cell
    }

    fn fresh(&mut self, target: Target, size: (i32, i32), caption: i32, heard: &Heard) -> gtk::Box {
        let button = gtk::Button::new();
        button.set_child(Some(&gtk::Label::new(Some("+"))));
        button.add_css_class("fresh");
        button.set_size_request(size.0, size.1);
        let name = t("New workspace", &[]);
        button.update_property(&[gtk::accessible::Property::Label(&name)]);
        let (heard, aim) = (Rc::clone(heard), target.clone());
        button.connect_clicked(move |_| heard(Act::Visit(aim.clone())));
        let cell = gtk::Box::new(gtk::Orientation::Vertical, SPACE);
        cell.append(&button);
        let words = self.heading.create_pango_layout(Some(&name));
        let fits = words.pixel_size().0 <= size.0;
        let words = label(if fits { &name } else { "" }, "title");
        words.add_css_class("quiet");
        words.set_halign(gtk::Align::Center);
        words.set_height_request(caption - SPACE);
        cell.append(&words);
        self.places.push(Place {
            target,
            spot: Some(Spot::Fresh),
            screen: button.upcast(),
            name: words,
            whole: cell.clone(),
        });
        cell
    }

    pub fn mark(
        &self,
        chosen: Option<&Spot>,
        shown: &[Spot],
        filter: &str,
        [heading, title, detail]: [&str; 3],
    ) {
        self.search.show(filter);
        for each in &self.boxes {
            let spot = Spot::Win(each.id);
            set(&each.button, "chosen", Some(&spot) == chosen);
            set(&each.button, "dim", !shown.contains(&spot));
        }
        let mut heading = heading;
        for each in &self.places {
            let own = each.spot.as_ref().filter(|spot| chosen == Some(*spot));
            set(&each.screen, "chosen", own.is_some());
            let named = own.is_some() && !each.name.text().is_empty();
            set(&each.name, "marked", named);
            if named && each.name.text() == heading {
                heading = "";
            }
        }
        self.heading.set_text(heading);
        self.title.set_text(title);
        self.title.set_visible(!title.is_empty());
        let detail = match title.is_empty() {
            true => detail.to_string(),
            false => format!("· {detail}"),
        };
        self.detail.set_text(&detail);
        if let Some(about) = self.detail.parent().filter(|_| self.sizes.tight) {
            about.set_visible(!detail.is_empty());
        }
        let nothing = match chosen {
            None => t("Nothing matches %s", &[&filter]),
            Some(_) => String::new(),
        };
        self.nothing.set_text(&nothing);
        let carrying = self.root.has_css_class("carrying");
        let esc = if carrying {
            "cancel"
        } else if filter.is_empty() {
            "close"
        } else {
            "clear"
        };
        let marked = match chosen.filter(|_| !carrying) {
            None => Marked::Nothing,
            Some(Spot::Win(_)) => Marked::Win,
            Some(Spot::Empty(_)) => Marked::Empty,
            Some(Spot::Fresh) => Marked::Fresh,
        };
        self.tell(marked, esc);
        let found: Option<(&gtk::Widget, &gtk::Widget)> = match chosen {
            Some(Spot::Win(id)) => {
                let found = self.boxes.iter().find(|each| each.id == *id);
                found.map(|each| (each.button.upcast_ref(), &each.around))
            }
            chosen => {
                let mut places = self.places.iter().filter(|each| each.spot.is_some());
                let found = places.find(|each| each.spot.as_ref() == chosen);
                found.map(|each| (&each.screen, each.whole.upcast_ref()))
            }
        };
        self.seen.set(found.map(|(_, around)| around));
        if let Some((own, around)) = found {
            own.grab_focus();
            let around = self.slide.span(around);
            if let Some((around, own)) = around.zip(self.slide.span(own)) {
                self.slide.see(around, own);
            }
            return;
        }
        if let Some(window) = self.root.root().and_downcast::<gtk::Window>() {
            GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        }
        let said = format!("{nothing}. {}", t("Press Esc to clear the search", &[]));
        self.root
            .announce(&said, gtk::AccessibleAnnouncementPriority::Medium);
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
        if !holds(self.slide.widget().upcast_ref()) {
            return None;
        }
        let place = self
            .places
            .iter()
            .find(|each| holds(each.whole.upcast_ref()));
        place.map(|place| place.target.clone())
    }

    pub fn lift(&self, id: i64, app: &str) {
        let carried = line(app, "title");
        carried.set_width_chars(LONGEST.min(app.chars().count() as i32));
        carried.add_css_class("carried");
        self.air.put(&carried, 0.0, 0.0);
        self.root.add_css_class("carrying");
        self.tell(Marked::Nothing, "cancel");
        for each in &self.boxes {
            set(&each.button, "lifted", each.id == id);
        }
    }

    pub fn carry(&self, target: Option<&Target>, x: f64, y: f64) {
        if let Some(carried) = self.air.first_child() {
            self.air.move_(&carried, x + HAND, y + HAND);
        }
        for place in &self.places {
            set(&place.screen, "aimed", Some(&place.target) == target);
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
        for place in &self.places {
            place.screen.remove_css_class("aimed");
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
