use std::cell::{Cell, RefCell};
use std::rc::Rc;

use desktop_shared::chord::{self, Heard};
use desktop_shared::search::Search;
use desktop_shared::{Sizes, events};
use solanum_common::log;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib, pango};
use solanum_common::look::{self, Hints, Layer};
use solanum_common::sway::ipc::WorkspaceChange;
use solanum_common::sway::{self, Binding, Event, EventType, Fallible, Sway};
use solanum_common::words::t;

use crate::board::{Board, spoken};
use crate::change::{self, Kept};
use crate::groups;

const LIST: i32 = 560;
const BESIDE: i32 = 200;
const BOARD: i32 = 500;
const BAR: i32 = 12;
const GAP: i32 = 32;
const TOP: i32 = 84;
const NAME: i32 = 32;
const TITLE: i32 = 38;
const TEXT: i32 = 63;
const AHEAD: f64 = 36.0;

struct Item {
    binding: Binding,
    group: usize,
    text: String,
}

pub struct Sheet {
    window: gtk::ApplicationWindow,
    sway: RefCell<Sway>,
    items: Vec<Item>,
    rows: Vec<(usize, gtk::ListBoxRow)>,
    headers: Vec<(usize, gtk::ListBoxRow)>,
    filter: RefCell<String>,
    shown: RefCell<Vec<(usize, gtk::ListBoxRow)>>,
    chosen: Cell<Option<usize>>,
    listening: Cell<Option<usize>>,
    list: gtk::ListBox,
    nothing: gtk::Label,
    scrolled: gtk::ScrolledWindow,
    search: Search,
    count: gtk::Label,
    name: gtk::Label,
    command: gtk::Label,
    locked: gtk::Label,
    board: Board,
    hints: Hints,
    told: Cell<Option<(bool, &'static str)>>,
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label
}

fn keys(chord: &str) -> gtk::Box {
    let keys = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let mut parts = chord.split('+').peekable();
    while let Some(part) = parts.next() {
        let key = label(part, "key");
        if parts.peek().is_some() {
            key.add_css_class("held");
        }
        keys.append(&key);
    }
    keys
}

fn row(item: &Item) -> gtk::ListBoxRow {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let name = gtk::Label::new(Some(&item.binding.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_max_width_chars(NAME);
    name.set_ellipsize(pango::EllipsizeMode::End);
    line.append(&name);
    line.append(&keys(&spoken(&item.binding.chord)));
    let row = gtk::ListBoxRow::new();
    row.set_child(Some(&line));
    row.update_property(&[
        gtk::accessible::Property::Label(&item.binding.name),
        gtk::accessible::Property::Description(&spoken(&item.binding.chord)),
    ]);
    row
}

fn header(group: usize) -> gtk::ListBoxRow {
    let name = label(&groups::name(group), "heading");
    name.set_xalign(0.0);
    let row = gtk::ListBoxRow::builder()
        .selectable(false)
        .activatable(false)
        .child(&name)
        .build();
    row.add_css_class("group");
    row
}

fn size(sway: &mut Sway) -> (i32, i32) {
    let outputs = sway.outputs().unwrap_or_default();
    let output = outputs.iter().find(|output| output.focused);
    output.map_or((1280, 720), |output| {
        (output.rect.width, output.rect.height)
    })
}

fn edges(list: &gtk::ListBox, scrolled: &gtk::ScrolledWindow) -> gtk::DrawingArea {
    let edges = gtk::DrawingArea::new();
    edges.add_css_class("edges");
    edges.set_can_target(false);
    edges.set_margin_end(BAR);
    let along = scrolled.vadjustment();
    let list = list.downgrade();
    let place = along.clone();
    edges.set_draw_func(move |edges, picture, wide, high| {
        let Some(list) = list.upgrade() else {
            return;
        };
        let (top, foot) = (place.value(), place.value() + f64::from(high));
        let row = |at: f64| {
            let row = list.row_at_y(at as i32)?;
            let bounds = row.compute_bounds(&list)?;
            let from = f64::from(bounds.y());
            Some((from, from + f64::from(bounds.height())))
        };
        let colour = edges.color();
        picture.set_source_color(&colour);
        if let Some((_, end)) = row(top).filter(|(from, _)| *from < top) {
            picture.rectangle(0.0, 0.0, f64::from(wide), end - top);
        }
        if let Some((from, _)) = row(foot - 1.0).filter(|(_, end)| *end > foot) {
            picture.rectangle(0.0, from - top, f64::from(wide), foot - from);
        }
        let _ = picture.fill();
    });
    let weak = edges.downgrade();
    let redraw = move |_: &gtk::Adjustment| {
        if let Some(edges) = weak.upgrade() {
            edges.queue_draw();
        }
    };
    along.connect_value_changed(redraw.clone());
    along.connect_changed(redraw);
    edges
}

fn beside(board: &Board, words: [&gtk::Label; 3], free: i32) -> gtk::Box {
    let side = gtk::Box::new(gtk::Orientation::Vertical, 16);
    side.set_valign(gtk::Align::Start);
    side.set_margin_top(TOP);
    side.set_margin_start(GAP.max(free / 2));
    side.append(&board.root);
    for (each, most) in words.into_iter().zip([TITLE, TEXT, TEXT]) {
        each.set_wrap(true);
        each.set_wrap_mode(pango::WrapMode::WordChar);
        each.set_max_width_chars(most);
        side.append(each);
    }
    side
}

fn below([name, command, locked]: [&gtk::Label; 3]) -> gtk::Box {
    let side = gtk::Box::new(gtk::Orientation::Vertical, 4);
    side.add_css_class("below");
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    for each in [name, command, locked] {
        each.set_ellipsize(pango::EllipsizeMode::End);
    }
    line.append(name);
    line.append(command);
    side.append(&line);
    side.append(locked);
    side
}

fn left(event: &Event) -> bool {
    match event {
        Event::Mode(mode) => mode.change != change::MODE,
        Event::Workspace(workspace) => workspace.change == WorkspaceChange::Reload,
        _ => false,
    }
}

impl Sheet {
    pub fn open(app: &gtk::Application) -> Fallible<Rc<Sheet>> {
        let mut sway = Sway::connect()?;
        let items: Vec<Item> = sway::bindings()
            .into_iter()
            .map(|binding| {
                let group = groups::group(&binding);
                let text = format!(
                    "{} {} {} {}",
                    binding.chord,
                    spoken(&binding.chord),
                    binding.name,
                    groups::name(group)
                );
                Item {
                    binding,
                    group,
                    text: text.to_lowercase(),
                }
            })
            .collect();
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Keys", &[])));
        look::layer(&window, Layer::Overlay, None);
        let (across, high) = size(&mut sway);
        let sizes = Sizes::on(high);
        let room = across - 2 * sizes.margin - BAR;
        let free = room - sizes.text(LIST) - GAP;
        let narrow = free < sizes.text(BESIDE);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("sheet");
        root.set_vexpand(true);
        let left = gtk::Box::new(gtk::Orientation::Vertical, 16);
        left.set_hexpand(false);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        top.add_css_class("top");
        top.append(&label(&t("Keys", &[]), "title"));
        let search = Search::default();
        search.widget().set_valign(gtk::Align::Center);
        top.append(search.widget());
        let count = label("", "detail");
        count.set_hexpand(true);
        count.set_xalign(1.0);
        top.append(&count);
        left.append(&top);
        let wide = if narrow { room } else { sizes.text(LIST) };
        let list = gtk::ListBox::new();
        list.add_css_class("keys");
        list.set_halign(gtk::Align::Start);
        list.set_size_request(wide, -1);
        list.set_activate_on_single_click(false);
        let nothing = label("", "help");
        nothing.set_xalign(0.0);
        nothing.set_valign(gtk::Align::Start);
        nothing.set_wrap(true);
        nothing.set_max_width_chars(NAME);
        list.set_placeholder(Some(&nothing));
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|at| items[*at].group);
        let (mut rows, mut headers) = (Vec::new(), Vec::new());
        for at in order {
            let group = items[at].group;
            if headers.last().is_none_or(|(last, _)| *last != group) {
                let header = header(group);
                list.append(&header);
                headers.push((group, header));
            }
            let row = row(&items[at]);
            list.append(&row);
            rows.push((at, row));
        }
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .overlay_scrolling(false)
            .build();
        scrolled.set_size_request(wide + BAR, -1);
        let whole = gtk::Overlay::new();
        whole.set_child(Some(&scrolled));
        whole.add_overlay(&edges(&list, &scrolled));
        left.append(&whole);
        root.append(&left);
        let board = Board::build(sizes);
        let free = room + sizes.margin - wide - Board::wide(sizes);
        let shown = free >= 2 * GAP && high >= sizes.text(BOARD);
        board.root.set_visible(shown);
        let name = label("", if narrow { "name" } else { "title" });
        let command = label("", "code");
        let locked = label("", "hint");
        let words = [&name, &command, &locked];
        for each in words {
            each.set_xalign(0.0);
        }
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        if sizes.tight {
            whole.add_css_class("tight");
        }
        whole.append(&root);
        if narrow {
            whole.append(&below(words));
        } else {
            root.append(&beside(&board, words, free));
        }
        let hints = Hints::new();
        whole.append(hints.widget());
        window.set_child(Some(&whole));
        let sheet = Rc::new(Sheet {
            window,
            sway: RefCell::new(sway),
            items,
            rows,
            headers,
            filter: RefCell::default(),
            shown: RefCell::default(),
            chosen: Cell::new(None),
            listening: Cell::new(None),
            list,
            nothing,
            scrolled,
            search,
            count,
            name,
            command,
            locked,
            board,
            hints,
            told: Cell::default(),
        });
        sheet.listen();
        sheet.follow();
        sheet.fill();
        sheet.window.present();
        Ok(sheet)
    }

    fn listen(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, state| match weak.upgrade() {
            Some(sheet) => sheet.key(key, code, state),
            None => glib::Propagation::Proceed,
        });
        self.window.add_controller(keys);
        let weak = Rc::downgrade(self);
        self.search.on_typed(move |text| {
            if let Some(sheet) = weak.upgrade() {
                sheet.leave();
                sheet.filter.replace(text.to_string());
                sheet.fill();
            }
        });
        let weak = Rc::downgrade(self);
        self.list.connect_row_selected(move |_, row| {
            let Some(sheet) = weak.upgrade() else {
                return;
            };
            let at = row.and_then(|row| {
                let shown = sheet.shown.borrow();
                shown
                    .iter()
                    .find(|(_, each)| each == row)
                    .map(|(at, _)| *at)
            });
            if at.is_some() && at != sheet.chosen.get() {
                sheet.leave();
                sheet.choose(at);
            }
        });
        let weak = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, _| {
            if let Some(sheet) = weak.upgrade() {
                sheet.run();
            }
        });
    }

