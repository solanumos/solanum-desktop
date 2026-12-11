use std::cell::RefCell;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk};
use solanum_common::look::layer_shell::{KeyboardMode, LayerShell};
use solanum_common::look::{self, Edge, Layer};
use solanum_common::words::t;

use crate::desk::Window;

struct Tile {
    id: i64,
    button: gtk::Button,
}

pub struct Bar {
    window: gtk::ApplicationWindow,
    row: gtk::Box,
    tiles: RefCell<Vec<Tile>>,
}

fn picture(window: &Window) -> gtk::Widget {
    let name = if window.app.is_empty() {
        &window.title
    } else {
        &window.app
    };
    let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    let label = gtk::Label::new(Some(&letter));
    label.add_css_class("word");
    label.add_css_class("letter");
    label.upcast()
}

impl Tile {
    fn update(&self, window: &Window) {
        self.button
            .update_property(&[gtk::accessible::Property::Label(&window.app)]);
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

    pub fn show(&self, windows: &[Window]) {
        let same = {
            let tiles = self.tiles.borrow();
            tiles.len() == windows.len()
                && tiles
                    .iter()
                    .zip(windows)
                    .all(|(tile, window)| tile.id == window.id)
        };
        if !same {
            while let Some(child) = self.row.first_child() {
                self.row.remove(&child);
            }
            let tiles = windows.iter().map(|window| self.tile(window)).collect();
            *self.tiles.borrow_mut() = tiles;
        }
        for (tile, window) in self.tiles.borrow().iter().zip(windows) {
            tile.update(window);
        }
    }

    fn tile(&self, window: &Window) -> Tile {
        let button = gtk::Button::new();
        button.add_css_class("app");
        button.set_tooltip_text(Some(&window.app));
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 4);
        inside.append(&picture(window));
        button.set_child(Some(&inside));
        self.row.append(&button);
        Tile {
            id: window.id,
            button,
        }
    }

    pub fn close(&self) {
        self.window.destroy();
    }
}
