mod desk;
mod view;

use std::cell::RefCell;
use std::rc::Rc;

use solanum_common::log;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib};
use solanum_common::look::{self, Layer};
use solanum_common::sway::{Fallible, Sway};
use solanum_common::words::t;

use desk::Desk;
use view::{Names, View};

const ID: &str = "org.solanumos.Overview";

struct Overview {
    window: gtk::ApplicationWindow,
    size: (i32, i32),
    names: RefCell<Names>,
    desk: RefCell<Desk>,
    view: RefCell<Option<View>>,
}

impl Overview {
    fn open(app: &gtk::Application) -> Fallible<Rc<Overview>> {
        let mut sway = Sway::connect()?;
        let desk = desk::read(&mut sway)?;
        let monitor = gdk::Display::default().and_then(|display| {
            display
                .monitors()
                .iter::<gdk::Monitor>()
                .flatten()
                .find(|monitor| monitor.connector().as_deref() == desk.output.as_deref())
        });
        let size = monitor.as_ref().map_or((1280, 720), |monitor| {
            let area = monitor.geometry();
            (area.width(), area.height())
        });
        let window = gtk::ApplicationWindow::new(app);
        window.set_title(Some(&t("Overview", &[])));
        look::layer(&window, Layer::Overlay, monitor.as_ref());
        let overview = Rc::new(Overview {
            window,
            size,
            names: RefCell::default(),
            desk: RefCell::new(desk),
            view: RefCell::default(),
        });
        overview.listen();
        overview.build();
        overview.window.present();
        Ok(overview)
    }

    fn listen(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(overview) = weak.upgrade().filter(|_| key == gdk::Key::Escape) else {
                return glib::Propagation::Proceed;
            };
            overview.close();
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |_, _, _, _| {
            if let Some(overview) = weak.upgrade() {
                overview.close();
            }
        });
        self.window.add_controller(click);
    }

    fn build(self: &Rc<Self>) {
        let view = View::build(&self.desk.borrow(), &mut self.names.borrow_mut(), self.size);
        self.window.set_child(Some(&view.root));
        *self.view.borrow_mut() = Some(view);
    }

    fn close(&self) {
        self.window.destroy();
    }
}

fn main() -> glib::ExitCode {
    log::start("overview");
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "overview");
    let open: RefCell<Option<Rc<Overview>>> = RefCell::default();
    app.connect_activate(move |app| {
        if let Some(overview) = open.borrow().as_ref() {
            overview.close();
            return;
        }
        match Overview::open(app) {
            Ok(overview) => *open.borrow_mut() = Some(overview),
            Err(error) => log::error(format_args!("Sway can't be reached: {error}")),
        }
    });
    app.run()
}
