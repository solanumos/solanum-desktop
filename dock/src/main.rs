mod bar;

use std::cell::RefCell;
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib};
use solanum_common::{log, look};

use bar::Bar;

const ID: &str = "org.solanumos.Dock";

struct Dock {
    app: gtk::Application,
    bars: RefCell<Vec<Bar>>,
}

impl Dock {
    fn place(&self) {
        for bar in self.bars.take() {
            bar.close();
        }
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let mut bars = Vec::new();
        for monitor in display.monitors().iter::<gdk::Monitor>().flatten() {
            bars.push(Bar::new(&self.app, &monitor));
        }
        *self.bars.borrow_mut() = bars;
    }
}

fn begin(app: &gtk::Application) {
    std::mem::forget(app.hold());
    let dock = Rc::new(Dock {
        app: app.clone(),
        bars: RefCell::default(),
    });
    if let Some(display) = gdk::Display::default() {
        let kept = Rc::clone(&dock);
        display
            .monitors()
            .connect_items_changed(move |_, _, _, _| kept.place());
    }
    dock.place();
}

fn main() -> glib::ExitCode {
    log::start("dock");
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "dock");
    let started = RefCell::new(false);
    app.connect_activate(move |app| {
        if !started.replace(true) {
            begin(app);
        }
    });
    app.run()
}
