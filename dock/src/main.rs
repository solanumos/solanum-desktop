mod apps;
mod bar;
mod desk;
mod events;

use std::cell::RefCell;
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib};
use solanum_common::sway::Sway;
use solanum_common::{log, look};

use apps::Entries;
use bar::Bar;

const ID: &str = "org.solanumos.Dock";

struct Dock {
    app: gtk::Application,
    sway: RefCell<Sway>,
    entries: RefCell<Entries>,
    bars: RefCell<Vec<Bar>>,
}

impl Dock {
    fn refresh(&self) {
        let desk = match desk::read(&mut self.sway.borrow_mut()) {
            Ok(desk) => desk,
            Err(error) => {
                log::warn(format_args!("Sway's windows couldn't be read: {error}"));
                return;
            }
        };
        let apps = apps::group(&mut self.entries.borrow_mut(), &desk.windows);
        for bar in self.bars.borrow().iter() {
            bar.show(&apps);
        }
    }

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
        self.refresh();
    }
}

fn begin(app: &gtk::Application, sway: Sway) {
    std::mem::forget(app.hold());
    let dock = Rc::new(Dock {
        app: app.clone(),
        sway: RefCell::new(sway),
        entries: RefCell::default(),
        bars: RefCell::default(),
    });
    let (kept, quit) = (Rc::clone(&dock), app.clone());
    let heard = events::follow(&dock.sway.borrow(), move |gone| {
        if gone {
            quit.quit();
        } else {
            kept.refresh();
        }
    });
    if let Err(error) = heard {
        log::error(format_args!("Sway's events couldn't be followed: {error}"));
        app.quit();
        return;
    }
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
    let sway = match Sway::connect() {
        Ok(sway) => sway,
        Err(error) => {
            log::error(format_args!("Sway can't be reached: {error}"));
            return glib::ExitCode::FAILURE;
        }
    };
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "dock");
    let waiting = RefCell::new(Some(sway));
    app.connect_activate(move |app| {
        if let Some(sway) = waiting.take() {
            begin(app, sway);
        }
    });
    app.run()
}
