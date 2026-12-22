use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::thread;

use solanum_common::log;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib, pango};
use solanum_common::look::{self, Hints, Layer};
use solanum_common::sway::ipc::WorkspaceChange;
use solanum_common::sway::{self, Binding, Event, EventType, Fallible, Sway};
use solanum_common::words::t;

use crate::board::{Board, spoken};
use crate::change::{self, Heard, Kept};
use crate::groups;

const MARGIN: i32 = 48;
const LIST: i32 = 560;
const BAR: i32 = 12;
const BOARD: i32 = 536;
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
    search: gtk::SearchEntry,
    count: gtk::Label,
    name: gtk::Label,
    command: gtk::Label,
    locked: gtk::Label,
    board: Board,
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

fn scale() -> f64 {
    let dpi = gtk::Settings::default().map_or(0, |settings| settings.gtk_xft_dpi());
    if dpi > 0 {
        f64::from(dpi) / (96.0 * 1024.0)
    } else {
        1.0
    }
}

fn width(sway: &mut Sway) -> i32 {
    let outputs = sway.outputs().unwrap_or_default();
    let output = outputs.iter().find(|output| output.focused);
    output.map_or(0, |output| output.rect.width)
}

fn hints() -> Hints {
    let hints = Hints::new();
    hints.tell(
        &[
            ("Up Down", &t("move", &[])),
            ("PgUp PgDn", &t("group", &[])),
            ("Enter", &t("run it", &[])),
            ("F2", &t("change keys", &[])),
        ],
        &[("Esc", &t("close", &[]))],
    );
    hints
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
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("sheet");
        root.set_vexpand(true);
        let left = gtk::Box::new(gtk::Orientation::Vertical, 16);
        left.set_hexpand(false);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        top.add_css_class("top");
        top.append(&label(&t("Keys", &[]), "title"));
        let search = look::search();
        search.set_can_focus(false);
        search.set_can_target(false);
        search.set_valign(gtk::Align::Center);
        search.set_size_request(look::SIDE, -1);
        top.append(&search);
        let count = label("", "detail");
        count.set_hexpand(true);
        count.set_xalign(1.0);
        top.append(&count);
        left.append(&top);
        let wide = (f64::from(LIST) * scale()) as i32;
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
        left.append(&scrolled);
        root.append(&left);
        let side = gtk::Box::new(gtk::Orientation::Vertical, 16);
        side.set_valign(gtk::Align::Start);
        side.set_margin_top(TOP);
        let free = width(&mut sway) - MARGIN - wide - BAR;
        let board = Board::build();
        board.root.set_visible(free >= BOARD + 2 * GAP);
        side.set_margin_start(GAP.max((free - BOARD) / 2));
        side.append(&board.root);
        let name = label("", "title");
        name.set_wrap(true);
        let command = label("", "code");
        command.set_wrap(true);
        command.set_wrap_mode(pango::WrapMode::WordChar);
        let locked = label("", "hint");
        for (each, most) in [(&name, TITLE), (&command, TEXT), (&locked, TEXT)] {
            each.set_xalign(0.0);
            each.set_max_width_chars(most);
            side.append(each);
        }
        root.append(&side);
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        whole.append(&root);
        whole.append(hints().widget());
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
        let kinds = [EventType::Mode, EventType::Workspace];
        let Ok(events) = self.sway.borrow().events(&kinds) else {
            return;
        };
        let Ok((reader, mut writer)) = UnixStream::pair() else {
            return;
        };
        if reader.set_nonblocking(true).is_err() {
            return;
        }
        let spawned = thread::Builder::new()
            .name(String::from("keys-mode"))
            .spawn(move || {
                for event in events {
                    let left = match &event {
                        Event::Mode(mode) => mode.change != change::MODE,
                        Event::Workspace(workspace) => workspace.change == WorkspaceChange::Reload,
                        _ => false,
                    };
                    if left && writer.write_all(&[1]).is_err() {
                        return;
                    }
                }
            });
        if spawned.is_err() {
            return;
        }
        let weak = Rc::downgrade(self);
        let condition = glib::IOCondition::IN | glib::IOCondition::HUP;
        glib::unix_fd_add_local(reader.as_raw_fd(), condition, move |_, condition| {
            let mut buffer = [0u8; 64];
            while matches!((&reader).read(&mut buffer), Ok(read) if read > 0) {}
            if let Some(sheet) = weak.upgrade() {
                sheet.ended();
            }
            if condition.contains(glib::IOCondition::HUP) {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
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
        self.search.set_text(&self.filter.borrow());
        self.choose(chosen);
    }

    fn choose(&self, at: Option<usize>) {
        self.chosen.set(at);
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
            match change::heard(&WidgetExt::display(&self.window), key, code, state) {
                Heard::Wait => {}
                Heard::Cancel => self.stop(),
                Heard::Bare => self
                    .locked
                    .set_text(&t("Hold Super, Ctrl or Alt with it", &[])),
                Heard::Chord(chord) => self.take(at, &chord),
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
    }

    fn take(&self, at: usize, chord: &str) {
        self.board.show(chord);
        let binding = &self.items[at].binding;
        if change::base(&binding.chord) == chord {
            self.stop();
            return;
        }
        let clash = self.items.iter().enumerate().find(|(each, item)| {
            *each != at
                && item.binding.locked == binding.locked
                && change::base(&item.binding.chord) == chord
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
        }
    }

    pub fn close(&self) {
        self.leave();
        self.window.destroy();
    }
}
