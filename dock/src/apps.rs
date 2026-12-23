use desktop_shared::apps::{Entries, Entry};

use crate::desk::Window;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub key: String,
    pub entry: Option<Entry>,
    pub name: String,
    pub windows: Vec<Window>,
    pub pinned: bool,
}

impl App {
    pub fn focused(&self) -> Option<usize> {
        self.windows.iter().position(|window| window.focused)
    }

    pub fn urgent(&self) -> bool {
        self.windows.iter().any(|window| window.urgent)
    }
}

pub fn group(entries: &mut Entries, pinned: &[String], windows: &[Window]) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    for name in pinned {
        let Some(entry) = entries.find(name) else {
            continue;
        };
        let key = entry.id.to_lowercase();
        if apps.iter().all(|app| app.key != key) {
            apps.push(App {
                key,
                name: entry.name.clone(),
                entry: Some(entry),
                windows: Vec::new(),
                pinned: true,
            });
        }
    }
    for window in windows {
        let entry = entries.find(&window.app);
        let key = match &entry {
            Some(entry) => entry.id.to_lowercase(),
            None if window.app.is_empty() => format!("window {}", window.id),
            None => format!("app {}", window.app.to_lowercase()),
        };
        let at = apps.iter().position(|app| app.key == key);
        let at = at.unwrap_or_else(|| {
            let name = match &entry {
                Some(entry) => entry.name.clone(),
                None if window.app.is_empty() => window.title.clone(),
                None => window.app.clone(),
            };
            apps.push(App {
                key,
                entry,
                name,
                windows: Vec::new(),
                pinned: false,
            });
            apps.len() - 1
        });
        apps[at].windows.push(window.clone());
    }
    apps
}
