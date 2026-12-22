use std::cell::OnceCell;

use solanum_common::look;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, glib};

pub struct Search {
    entry: gtk::SearchEntry,
    typed: OnceCell<glib::SignalHandlerId>,
}

impl Default for Search {
    fn default() -> Search {
        let entry = look::search();
        entry.set_can_focus(false);
        entry.set_size_request(look::SIDE, -1);
        if let Ok(text) = entry.delegate().and_dynamic_cast::<gtk::Widget>() {
            text.set_can_target(false);
        }
        Search {
            entry,
            typed: OnceCell::new(),
        }
    }
}

impl Search {
    pub fn widget(&self) -> &gtk::SearchEntry {
        &self.entry
    }

    pub fn on_typed(&self, typed: impl Fn(&str) + 'static) {
        let id = self
            .entry
            .connect_changed(move |entry| typed(&entry.text()));
        let _ = self.typed.set(id);
    }

    pub fn show(&self, text: &str) {
        if self.entry.text() == text {
            return;
        }
        if let Some(typed) = self.typed.get() {
            self.entry.block_signal(typed);
        }
        self.entry.set_text(text);
        if let Some(typed) = self.typed.get() {
            self.entry.unblock_signal(typed);
        }
    }
}
