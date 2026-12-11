use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib, pango};
use solanum_common::look::{self, Layer};
use solanum_common::sway::{self, Binding};
use solanum_common::words::t;

use crate::groups;

struct Item {
    binding: Binding,
    group: usize,
}

pub struct Sheet {
    window: gtk::ApplicationWindow,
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
    pub fn open(app: &gtk::Application) -> Rc<Sheet> {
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
        root.append(&middle);
        window.set_child(Some(&root));
        let sheet = Rc::new(Sheet { window });
        sheet.listen();
        sheet.window.present();
        sheet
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
    }

    fn key(&self, key: gdk::Key) -> glib::Propagation {
        match key {
            gdk::Key::Escape => self.close(),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}