    fn follow(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let kinds = [EventType::Mode, EventType::Workspace];
        let heard = events::follow(&self.sway.borrow(), &kinds, left, move |_| {
            if let Some(sheet) = weak.upgrade() {
                sheet.ended();
            }
        });
        if let Err(error) = heard {
            log::warn(format_args!("Sway's modes couldn't be followed: {error}"));
        }
    }

    fn ended(&self) {
        if self.listening.get().is_none() {
            return;
        }
        let mode = self.sway.borrow_mut().connection().get_binding_state();
        if mode.is_ok_and(|mode| mode == change::MODE) {
            return;
        }
        self.listening.set(None);
        self.choose(self.chosen.get());
    }

    fn fill(&self) {
        let filter = self.filter.borrow().to_lowercase();
        let words: Vec<&str> = filter.split_whitespace().collect();
        let mut shown = Vec::new();
        for (at, row) in &self.rows {
            let fits = words.iter().all(|word| self.items[*at].text.contains(word));
            row.set_visible(fits);
            if fits {
                shown.push((*at, row.clone()));
            }
        }
        for (group, header) in &self.headers {
            header.set_visible(shown.iter().any(|(at, _)| self.items[*at].group == *group));
        }
        let chosen = self
            .chosen
            .get()
            .filter(|at| shown.iter().any(|(each, _)| each == at))
            .or_else(|| shown.first().map(|(at, _)| *at));
        *self.shown.borrow_mut() = shown;
        self.search.show(&self.filter.borrow());
        self.choose(chosen);
    }

