use std::cell::RefCell;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk};
use solanum_common::look::layer_shell::{KeyboardMode, LayerShell};
use solanum_common::look::{self, Edge, Layer};
use solanum_common::words::t;

use crate::apps::App;

struct Tile {
    key: String,
    button: gtk::Button,
}

pub struct Bar {
    window: gtk::ApplicationWindow,
    row: gtk::Box,
    tiles: RefCell<Vec<Tile>>,
}

fn picture(app: &App) -> gtk::Widget {
    let letter: String = app
        .name
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    let label = gtk::Label::new(Some(&letter));
    label.add_css_class("word");
    label.add_css_class("letter");
    label.upcast()
}

impl Tile {
    fn update(&self, app: &App) {
        self.button
            .update_property(&[gtk::accessible::Property::Label(&app.name)]);
    }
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
        Bar {
            window,
            row,
            tiles: RefCell::default(),
        }
    }

    pub fn show(&self, apps: &[App]) {
        let same = {
            let tiles = self.tiles.borrow();
            tiles.len() == apps.len()
                && tiles
                    .iter()
                    .zip(apps)
                    .all(|(tile, app)| tile.key == app.key)
        };
        if !same {
            while let Some(child) = self.row.first_child() {
                self.row.remove(&child);
            }
            let tiles = apps.iter().map(|app| self.tile(app)).collect();
            *self.tiles.borrow_mut() = tiles;
        }
        for (tile, app) in self.tiles.borrow().iter().zip(apps) {
            tile.update(app);
        }
    }

    fn tile(&self, app: &App) -> Tile {
        let button = gtk::Button::new();
        button.add_css_class("app");
        button.set_tooltip_text(Some(&app.name));
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 4);
        inside.append(&picture(app));
        button.set_child(Some(&inside));
        self.row.append(&button);
        Tile {
            key: app.key.clone(),
            button,
        }
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}
