use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use desktop_shared::chord::base;
use solanum_common::run::Limit;
use solanum_common::sway::Binding;
use solanum_common::{fs as atomic, paths};

pub const MODE: &str = "NEW KEYS";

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

fn others(folder: &Path) -> Vec<(PathBuf, String)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_name() != "keys.conf")
        .filter(|entry| entry.path().extension().is_some_and(|end| end == "conf"))
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            Some((fs::canonicalize(entry.path()).ok()?, name))
        })
        .collect()
}

fn bound<'a>(line: &'a str, said: &'a str) -> Option<(&'a str, &'a str)> {
    let kinds = |word: &&str| matches!(*word, "bindsym" | "bindcode");
    if let Some((before, after)) = line.split_once(" - Bound ") {
        let kind = before.rsplit(' ').next().filter(kinds)?;
        return Some((kind, after.split_once(" to command `")?.0));
    }
    let (_, after) = line.split_once("Overwriting binding '")?;
    let kind = said.split_whitespace().find(kinds)?;
    Some((kind, after.split_once("' for device '")?.0))
}

fn written(binding: &Binding) -> Option<Written> {
    let folder = paths::yours("sway");
    let file = folder.join("keys.conf");
    let fresh = fs::create_dir_all(&folder).is_ok() && fs::File::create_new(&file).is_ok();
    let mine = fs::canonicalize(&file).ok();
    let others = others(&folder);
    let config = format!("{}/desktop/config", paths::SHARE);
    let output = Limit::secs(10)
        .most(16 << 20)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_LIBINPUT_NO_DEVICES", "1")
        .capture("sway", &["-C", "-d", "-c", &config]);
    if fresh && fs::metadata(&file).is_ok_and(|info| info.len() == 0) {
        let _ = fs::remove_file(&file);
    }
    let output = output.ok()?;
    let log = String::from_utf8_lossy(&output.stderr);
    let chord = base(&binding.chord);
    let release = binding.chord.contains(" (release)");
    let mut past = false;
    let mut late = None;
    let mut said = "";
    let mut found = None;
    for line in log.lines() {
        if let Some((_, path)) = line.split_once("Loading config from ") {
            let path = Path::new(path);
            if mine.as_deref() == Some(path) {
                past = true;
            } else if let Some((_, name)) = others.iter().find(|(each, _)| each == path) {
                late = past.then(|| name.clone());
            }
            continue;
        }
        if let Some((_, text)) = line.split_once("After replacement: ") {
            said = text;
            continue;
        }
        let Some((kind, keys)) = bound(line, said) else {
            continue;
        };
        let flags = carried(said, kind);
        let has = |flag: &str| flags.split_whitespace().any(|each| each == flag);
        let same = canon(kind, keys) == chord
            && has("--locked") == binding.locked
            && has("--release") == release;
        if same {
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

fn past(text: &str) -> &str {
    text.split_once([' ', '\t'])
        .map_or("", |(_, rest)| rest.trim_start())
}

pub fn made() -> HashSet<(String, String)> {
    let file = paths::yours("sway").join("keys.conf");
    let text = fs::read_to_string(file).unwrap_or_default();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut made = HashSet::new();
    for (at, line) in lines.iter().enumerate() {
        let kind = line.split([' ', '\t']).next();
        if !matches!(kind, Some("bindsym" | "bindcode")) {
            continue;
        }
        let name = at
            .checked_sub(1)
            .and_then(|at| lines[at].strip_prefix("#:"))
            .map(str::trim_start);
        let moved = at
            .checked_sub(2)
            .is_some_and(|at| name.is_some() && lines[at].starts_with("unbind"));
        if moved {
            continue;
        }
        let mut rest = past(line);
        while rest.starts_with("--") {
            rest = past(rest);
        }
        let command = past(rest);
        let name = name.filter(|name| !name.is_empty()).unwrap_or(command);
        made.insert((name.to_string(), command.to_string()));
    }
    made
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

pub fn save(binding: &Binding, chord: &str) -> io::Result<()> {
    let folder = paths::yours("sway");
    fs::create_dir_all(&folder)?;
    let file = folder.join("keys.conf");
    let mut text = match fs::read(&file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        read => read?,
    };
    if text.last().is_some_and(|last| *last != b'\n') {
        text.push(b'\n');
    }
    let (unbind, flags) = unbind(binding);
    let block = format!(
        "{unbind}\n#: {}\nbindsym --no-warn{flags} {chord} {}\n",
        binding.name, binding.command
    );
    text.extend_from_slice(block.as_bytes());
    atomic::write(&file, &text)
}