    fn tell(&self) {
        let (own, esc) = if self.listening.get().is_some() {
            (false, "cancel")
        } else if self.filter.borrow().is_empty() {
            (self.chosen.get().is_some(), "close")
        } else {
            (self.chosen.get().is_some(), "clear")
        };
        let now = Some((own, esc));
        if self.told.replace(now) == now {
            return;
        }
        let keys = [
            ("Up Down", &*t("move", &[])),
            ("PgUp PgDn", &t("group", &[])),
            ("Enter", &t("run it", &[])),
            ("F2", &t("change keys", &[])),
        ];
        let own = if own { keys.as_slice() } else { &[] };
        self.hints.tell(own, &[("Esc", &t(esc, &[]))]);
    }

    fn choose(&self, at: Option<usize>) {
        self.chosen.set(at);
        self.tell();
        let shown = self.shown.borrow();
        let found = at.and_then(|at| shown.iter().find(|(each, _)| *each == at));
        let Some((at, row)) = found else {
            self.list.select_row(None::<&gtk::ListBoxRow>);
            let filter = self.filter.borrow();
            self.nothing.set_text(&if filter.is_empty() {
                t("No keys are set", &[])
            } else {
                t(
                    "Nothing matches %s. Press Esc to clear the search",
                    &[&*filter],
                )
            });
            for each in [&self.name, &self.command, &self.locked, &self.count] {
                each.set_text("");
            }
            self.board.show("");
            return;
        };
        let place = shown.iter().position(|(each, _)| each == at).unwrap_or(0) + 1;
        self.count.set_text(&t("%d of %d", &[&place, &shown.len()]));
        self.list.select_row(Some(row));
        row.grab_focus();
        self.reveal(row);
        let binding = &self.items[*at].binding;
        self.name.set_text(&binding.name);
        self.command.set_text(&binding.command);
        self.locked.set_text(&if binding.locked {
            t("Works on the lock screen too", &[])
        } else {
            String::new()
        });
        self.board.show(&binding.chord);
    }

