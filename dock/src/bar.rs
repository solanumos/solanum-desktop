use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk};
use solanum_common::look::layer_shell::{KeyboardMode, LayerShell};
use solanum_common::look::{self, Edge, Layer};
use solanum_common::words::t;

pub struct Bar {
    window: gtk::ApplicationWindow,
}

impl Bar {
    pub fn new(app: &gtk::Application, monitor: &gdk::Monitor) -> Bar {
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Dock", &[])));
        window.set_default_size(1, 1);
        look::layer(&window, Layer::Dock(Edge::Bottom), Some(monitor));
        window.set_keyboard_mode(KeyboardMode::None);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.add_css_class("apps");
        window.set_child(Some(&row));
        window.set_visible(true);
        Bar { window }
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}
