mod ask;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use desktop_shared::Sizes;
use desktop_shared::search::Search;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib, graphene, pango};
use solanum_common::look::{self, Layer};
use solanum_common::words::t;
use solanum_common::{log, run};

use ask::{Ask, Row};

const ID: &str = "org.solanumos.Aloud";
const WIDE: i32 = 400;
const TALL: i32 = 420;
const MOST: usize = 200;

struct Menu {
    window: gtk::ApplicationWindow,
    whole: gtk::Box,
    ask: Ask,
    rows: Vec<Row>,
    filter: RefCell<String>,
    found: RefCell<Vec<usize>>,
    search: Search,
    entry: gtk::Entry,
    list: gtk::ListBox,
    nothing: gtk::Label,
    scrolled: gtk::ScrolledWindow,
    done: Rc<Cell<bool>>,
}

impl Menu {
    fn open(app: &gtk::Application, ask: Ask, done: Rc<Cell<bool>>) -> Rc<Menu> {
        let rows = ask.rows();
        let window = gtk::ApplicationWindow::new(app);
        let title = match (ask.title.as_str(), ask.apps) {
            ("", true) => t("Apps", &[]),
            ("", false) => t("Menu", &[]),
            (title, _) => title.to_string(),
        };
        window.set_title(Some(&title));
        look::layer(&window, Layer::Overlay, None);
        let sizes = Sizes::on(0);
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 16);
        whole.add_css_class("menu");
        whole.set_halign(gtk::Align::Center);
        whole.set_valign(gtk::Align::Center);
        whole.set_size_request(sizes.text(WIDE), -1);
        let heading = gtk::Label::new(Some(&title));
        heading.add_css_class("title");
        heading.set_xalign(0.0);
        heading.set_wrap(true);
        heading.set_max_width_chars(1);
        whole.append(&heading);
        let told = !ask.writes && !ask.hint.is_empty();
        if told {
            let hint = gtk::Label::new(Some(&ask.hint));
            hint.add_css_class("help");
            hint.set_xalign(0.0);
            hint.set_wrap(true);
            hint.set_max_width_chars(1);
            whole.append(&hint);
        }
        let search = Search::default();
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some(&ask.hint));
        entry.update_property(&[gtk::accessible::Property::Label(&title)]);
        let list = gtk::ListBox::new();
        list.update_property(&[gtk::accessible::Property::Label(&title)]);
        let nothing = gtk::Label::new(None);
        nothing.add_css_class("help");
        nothing.set_xalign(0.0);
        nothing.set_wrap(true);
        nothing.set_visible(false);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(sizes.text(TALL))
            .overlay_scrolling(false)
            .build();
        if ask.writes {
            whole.append(&entry);
        } else {
            whole.append(search.widget());
            whole.append(&nothing);
            whole.append(&scrolled);
        }
        window.set_child(Some(&whole));
        let menu = Rc::new(Menu {
            window,
            whole,
            ask,
            rows,
            filter: RefCell::default(),
            found: RefCell::default(),
            search,
            entry,
            list,
            nothing,
            scrolled,
            done,
        });
        menu.listen();
        if menu.ask.writes {
            menu.entry.grab_focus();
        } else {
            menu.fill();
            menu.step(menu.ask.at as isize);
        }
        menu.window.present();
        if told {
            menu.window
                .announce(&menu.ask.hint, gtk::AccessibleAnnouncementPriority::Medium);
        }
        menu
    }

    fn listen(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| match weak.upgrade() {
            Some(menu) => menu.key(key, state),
            None => glib::Propagation::Proceed,
        });
        self.window.add_controller(keys);
        let weak = Rc::downgrade(self);
        self.search.on_typed(move |text| {
            if let Some(menu) = weak.upgrade() {
                menu.filter.replace(text.to_string());
                menu.fill();
            }
        });
        let weak = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, _| {
            if let Some(menu) = weak.upgrade() {
                menu.take();
            }
        });
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |_, _, x, y| {
            if let Some(menu) = weak.upgrade().filter(|menu| !menu.holds(x, y)) {
                menu.window.destroy();
            }
        });
        self.window.add_controller(click);
    }

    fn holds(&self, x: f64, y: f64) -> bool {
        let point = graphene::Point::new(x as f32, y as f32);
        let bounds = self.whole.compute_bounds(&self.window);
        bounds.is_some_and(|bounds| bounds.contains_point(&point))
    }

    fn fill(&self) {
        let filter = self.filter.borrow().clone();
        let lower = filter.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let fits = |row: &Row| {
            let text = row.text.to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        let found = self.rows.iter().enumerate().filter(|(_, row)| fits(row));
        let found: Vec<usize> = found.map(|(at, _)| at).take(MOST).collect();
        self.list.remove_all();
        for at in &found {
            let text = &self.rows[*at].text;
            let words = gtk::Label::new(Some(text));
            words.set_xalign(0.0);
            words.set_ellipsize(pango::EllipsizeMode::End);
            let row = gtk::ListBoxRow::new();
            row.set_child(Some(&words));
            row.update_property(&[gtk::accessible::Property::Label(text)]);
            self.list.append(&row);
        }
        self.search.show(&filter);
        let none = found.is_empty();
        self.found.replace(found);
        self.nothing.set_visible(none);
        self.scrolled.set_visible(!none);
        if none {
            let said = match filter.is_empty() {
                true => t("There's nothing here", &[]),
                false => t("Nothing matches %s", &[&filter]),
            };
            self.nothing.set_text(&said);
            self.window
                .announce(&said, gtk::AccessibleAnnouncementPriority::Medium);
        }
        self.choose(0);
    }

    fn choose(&self, at: usize) {
        let row = self.list.row_at_index(at as i32);
        self.list.select_row(row.as_ref());
        let Some(row) = row else {
            GtkWindowExt::set_focus(&self.window, None::<&gtk::Widget>);
            return;
        };
        row.grab_focus();
        if at == 0 {
            self.scrolled.vadjustment().set_value(0.0);
        }
    }

    fn step(&self, by: isize) {
        let Some(last) = self.found.borrow().len().checked_sub(1) else {
            return;
        };
        let now = self.list.selected_row().map_or(0, |row| row.index());
        self.choose((now as usize).saturating_add_signed(by).min(last));
    }

    fn key(&self, key: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        let held = gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK
            | gdk::ModifierType::META_MASK;
        match key {
            gdk::Key::Escape => self.window.destroy(),
            gdk::Key::Return | gdk::Key::KP_Enter => self.take(),
            _ if self.ask.writes => return glib::Propagation::Proceed,
            gdk::Key::Up | gdk::Key::ISO_Left_Tab => self.step(-1),
            gdk::Key::Down | gdk::Key::Tab => self.step(1),
            gdk::Key::Page_Up => self.step(-10),
            gdk::Key::Page_Down => self.step(10),
            gdk::Key::Home => self.step(isize::MIN),
            gdk::Key::End => self.step(isize::MAX),
            gdk::Key::BackSpace => {
                self.filter.borrow_mut().pop();
                self.fill();
            }
            _ => {
                let typed = key.to_unicode().filter(|c| !c.is_control());
                let Some(typed) = typed.filter(|_| !state.intersects(held)) else {
                    return glib::Propagation::Proceed;
                };
                self.filter.borrow_mut().push(typed);
                self.fill();
            }
        }
        glib::Propagation::Stop
    }

    fn take(&self) {
        let at = self.list.selected_row().map(|row| row.index() as usize);
        let at = at.and_then(|at| self.found.borrow().get(at).copied());
        match at.map(|at| (at, &self.rows[at])) {
            _ if self.ask.writes => println!("{}", self.entry.text()),
            Some((_, Row { app: Some(id), .. })) => self.launch(id),
            Some((at, _)) if self.ask.index => println!("{at}"),
            Some((_, row)) => println!("{}", row.text),
            None => return,
        }
        self.done.set(true);
        self.window.destroy();
    }

    fn launch(&self, id: &str) {
        let mut words: Vec<&str> = desktop_renderer::without().to_vec();
        words.extend(self.ask.prefix.iter().map(String::as_str));
        words.extend(["gtk-launch", id]);
        if let Err(error) = run::detach(words[0], &words[1..]) {
            log::error(format_args!("{id} couldn't start: {error}"));
        }
    }
}

fn main() -> glib::ExitCode {
    log::start("aloud");
    desktop_renderer::choose();
    let ask = Cell::new(Some(Ask::read(std::env::args().skip(1))));
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "aloud");
    let done = Rc::new(Cell::new(false));
    let ended = done.clone();
    let open: RefCell<Option<Rc<Menu>>> = RefCell::default();
    app.connect_activate(move |app| match ask.take() {
        Some(ask) => *open.borrow_mut() = Some(Menu::open(app, ask, ended.clone())),
        None => {
            if let Some(menu) = open.borrow().as_ref() {
                menu.window.destroy();
            }
        }
    });
    let code = app.run_with_args::<&str>(&[]);
    match done.get() {
        true => code,
        false => glib::ExitCode::FAILURE,
    }
}
