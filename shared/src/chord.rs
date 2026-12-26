use solanum_common::look::gtk::gdk;
use solanum_common::look::gtk::glib::translate::IntoGlib;
use solanum_common::look::gtk::prelude::*;

const HELD: [(gdk::ModifierType, &str); 4] = [
    (gdk::ModifierType::SUPER_MASK, "Super"),
    (gdk::ModifierType::CONTROL_MASK, "Ctrl"),
    (gdk::ModifierType::ALT_MASK, "Alt"),
    (gdk::ModifierType::SHIFT_MASK, "Shift"),
];
const MODIFIERS: [&str; 6] = ["Shift", "Control", "Alt", "Super", "Meta", "Hyper"];
const MEDIA: &str = "XF86";
const MEDIA_FROM: u32 = 0x1008_0000;

pub enum Heard {
    Wait,
    Cancel,
    Bare,
    Chord(String),
}

fn modifier(name: &str) -> bool {
    let first = name.split('_').next().unwrap_or(name);
    MODIFIERS.contains(&first) || name.starts_with("ISO_Level") || name.ends_with("_Lock")
}

fn plain(display: &gdk::Display, key: gdk::Key, code: u32) -> gdk::Key {
    display
        .map_keycode(code)
        .and_then(|keys| keys.into_iter().find(|(entry, _)| entry.level() == 0))
        .map_or(key, |(_, plain)| plain)
}

fn called(key: gdk::Key) -> Option<String> {
    let name = key.name()?;
    let media = key.into_glib() >= MEDIA_FROM && !name.starts_with(MEDIA);
    let mut letters = name.chars();
    let first = letters.next()?.to_uppercase();
    Some(if media {
        format!("{MEDIA}{name}")
    } else {
        first.chain(letters).collect()
    })
}

fn alone(name: &str) -> bool {
    let function = name
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    function || name.starts_with(MEDIA) || name == "Print"
}

pub fn heard(display: &gdk::Display, key: gdk::Key, code: u32, state: gdk::ModifierType) -> Heard {
    let Some(name) = key.name() else {
        return Heard::Wait;
    };
    if modifier(&name) {
        return Heard::Wait;
    }
    let held: Vec<&str> = HELD
        .iter()
        .filter(|(mask, _)| state.contains(*mask))
        .map(|(_, word)| *word)
        .collect();
    if key == gdk::Key::Escape && held.is_empty() {
        return Heard::Cancel;
    }
    let Some(name) = called(plain(display, key, code)) else {
        return Heard::Wait;
    };
    if held.iter().all(|word| *word == "Shift") && !alone(&name) {
        return Heard::Bare;
    }
    let mut chord = held.join("+");
    if !chord.is_empty() {
        chord.push('+');
    }
    chord.push_str(&name);
    Heard::Chord(chord)
}

fn printed(code: u32) -> Option<String> {
    match code {
        10..=18 => Some((code - 9).to_string()),
        19 => Some(String::from("0")),
        49 => Some(String::from("`")),
        _ => None,
    }
}

pub fn by_code(chord: &str, code: u32) -> Option<String> {
    let (held, _) = chord.rsplit_once('+')?;
    Some(format!("{held}+{}", printed(code)?))
}

pub fn base(chord: &str) -> &str {
    chord.split(" (").next().unwrap_or(chord)
}
