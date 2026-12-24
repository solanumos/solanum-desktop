pub mod apps;
pub mod chord;
pub mod events;
pub mod search;

use solanum_common::look::gtk;

const LOW: i32 = 440;

#[derive(Clone, Copy)]
pub struct Sizes {
    scale: f64,
    pub tight: bool,
    pub margin: i32,
}

impl Sizes {
    pub fn on(high: i32) -> Sizes {
        let dpi = gtk::Settings::default().map_or(0, |settings| settings.gtk_xft_dpi());
        let scale = if dpi > 0 {
            f64::from(dpi) / (96.0 * 1024.0)
        } else {
            1.0
        };
        let tight = f64::from(high) < f64::from(LOW) * scale;
        Sizes {
            scale,
            tight,
            margin: if tight { 24 } else { 48 },
        }
    }

    pub fn text(&self, size: i32) -> i32 {
        (f64::from(size) * self.scale).round() as i32
    }
}
