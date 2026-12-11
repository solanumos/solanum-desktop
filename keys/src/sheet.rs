use std::cell::{Cell, RefCell};
use std::rc::Rc;

use solanum_common::log;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib, pango};
use solanum_common::look::{self, Layer};
use solanum_common::sway::{self, Binding, Fallible, Sway};
use solanum_common::words::t;

use crate::groups;

const PAGE: isize = 10;

struct Item {
    binding: Binding,
    group: usize,
}

pub struct Sheet {
    window: gtk::ApplicationWindow,
    sway: RefCell<Sway>,
    items: Vec<Item>,
    shown: RefCell<Vec<(usize, gtk::ListBoxRow)>>,
    chosen: Cell<Option<usize>>,
    list: gtk::ListBox,
    scrolled: gtk::ScrolledWindow,
    name: gtk::Label,
    command: gtk::Label,
    locked: gtk::Label,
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

impl Sheet {
    pub fn open(app: &gtk::Application) -> Fallible<Rc<Sheet>> {
        let sway = Sway::connect()?;
        let items: Vec<Item> = sway::bindings()
            .into_iter()
            .map(|binding| {
                let group = groups::group(&binding);
                Item { binding, group }
            })
            .collect();
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Keys", &[])));
        look::layer(&window, Layer::Overlay, None);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
        root.add_css_class("sheet");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        top.append(&label(&t("Keys", &[]), "title"));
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
        window.set_child(Some(&root));
        let sheet = Rc::new(Sheet {
            window,
            sway: RefCell::new(sway),
            items,
            shown: RefCell::new(rows),
            chosen: Cell::new(None),
            list,
            scrolled,
            name,
            command,
            locked,
        });
        sheet.listen();
        sheet.step(0);
        sheet.window.present();
        Ok(sheet)
    }

    fn listen(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| match weak.upgrade() {
            Some(sheet) => sheet.key(key),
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

    fn choose(&self, at: Option<usize>) {
        self.chosen.set(at);
        let shown = self.shown.borrow();
        let found = at.and_then(|at| shown.iter().find(|(each, _)| *each == at));
        let Some((at, row)) = found else {
            self.list.select_row(None::<&gtk::ListBoxRow>);
            self.name.set_text(&t("No keys are set", &[]));
            self.command.set_text("");
            self.locked.set_text("");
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

    fn key(&self, key: gdk::Key) -> glib::Propagation {
        match key {
            gdk::Key::Up => self.step(-1),
            gdk::Key::Down => self.step(1),
            gdk::Key::Page_Up => self.step(-PAGE),
            gdk::Key::Page_Down => self.step(PAGE),
            gdk::Key::Home => self.step(isize::MIN),
            gdk::Key::End => self.step(isize::MAX),
            gdk::Key::Return | gdk::Key::KP_Enter => self.run(),
            gdk::Key::Escape => self.close(),
            _ => return glib::Propagation::Proceed,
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