    fn reveal(&self, row: &gtk::ListBoxRow) {
        let Some(bounds) = row.compute_bounds(&self.list) else {
            return;
        };
        let adjustment = self.scrolled.vadjustment();
        let top = f64::from(bounds.y()) - AHEAD;
        let bottom = f64::from(bounds.y() + bounds.height()) + AHEAD;
        let (value, page) = (adjustment.value(), adjustment.page_size());
        if top < value {
            adjustment.set_value(top);
        } else if bottom > value + page {
            adjustment.set_value(bottom - page);
        }
    }

    fn jump(&self, on: bool) {
        let next = {
            let shown = self.shown.borrow();
            let group = |at: usize| self.items[shown[at].0].group;
            let now = self
                .chosen
                .get()
                .and_then(|at| shown.iter().position(|(each, _)| *each == at));
            let Some(now) = now else {
                return;
            };
            let begins = |at: &usize| *at == 0 || group(at - 1) != group(*at);
            let found = match on {
                true => (now + 1..shown.len()).find(begins),
                false => (0..now).rev().find(begins),
            };
            shown[found.unwrap_or(now)].0
        };
        self.choose(Some(next));
    }

    fn step(&self, by: isize) {
        let next = {
            let shown = self.shown.borrow();
            let Some(last) = shown.len().checked_sub(1) else {
                return;
            };
            let at = self
                .chosen
                .get()
                .and_then(|at| shown.iter().position(|(each, _)| *each == at))
                .unwrap_or(0);
            shown[at.saturating_add_signed(by).min(last)].0
        };
        self.choose(Some(next));
    }

