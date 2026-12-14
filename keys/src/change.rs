use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use solanum_common::look::gtk::gdk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::paths;
use solanum_common::run::Limit;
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

fn canon(kind: &str, keys: &str) -> String {
    let mut parts: Vec<&str> = keys.split('+').collect();
    let key = parts.pop().unwrap_or_default();
    let held: Vec<&str> = parts
        .iter()
        .map(|part| match *part {
            "Mod4" => "Super",
            "Control" => "Ctrl",
            "Mod1" => "Alt",
            other => other,
        })
        .collect();
    let key = match (kind, key.parse::<u32>()) {
        ("bindcode", Ok(19)) => String::from("0"),
        ("bindcode", Ok(code @ 10..=18)) => (code - 9).to_string(),
        ("bindcode", Ok(49)) => String::from("`"),
        ("bindcode", _) => format!("code {key}"),
        _ if key.starts_with("Super_") => String::from("Super"),
        _ => {
            let mut letters = key.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        }
    };
    let mut words: Vec<&str> = ["Super", "Ctrl", "Alt", "Shift"]
        .into_iter()
        .filter(|word| held.contains(word))
        .collect();
    for part in &held {
        if !words.contains(part) {
            words.push(part);
        }
    }
    words.push(&key);
    words.join("+")
}

fn carried(said: &str, kind: &str) -> String {
    said.split_whitespace()
        .skip_while(|word| *word != kind)
        .skip(1)
        .take_while(|word| word.starts_with("--"))
        .filter(|word| *word != "--no-warn")
        .fold(String::new(), |mut flags, word| {
            flags.push(' ');
            flags.push_str(word);
            flags
        })
}

fn own(said: &str, kind: &str) -> bool {
    let mode: Vec<&str> = said
        .split_whitespace()
        .take_while(|word| *word != kind)
        .skip(1)
        .filter(|word| !word.starts_with("--"))
        .map(|word| word.trim_matches(['"', '\'']))
        .collect();
    mode.is_empty() || mode == ["default"]
}

struct Written {
    kind: String,
    keys: String,
    flags: String,
    own: bool,
    late: Option<String>,
}

pub enum Kept {
    Mode,
    Late(String),
}

fn after(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let conf = Path::new(&name)
                .extension()
                .is_some_and(|end| end == "conf");
            conf && name.as_encoded_bytes() > b"keys.conf".as_slice()
        })
        .filter_map(|entry| fs::canonicalize(entry.path()).ok())
        .collect()
}

fn written(binding: &Binding) -> Option<Written> {
    let config = format!("{}/desktop/config", paths::SHARE);
    let output = Limit::secs(10)
        .most(16 << 20)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_LIBINPUT_NO_DEVICES", "1")
        .capture("sway", &["-C", "-d", "-c", &config])
        .ok()?;
    let log = String::from_utf8_lossy(&output.stderr);
    let chord = base(&binding.chord);
    let release = binding.chord.contains(" (release)");
    let folder = paths::yours("sway");
    let mine = fs::canonicalize(folder.join("keys.conf")).ok();
    let later = if mine.is_some() {
        Vec::new()
    } else {
        after(&folder)
    };
    let mut past = false;
    let mut late = None;
    let mut said = "";
    let mut found = None;
    for line in log.lines() {
        if let Some((_, path)) = line.split_once("Loading config from ") {
            let path = Path::new(path);
            let ours = mine.as_deref() == Some(path);
            past |= ours;
            late = None;
            if !ours && (past || later.iter().any(|each| each == path)) {
                late = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
            }
            continue;
        }
        if let Some((_, text)) = line.split_once("After replacement: ") {
            said = text;
            continue;
        }
        let Some((before, after)) = line.split_once(" - Bound ") else {
            continue;
        };
        let kind = before.rsplit(' ').next().unwrap_or_default();
        let Some((keys, _)) = after.split_once(" to command `") else {
            continue;
        };
        let flags = carried(said, kind);
        let has = |flag: &str| flags.split_whitespace().any(|each| each == flag);
        let same = canon(kind, keys) == chord
            && has("--locked") == binding.locked
            && has("--release") == release;
        if same && matches!(kind, "bindsym" | "bindcode") {
            found = Some(Written {
                kind: kind.to_string(),
                keys: keys.to_string(),
                own: own(said, kind),
                late: late.clone(),
                flags,
            });
        }
    }
    found
}

pub fn kept(binding: &Binding) -> Option<Kept> {
    let written = written(binding)?;
    if !written.own {
        return Some(Kept::Mode);
    }
    written.late.map(Kept::Late)
}

fn unbind(binding: &Binding) -> (String, String) {
    if let Some(written) = written(binding) {
        let line = format!("un{}{} {}", written.kind, written.flags, written.keys);
        return (line, written.flags);
    }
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
    let flags = flags(binding);
    (format!("{kind}{flags} {keys}"), flags)
}

fn ended(file: &mut File) -> io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(true);
    }
    let mut last = [0];
    file.seek(SeekFrom::End(-1))?;
    file.read_exact(&mut last)?;
    Ok(last == *b"\n")
}

pub fn save(binding: &Binding, chord: &str) -> io::Result<()> {
    let folder = paths::yours("sway");
    fs::create_dir_all(&folder)?;
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(folder.join("keys.conf"))?;
    let start = if ended(&mut file)? { "" } else { "\n" };
    let (unbind, flags) = unbind(binding);
    let block = format!(
        "{start}{unbind}\n#: {}\nbindsym --no-warn{flags} {chord} {}\n",
        binding.name, binding.command
    );
    file.write_all(block.as_bytes())
}
