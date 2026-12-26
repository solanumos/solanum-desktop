mod apps;
mod bar;
mod desk;
mod middle;
mod settings;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use desktop_shared::apps::Entries;
use desktop_shared::events;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, gio, glib};
use solanum_common::sway::Sway;
use solanum_common::{log, look, run};

use apps::App;
use bar::{Act, Bar, Heard};
use settings::{Settings, Show};

const ID: &str = "org.solanumos.Dock";

struct Dock {
    app: gtk::Application,
    sway: RefCell<Sway>,
    settings: Settings,
    entries: RefCell<Entries>,
    apps: RefCell<Vec<App>>,
    last: RefCell<HashMap<String, i64>>,
    screens: RefCell<Vec<(gdk::Monitor, glib::GString)>>,
    bars: RefCell<Vec<Rc<Bar>>>,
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
        let pinned = &self.settings.pinned;
        let apps = apps::group(&mut self.entries.borrow_mut(), pinned, &desk.windows);
        let mut last = self.last.borrow_mut();
        for app in &apps {
            if let Some(at) = app.focused() {
                last.insert(app.key.clone(), app.windows[at].id);
            }
        }
        for bar in self.bars.borrow().iter() {
            bar.show(&apps);
            bar.place(desk.screens.get(&bar.output).copied().unwrap_or_default());
        }
        *self.apps.borrow_mut() = apps;
    }

    fn act(&self, act: &Act) {
        let (key, step) = match act {
            Act::Press(key) => (key, 0),
            Act::Scroll(key, step) => (key, *step),
        };
        let apps = self.apps.borrow();
        let Some(app) = apps.iter().find(|app| &app.key == key) else {
            return;
        };
        if app.windows.is_empty() {
            if let (Act::Press(_), Some(entry)) = (act, &app.entry) {
                let mut words = desktop_renderer::without().to_vec();
                words.extend(["gtk-launch", &entry.id]);
                if let Err(error) = run::detach(words[0], &words[1..]) {
                    log::warn(format_args!("{} couldn't start: {error}", entry.id));
                }
            }
            return;
        }
        let count = app.windows.len();
        let last = self.last.borrow().get(key).copied();
        let at = match app.focused() {
            Some(at) if step == 0 => (at + 1) % count,
            Some(at) => (at + count).wrapping_add_signed(step as isize) % count,
            None => app
                .windows
                .iter()
                .position(|window| Some(window.id) == last)
                .unwrap_or(0),
        };
        let command = format!("[con_id={}] focus", app.windows[at].id);
        if let Err(error) = self.sway.borrow_mut().run(&command) {
            log::warn(format_args!("{command}: {error}"));
        }
    }

    fn place(self: &Rc<Self>) {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let monitors = display.monitors();
        let screens: Vec<_> = monitors
            .iter::<gdk::Monitor>()
            .flatten()
            .filter_map(|monitor| monitor.connector().map(|output| (monitor, output)))
            .collect();
        if *self.screens.borrow() == screens {
            return self.refresh();
        }
        let mut old: Vec<_> = self
            .screens
            .take()
            .into_iter()
            .zip(self.bars.take())
            .collect();
        let mut bars = Vec::new();
        for screen in &screens {
            if let Some(at) = old.iter().position(|(before, _)| before == screen) {
                bars.push(old.remove(at).1);
                continue;
            }
            let weak = Rc::downgrade(self);
            let heard: Heard = Rc::new(move |act| {
                if let Some(dock) = weak.upgrade() {
                    dock.act(&act);
                }
            });
            let (monitor, output) = screen;
            let show = self.settings.show;
            let output = output.to_string();
            bars.push(Bar::new(&self.app, monitor, output, show, heard));
        }
        for (_, bar) in old {
            bar.close();
        }
        *self.screens.borrow_mut() = screens;
        *self.bars.borrow_mut() = bars;
        self.refresh();
    }

    fn watch(self: &Rc<Self>, monitor: &gdk::Monitor) {
        let weak = Rc::downgrade(self);
        monitor.connect_connector_notify(move |_| {
            if let Some(dock) = weak.upgrade() {
                dock.place();
            }
        });
    }
}

fn begin(app: &gtk::Application, sway: Sway, settings: Settings) {
    std::mem::forget(app.hold());
    let dock = Rc::new(Dock {
        app: app.clone(),
        sway: RefCell::new(sway),
        settings,
        entries: RefCell::default(),
        apps: RefCell::default(),
        last: RefCell::default(),
        screens: RefCell::default(),
        bars: RefCell::default(),
    });
    let (kept, quit) = (Rc::clone(&dock), app.clone());
    let wanted = events::more_than_a_title;
    let heard = events::follow(&dock.sway.borrow(), &events::DESK, wanted, move |gone| {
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
    let kept = Rc::downgrade(&dock);
    let installed = gio::AppInfoMonitor::get();
    installed.connect_changed(move |_| {
        if let Some(dock) = kept.upgrade() {
            dock.entries.borrow_mut().forget();
            dock.refresh();
        }
    });
    std::mem::forget(installed);
    if let Some(display) = gdk::Display::default() {
        let monitors = display.monitors();
        for monitor in monitors.iter::<gdk::Monitor>().flatten() {
            dock.watch(&monitor);
        }
        let kept = Rc::clone(&dock);
        monitors.connect_items_changed(move |monitors, at, _, added| {
            for at in at..at + added {
                if let Some(monitor) = monitors.item(at).and_downcast::<gdk::Monitor>() {
                    kept.watch(&monitor);
                }
            }
            kept.place();
        });
    }
    dock.place();
}

fn main() -> glib::ExitCode {
    log::start("dock");
    let settings = Settings::load();
    if settings.show == Show::Off {
        return glib::ExitCode::SUCCESS;
    }
    let sway = match Sway::connect() {
        Ok(sway) => sway,
        Err(error) => {
            log::error(format_args!("Sway can't be reached: {error}"));
            return glib::ExitCode::FAILURE;
        }
    };
    desktop_renderer::choose();
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "dock");
    let waiting = RefCell::new(Some((sway, settings)));
    app.connect_activate(move |app| {
        if let Some((sway, settings)) = waiting.take() {
            begin(app, sway, settings);
        }
    });
    app.run()
}
