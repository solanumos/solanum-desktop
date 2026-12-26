use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use desktop_shared::chord::{Heard, by_code, heard};
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib};
use solanum_common::sway::{self, Binding};

const UNDER: &str = "[con_id=__focused__]";
const ACTS: [&str; 14] = [
    "border",
    "floating",
    "focus",
    "fullscreen",
    "kill",
    "layout",
    "move",
    "opacity",
    "resize",
    "split",
    "splith",
    "splitv",
    "sticky",
    "swap",
];

pub enum Press {
    Own,
    Again,
    Bound(Option<String>),
}

pub struct Taken {
    run: Box<dyn Fn(&str)>,
    bindings: OnceCell<Vec<Binding>>,
    down: Cell<Option<u32>>,
    alone: Cell<Option<u32>>,
    after: RefCell<Option<(u32, String)>>,
}

pub fn aimed(command: &str) -> Option<&str> {
    if let Some(aimed) = command.trim_start().strip_prefix(UNDER) {
        return Some(aimed.trim_start());
    }
    let first = command.split_whitespace().next()?;
    ACTS.contains(&first).then_some(command)
}

fn give_back(window: &gtk::ApplicationWindow) {
    let Some(child) = window.child() else {
        return;
    };
    let weak = window.downgrade();
    child.connect_unmap(move |_| {
        let going = weak.upgrade().filter(|window| !window.is_mapped());
        let surface = going.and_then(|window| window.surface());
        if let Some(surface) = surface.and_downcast::<gdk::Toplevel>() {
            surface.restore_system_shortcuts();
        }
    });
}

impl Taken {
    pub fn over(
        window: &gtk::ApplicationWindow,
        keys: &gtk::EventControllerKey,
        run: impl Fn(&str) + 'static,
    ) -> Rc<Taken> {
        let taken = Rc::new(Taken {
            run: Box::new(run),
            bindings: OnceCell::new(),
            down: Cell::default(),
            alone: Cell::default(),
            after: RefCell::default(),
        });
        window.connect_map(|window| {
            if let Some(surface) = window.surface().and_downcast::<gdk::Toplevel>() {
                surface.inhibit_system_shortcuts(None::<gdk::Event>);
            }
        });
        window.connect_child_notify(give_back);
        let weak = Rc::downgrade(&taken);
        window.connect_unmap(move |_| {
            if let Some(taken) = weak.upgrade() {
                taken.leave();
            }
        });
        let weak = Rc::downgrade(&taken);
        keys.connect_key_released(move |_, _, code, _| {
            if let Some(taken) = weak.upgrade() {
                taken.release(code);
            }
        });
        let focus = gtk::EventControllerLegacy::new();
        let weak = Rc::downgrade(&taken);
        focus.connect_event(move |_, event| {
            let change = event.downcast_ref::<gdk::FocusEvent>();
            let left = change.is_some_and(|change| !change.is_in());
            if let Some(taken) = weak.upgrade().filter(|_| left) {
                taken.leave();
            }
            glib::Propagation::Proceed
        });
        window.add_controller(focus);
        taken
    }

    pub fn press(
        &self,
        display: &gdk::Display,
        key: gdk::Key,
        code: u32,
        state: gdk::ModifierType,
    ) -> Press {
        if self.down.get() == Some(code) {
            return Press::Again;
        }
        let Heard::Chord(chord) = heard(display, key, code, state) else {
            let alone = matches!(key, gdk::Key::Super_L | gdk::Key::Super_R);
            self.alone.set(alone.then_some(code));
            return Press::Own;
        };
        self.alone.set(None);
        let [now, after] = ["", " (release)"].map(|when| self.bound(&chord, code, when));
        if now.is_none() && after.is_none() {
            return Press::Own;
        }
        self.down.set(Some(code));
        *self.after.borrow_mut() = after.map(|command| (code, command));
        Press::Bound(now)
    }

    fn command(&self, chord: &str) -> Option<String> {
        let bindings = self.bindings.get_or_init(sway::bindings);
        let found = bindings.iter().find(|binding| binding.chord == chord);
        found.map(|binding| binding.command.clone())
    }

    fn bound(&self, chord: &str, code: u32, when: &str) -> Option<String> {
        self.command(&format!("{chord}{when}"))
            .or_else(|| self.command(&format!("{}{when}", by_code(chord, code)?)))
    }

    fn release(&self, code: u32) {
        if self.down.get() == Some(code) {
            self.down.set(None);
        }
        let ended = self.after.borrow().as_ref().map(|(held, _)| *held) == Some(code);
        if ended {
            self.end();
        }
        if self.alone.take() == Some(code) {
            if let Some(command) = self.command("Super (release)") {
                (self.run)(&command);
            }
        }
    }

    fn end(&self) {
        let ended = self.after.borrow_mut().take();
        if let Some((_, command)) = ended {
            (self.run)(&command);
        }
    }

    fn leave(&self) {
        self.down.set(None);
        self.alone.set(None);
        self.end();
    }
}
