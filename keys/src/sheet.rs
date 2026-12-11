use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib};
use solanum_common::look::{self, Layer};
use solanum_common::words::t;

pub struct Sheet {
    window: gtk::ApplicationWindow,
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label
}

impl Sheet {
    pub fn open(app: &gtk::Application) -> Rc<Sheet> {
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Keys", &[])));
        look::layer(&window, Layer::Overlay, None);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
        root.add_css_class("sheet");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        top.append(&label(&t("Keys", &[]), "title"));
        root.append(&top);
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
