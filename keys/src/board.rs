use desktop_shared::Sizes;
use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;

const UNIT: i32 = 32;
const UNITS: i32 = 15;
const GAP: i32 = 4;
const ROWS: [&str; 6] = [
    "Esc:1.5 F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Print=Prt:1.5",
    "` 1 2 3 4 5 6 7 8 9 0 - = Backspace=Bksp:2",
    "Tab:1.5 Q W E R T Y U I O P [ ] \\:1.5",
    "Caps:1.75 A S D F G H J K L ; ' Enter:2.25",
    "Shift:2.25 Z X C V B N M , . / Up=↑ Shift:1.75",
    "Ctrl:1.5 Super:1.5 Alt:1.5 Space:6 Alt:1.5 Left=← Down=↓ Right=→",
];
const NAMES: [(&str, &str); 14] = [
    ("Return", "Enter"),
    ("Escape", "Esc"),
    ("BackSpace", "Backspace"),
    ("Caps_Lock", "Caps"),
    ("Grave", "`"),
    ("Minus", "-"),
    ("Equal", "="),
    ("Bracketleft", "["),
    ("Bracketright", "]"),
    ("Backslash", "\\"),
    ("Semicolon", ";"),
    ("Apostrophe", "'"),
    ("Comma", ","),
    ("Period", "."),
];

const SPOKEN: [(&str, &str); 12] = [
    ("Return", "Enter"),
    ("Escape", "Esc"),
    ("XF86AudioRaiseVolume", "Volume up"),
    ("XF86AudioLowerVolume", "Volume down"),
    ("XF86AudioMute", "Mute"),
    ("XF86AudioMicMute", "Microphone mute"),
    ("XF86AudioPlay", "Play"),
    ("XF86AudioNext", "Next"),
    ("XF86AudioPrev", "Previous"),
    ("XF86MonBrightnessUp", "Brightness up"),
    ("XF86MonBrightnessDown", "Brightness down"),
    ("XF86PowerOff", "Power"),
];

pub fn spoken(chord: &str) -> String {
    let (keys, when) = chord.split_at(chord.find(" (").unwrap_or(chord.len()));
    let name = |part: &str| {
        let found = SPOKEN.iter().find(|(name, _)| *name == part);
        found.map_or(part, |(_, word)| *word).to_string()
    };
    let keys: Vec<String> = keys.split('+').map(name).collect();
    keys.join("+") + when
}

fn id(part: &str) -> String {
    if let Some((_, id)) = NAMES.iter().find(|(name, _)| *name == part) {
        return (*id).to_string();
    }
    match part {
        "Slash" => "/".to_string(),
        _ if part.chars().count() == 1 => part.to_uppercase(),
        _ => part.to_string(),
    }
}

pub struct Board {
    pub root: gtk::Box,
    caps: Vec<(&'static str, gtk::Label)>,
}

impl Board {
    pub fn wide(sizes: Sizes) -> i32 {
        UNITS * (sizes.text(UNIT) + GAP) - GAP
    }

    pub fn build(sizes: Sizes) -> Board {
        let unit = sizes.text(UNIT);
        let root = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        root.add_css_class("board");
        root.set_halign(gtk::Align::Start);
        let mut caps = Vec::new();
        for keys in ROWS {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
            for token in keys.split(' ') {
                let (key, wide) = token.rsplit_once(':').unwrap_or((token, "1"));
                let wide = wide.parse().unwrap_or(1.0) * f64::from(unit + GAP);
                let (id, text) = key
                    .split_once('=')
                    .filter(|(id, _)| !id.is_empty())
                    .unwrap_or((key, key));
                let cap = gtk::Label::new(Some(text));
                cap.add_css_class("key");
                cap.add_css_class("cap");
                cap.set_size_request(wide as i32 - GAP, unit);
                row.append(&cap);
                caps.push((id, cap));
            }
            row.set_direction(gtk::TextDirection::Ltr);
            root.append(&row);
        }
        Board { root, caps }
    }

    pub fn show(&self, chord: &str) {
        let chord = chord.split(" (").next().unwrap_or_default();
        let lit: Vec<String> = chord.split('+').map(id).collect();
        for (id, cap) in &self.caps {
            if lit.iter().any(|each| each == id) {
                cap.add_css_class("lit");
            } else {
                cap.remove_css_class("lit");
            }
        }
    }
}
