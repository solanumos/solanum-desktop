use std::cell::{Cell, RefCell};
use std::rc::Rc;

use solanum_common::log;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib, pango};
use solanum_common::look::{self, Layer};
use solanum_common::sway::{self, Binding, Fallible, Sway};
use solanum_common::words::t;

use crate::board::Board;
use crate::groups;

const PAGE: isize = 10;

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
    list: gtk::ListBox,
    scrolled: gtk::ScrolledWindow,
    search: gtk::Label,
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
    for part in chord.split('+') {
        keys.append(&label(part, "key"));
    }
    keys
}

fn row(item: &Item, sizes: &gtk::SizeGroup) -> gtk::ListBoxRow {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let chord = keys(&item.binding.chord);
    sizes.add_widget(&chord);
    line.append(&chord);
    let name = gtk::Label::new(Some(&item.binding.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(pango::EllipsizeMode::End);
    line.append(&name);
    if item.binding.locked {
        line.append(&label(&t("Lock screen", &[]), "hint"));
    }
    let row = gtk::ListBoxRow::new();
    row.set_child(Some(&line));
    row.update_property(&[
        gtk::accessible::Property::Label(&item.binding.name),
        gtk::accessible::Property::Description(&item.binding.chord),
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

fn hints() -> gtk::FlowBox {
    let hints = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .can_focus(false)
        .max_children_per_line(8)
        .column_spacing(16)
        .halign(gtk::Align::Center)
        .build();
    hints.add_css_class("hints");
    let pairs = [
        ("Up Down", t("choose", &[])),
        ("Enter", t("run it", &[])),
        ("", t("type to filter", &[])),
        ("Esc", t("close", &[])),
    ];
    for (keys, word) in pairs {
        let pair = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        for key in keys.split_whitespace() {
            pair.append(&label(key, "key"));
        }
        pair.append(&label(&word, "hint"));
        hints.append(&pair);
    }
    hints
}

impl Sheet {
    pub fn open(app: &gtk::Application) -> Fallible<Rc<Sheet>> {
        let sway = Sway::connect()?;
        let items: Vec<Item> = sway::bindings()
            .into_iter()
            .map(|binding| {
                let group = groups::group(&binding);
                let text = format!(
                    "{} {} {} {}",
                    binding.chord,
                    binding.name,
                    binding.command,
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
        let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
        root.add_css_class("sheet");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        top.append(&label(&t("Keys", &[]), "title"));
        let search = label("", "hint");
        search.set_hexpand(true);
        search.set_xalign(1.0);
        top.append(&search);
        root.append(&top);
        let middle = gtk::Box::new(gtk::Orientation::Horizontal, 32);
        middle.set_vexpand(true);
        let list = gtk::ListBox::new();
        list.add_css_class("keys");
        list.set_activate_on_single_click(false);
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|at| items[*at].group);
        let sizes = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        let (mut rows, mut headers) = (Vec::new(), Vec::new());
        for at in order {
            let group = items[at].group;
            if headers.last().is_none_or(|(last, _)| *last != group) {
                let header = header(group);
                list.append(&header);
                headers.push((group, header));
            }
            let row = row(&items[at], &sizes);
            list.append(&row);
            rows.push((at, row));
        }
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hexpand(true)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        middle.append(&scrolled);
        let side = gtk::Box::new(gtk::Orientation::Vertical, 16);
        side.set_valign(gtk::Align::Center);
        let board = Board::build();
        side.append(&board.root);
        let name = label("", "title");
        name.set_wrap(true);
        let command = label("", "code");
        command.set_wrap(true);
        command.set_wrap_mode(pango::WrapMode::WordChar);
        let locked = label("", "hint");
        for each in [&name, &command, &locked] {
            each.set_xalign(0.0);
            each.set_max_width_chars(48);
            side.append(each);
        }
        middle.append(&side);
        root.append(&middle);
        root.append(&hints());
        window.set_child(Some(&root));
        let sheet = Rc::new(Sheet {
            window,
            sway: RefCell::new(sway),
            items,
            rows,
            headers,
            filter: RefCell::default(),
            shown: RefCell::default(),
            chosen: Cell::new(None),
            list,
            scrolled,
            search,
            name,
            command,
            locked,
            board,
        });
        sheet.listen();
        sheet.fill();
        sheet.window.present();
        Ok(sheet)
    }

    fn listen(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| match weak.upgrade() {
            Some(sheet) => sheet.key(key, state),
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
        if filter.is_empty() {
            self.search.set_text(&t("Type to filter", &[]));
        } else {
            self.search.set_text(&t("Filter: %s", &[&filter]));
        }
        self.choose(chosen);
    }

    fn choose(&self, at: Option<usize>) {
        self.chosen.set(at);
        let shown = self.shown.borrow();
        let found = at.and_then(|at| shown.iter().find(|(each, _)| *each == at));
        let Some((at, row)) = found else {
            self.list.select_row(None::<&gtk::ListBoxRow>);
            let filter = self.filter.borrow();
            self.name.set_text(&if filter.is_empty() {
                t("No keys are set", &[])
            } else {
                t("Nothing matches %s", &[&*filter])
            });
            self.command.set_text("");
            self.locked.set_text("");
            self.board.show("");
            return;
        };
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
        let top = f64::from(bounds.y());
        let bottom = top + f64::from(bounds.height());
        let (value, page) = (adjustment.value(), adjustment.page_size());
        if top < value {
            adjustment.set_value(top);
        } else if bottom > value + page {
            adjustment.set_value(bottom - page);
        }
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

    fn key(&self, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        let held = gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK
            | gdk::ModifierType::META_MASK;
        match key {
            gdk::Key::Up => self.step(-1),
            gdk::Key::Down => self.step(1),
            gdk::Key::Page_Up => self.step(-PAGE),
            gdk::Key::Page_Down => self.step(PAGE),
            gdk::Key::Home => self.step(isize::MIN),
            gdk::Key::End => self.step(isize::MAX),
            gdk::Key::Return | gdk::Key::KP_Enter => self.run(),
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

    pub fn close(&self) {
        self.window.destroy();
    }
}
