use std::fs::{self, OpenOptions};
use std::io::{self, Write};

use solanum_common::look::gtk::gdk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::paths;
use solanum_common::sway::Binding;

pub const MODE: &str = "solanum-keys";
const HELD: [(gdk::ModifierType, &str); 4] = [
    (gdk::ModifierType::SUPER_MASK, "Super"),
    (gdk::ModifierType::CONTROL_MASK, "Ctrl"),
    (gdk::ModifierType::ALT_MASK, "Alt"),
    (gdk::ModifierType::SHIFT_MASK, "Shift"),
];
const MODIFIERS: [&str; 6] = ["Shift", "Control", "Alt", "Super", "Meta", "Hyper"];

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

fn alone(name: &str) -> bool {
    let function = name
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    function || name.starts_with("XF86") || name == "Print"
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
    let Some(name) = plain(display, key, code).name() else {
        return Heard::Wait;
    };
    let mut letters = name.chars();
    let Some(first) = letters.next() else {
        return Heard::Wait;
    };
    let name: String = first.to_uppercase().chain(letters).collect();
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

pub fn base(chord: &str) -> &str {
    chord.split(" (").next().unwrap_or(chord)
}

fn flags(binding: &Binding) -> String {
    let mut flags = String::new();
    if binding.locked {
        flags.push_str(" --locked");
    }
    if binding.chord.ends_with(" (release)") {
        flags.push_str(" --release");
    }
    flags
}

fn unbind(binding: &Binding) -> String {
    let chord = base(&binding.chord);
    let (held, key) = chord.rsplit_once('+').unwrap_or(("", chord));
    let code = match key {
        "0" => Some(19),
        "`" => Some(49),
        _ => key
            .parse::<u32>()
            .ok()
            .filter(|digit| (1..=9).contains(digit))
            .map(|digit| digit + 9)
            .or_else(|| key.strip_prefix("code ").and_then(|code| code.parse().ok())),
    };
    let (kind, key) = match code {
        Some(code) => ("unbindcode", code.to_string()),
        None => ("unbindsym", key.to_string()),
    };
    let keys = if held.is_empty() {
        key
    } else {
        format!("{held}+{key}")
    };
    format!("{kind}{} {keys}", flags(binding))
}

pub fn save(binding: &Binding, chord: &str) -> io::Result<()> {
    let folder = paths::yours("sway");
    fs::create_dir_all(&folder)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("keys.conf"))?;
    writeln!(file, "{}", unbind(binding))?;
    writeln!(file, "#: {}", binding.name)?;
    writeln!(
        file,
        "bindsym --no-warn{} {chord} {}",
        flags(binding),
        binding.command
    )
}