    fn key(&self, key: gdk::Key, code: u32, state: gdk::ModifierType) -> glib::Propagation {
        if let Some(at) = self.listening.get() {
            match chord::heard(&WidgetExt::display(&self.window), key, code, state) {
                Heard::Wait => {}
                Heard::Cancel => self.stop(),
                Heard::Bare => self
                    .locked
                    .set_text(&t("Hold Super, Ctrl or Alt with it", &[])),
                Heard::Chord(chord) => self.take(at, &chord, code),
            }
            return glib::Propagation::Stop;
        }
        let held = gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK
            | gdk::ModifierType::META_MASK;
        match key {
            gdk::Key::Up => self.step(-1),
            gdk::Key::Down => self.step(1),
            gdk::Key::Page_Up => self.jump(false),
            gdk::Key::Page_Down => self.jump(true),
            gdk::Key::Home => self.step(isize::MIN),
            gdk::Key::End => self.step(isize::MAX),
            gdk::Key::Return | gdk::Key::KP_Enter => self.run(),
            gdk::Key::F2 => self.change(),
            gdk::Key::Escape if !self.filter.borrow().is_empty() => {
                self.filter.borrow_mut().clear();
                self.fill();
            }
            gdk::Key::Escape => self.close(),
            gdk::Key::BackSpace => {
                self.filter.borrow_mut().pop();
                self.fill();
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
                self.fill();
            }
        }
        glib::Propagation::Stop
    }

    fn run(&self) {
        let Some(at) = self.chosen.get() else {
            return;
        };
        let command = &self.items[at].binding.command;
        if command.is_empty() {
            return;
        }
        if let Err(error) = self.sway.borrow_mut().run(command) {
            log::warn(format_args!("{command}: {error}"));
        }
        self.close();
    }

    fn mode(&self, mode: &str) {
        if let Err(error) = self.sway.borrow_mut().run(&format!("mode {mode}")) {
            log::warn(format_args!("mode {mode}: {error}"));
        }
    }

    fn change(&self) {
        let Some(at) = self.chosen.get() else {
            return;
        };
        let item = &self.items[at];
        if groups::pointer(item.group) || item.binding.command.is_empty() {
            self.locked
                .set_text(&t("Only keys on the keyboard change here", &[]));
            return;
        }
        if item.binding.command == "mode default" {
            self.locked
                .set_text(&t("Keys that leave a mode don't change here", &[]));
            return;
        }
        self.mode(change::MODE);
        self.listening.set(Some(at));
        let kept = change::kept(&item.binding).map(|kept| match kept {
            Kept::Mode => t("Keys inside a mode don't change here", &[]),
            Kept::Late(file) => t(
                "Sway reads %s after your keys file, so this key doesn't change here",
                &[&file],
            ),
        });
        if let Some(kept) = kept {
            self.leave();
            self.locked.set_text(&kept);
            return;
        }
        self.name
            .set_text(&t("New keys for %s", &[&item.binding.name]));
        self.command.set_text(&t(
            "Press them now, or Esc to keep %s",
            &[&spoken(&item.binding.chord)],
        ));
        self.locked.set_text("");
        self.board.show("");
        self.tell();
    }

    fn take(&self, at: usize, chord: &str, code: u32) {
        self.board.show(chord);
        let binding = &self.items[at].binding;
        let by_code = chord::by_code(chord, code);
        let same = |bound: &str| {
            let bound = chord::base(bound);
            bound == chord || by_code.as_deref() == Some(bound)
        };
        if same(&binding.chord) {
            self.stop();
            return;
        }
        let clash = self.items.iter().enumerate().find(|(each, item)| {
            *each != at && item.binding.locked == binding.locked && same(&item.binding.chord)
        });
        if let Some((_, item)) = clash {
            self.locked.set_text(&t(
                "%s already runs %s. Press other keys",
                &[&spoken(chord), &item.binding.name],
            ));
            return;
        }
        self.stop();
        if let Err(error) = change::save(binding, chord) {
            log::warn(format_args!("keys.conf: {error}"));
            self.locked
                .set_text(&t("Your keys file can't be written: %s", &[&error]));
            return;
        }
        if let Err(error) = self.sway.borrow_mut().run("reload") {
            log::warn(format_args!("reload: {error}"));
        }
        self.close();
    }

    fn stop(&self) {
        self.leave();
        self.choose(self.chosen.get());
    }

    pub fn leave(&self) {
        if self.listening.take().is_some() {
            self.mode("default");
            self.tell();
        }
    }

    pub fn close(&self) {
        self.leave();
        self.window.destroy();
    }
}
