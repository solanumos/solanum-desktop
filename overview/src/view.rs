use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, pango};
use solanum_common::words::t;

use crate::desk::{Area, Desk, Space};

const GAP: i32 = 28;
const CAPTION: i32 = 30;
const MARGIN: i32 = 48;
const INFO: i32 = 150;

pub struct View {
    pub root: gtk::Box,
    pub columns: usize,
}

fn fit(count: i32, wide: i32, high: i32, ratio: f64) -> (i32, i32) {
    let mut best = (1, 0.0);
    for columns in 1..=count.max(1) {
        let rows = (count + columns - 1) / columns;
        let across = f64::from(wide - (columns - 1) * GAP) / f64::from(columns);
        let down = f64::from(high - (rows - 1) * GAP) / f64::from(rows) - f64::from(CAPTION);
        let width = across.min(down * ratio);
        if width > best.1 {
            best = (columns, width);
        }
    }
    (best.0, best.1.max(1.0) as i32)
}

fn ratio(screen: Area) -> f64 {
    if screen.width > 0 && screen.height > 0 {
        f64::from(screen.width) / f64::from(screen.height)
    } else {
        16.0 / 9.0
    }
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label
}

fn line(text: &str, class: &str) -> gtk::Label {
    let line = label(text, class);
    line.set_ellipsize(pango::EllipsizeMode::End);
    line
}

impl View {
    pub fn build(desk: &Desk, size: (i32, i32)) -> View {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
        root.add_css_class("overview");
        root.set_margin_top(MARGIN);
        root.set_margin_start(MARGIN);
        root.set_margin_end(MARGIN);
        let mut view = View { root, columns: 1 };
        let screen = desk
            .spaces
            .iter()
            .find(|space| Some(&space.output) == desk.output.as_ref())
            .map_or(Area::default(), |space| space.screen);
        let several = desk.several();
        let count = desk.spaces.len() as i32;
        let wide = size.0 - 2 * MARGIN;
        let high = size.1 - 2 * MARGIN - INFO;
        let (columns, width) = fit(count, wide, high, ratio(screen));
        view.columns = columns as usize;
        let height = (f64::from(width) / ratio(screen)) as i32;
        let grid = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        grid.set_vexpand(true);
        grid.set_valign(gtk::Align::Center);
        let mut row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        for (at, space) in desk.spaces.iter().enumerate() {
            if at % view.columns == 0 {
                row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
                row.set_halign(gtk::Align::Center);
                grid.append(&row);
            }
            row.append(&view.cell(space, (width, height), several));
        }
        view.root.append(&grid);
        view
    }

    fn cell(&mut self, space: &Space, size: (i32, i32), several: bool) -> gtk::Box {
        let (width, height) = size;
        let own = ratio(space.screen);
        let (wide, high) = if own >= f64::from(width) / f64::from(height.max(1)) {
            (width, (f64::from(width) / own) as i32)
        } else {
            ((f64::from(height) * own) as i32, height)
        };
        let screen = gtk::Fixed::builder()
            .accessible_role(gtk::AccessibleRole::Group)
            .build();
        screen.set_size_request(wide, high);
        screen.set_halign(gtk::Align::Center);
        screen.set_valign(gtk::Align::Center);
        screen.add_css_class("screen");
        if space.focused {
            screen.add_css_class("current");
        }
        let name = t("Workspace %s", &[&space.name]);
        screen.update_property(&[gtk::accessible::Property::Label(&name)]);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.set_size_request(width, height);
        frame.append(&screen);
        let caption = if several {
            format!("{} · {}", space.name, space.output)
        } else {
            space.name.clone()
        };
        let cell = gtk::Box::new(gtk::Orientation::Vertical, 8);
        cell.append(&frame);
        cell.append(&line(&caption, "heading"));
        cell
    }
}
