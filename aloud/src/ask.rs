use std::io::Read;

use solanum_common::look::gtk::gio;
use solanum_common::look::gtk::prelude::*;

#[derive(Default)]
pub struct Ask {
    pub title: String,
    pub hint: String,
    pub apps: bool,
    pub writes: bool,
    pub index: bool,
    pub at: usize,
    pub prefix: Vec<String>,
}

pub struct Row {
    pub text: String,
    pub app: Option<String>,
}

impl Ask {
    pub fn read(mut words: impl Iterator<Item = String>) -> Ask {
        let mut ask = Ask {
            title: words.next().unwrap_or_default(),
            ..Ask::default()
        };
        while let Some(word) = words.next() {
            let (name, value) = match word.split_once('=') {
                Some((name, value)) => (name.to_string(), Some(value.to_string())),
                None => (word, None),
            };
            let mut value = || value.clone().or_else(|| words.next()).unwrap_or_default();
            match name.as_str() {
                "--apps" => ask.apps = true,
                "--index" => ask.index = true,
                "--lines" => ask.writes = value() == "0",
                "--select-index" => ask.at = value().parse().unwrap_or_default(),
                "--placeholder" => ask.hint = value(),
                "--launch-prefix" => {
                    ask.prefix = value().split_whitespace().map(String::from).collect();
                }
                _ => {}
            }
        }
        ask
    }

    pub fn rows(&self) -> Vec<Row> {
        if self.apps {
            return apps();
        }
        let mut text = Vec::new();
        if !self.writes {
            let _ = std::io::stdin().read_to_end(&mut text);
        }
        let row = |text: &str| Row {
            text: text.split('\0').next().unwrap_or_default().to_string(),
            app: None,
        };
        String::from_utf8_lossy(&text).lines().map(row).collect()
    }
}

fn apps() -> Vec<Row> {
    let shown = gio::AppInfo::all()
        .into_iter()
        .filter(|app| app.should_show());
    let mut all: Vec<Row> = shown
        .filter_map(|app| {
            Some(Row {
                text: app.name().to_string(),
                app: Some(app.id()?.to_string()),
            })
        })
        .collect();
    all.sort_by_key(|row| row.text.to_lowercase());
    all
}
