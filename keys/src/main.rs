mod board;
mod change;
mod groups;
mod sheet;

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use solanum_common::log;
use solanum_common::look;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, glib};
use solanum_common::sway;

use sheet::Sheet;

const ID: &str = "org.solanumos.Keys";

fn list() -> glib::ExitCode {
    let mut out = std::io::stdout().lock();
    for binding in sway::bindings() {
        if writeln!(out, "{binding}").is_err() {
            return glib::ExitCode::FAILURE;
        }
    }
    glib::ExitCode::SUCCESS
}

fn main() -> glib::ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("list") => return list(),
        None => {}
        Some(_) => {
            eprintln!("usage: solanum-keys [list]");
            return glib::ExitCode::FAILURE;
        }
    }
    log::start("keys");
    desktop_renderer::choose();
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "keys");
    let open: Rc<RefCell<Option<Rc<Sheet>>>> = Rc::default();
    let held = open.clone();
    app.connect_startup(move |app| {
        for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
            let (app, held) = (app.clone(), held.clone());
            glib::unix_signal_add_local(signal, move || {
                if let Some(sheet) = held.borrow().as_ref() {
                    sheet.close();
                }
                app.quit();
                glib::ControlFlow::Break
            });
        }
    });
    let held = open.clone();
    app.connect_shutdown(move |_| {
        if let Some(sheet) = held.borrow().as_ref() {
            sheet.leave();
        }
    });
    app.connect_activate(move |app| {
        if let Some(sheet) = open.borrow().as_ref() {
            sheet.close();
            return;
        }
        match Sheet::open(app) {
            Ok(sheet) => *open.borrow_mut() = Some(sheet),
            Err(error) => log::error(format_args!("Sway can't be reached: {error}")),
        }
    });
    app.run_with_args::<&str>(&[])
}
