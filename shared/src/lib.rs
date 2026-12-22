pub mod chord;
pub mod events;
pub mod search;

use solanum_common::look::gtk;

pub fn scale() -> f64 {
    let dpi = gtk::Settings::default().map_or(0, |settings| settings.gtk_xft_dpi());
    if dpi > 0 {
        f64::from(dpi) / (96.0 * 1024.0)
    } else {
        1.0
    }
}
