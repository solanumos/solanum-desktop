use std::collections::HashMap;

use solanum_common::look::gtk::gio;
use solanum_common::look::gtk::prelude::*;

use crate::desk::Window;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}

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

#[derive(Default)]
pub struct Entries {
    known: HashMap<String, Option<Entry>>,
    all: Option<Vec<gio::DesktopAppInfo>>,
}

fn entry(info: &gio::DesktopAppInfo) -> Option<Entry> {
    let icon = info
        .icon()
        .and_then(|icon| gio::prelude::IconExt::to_string(&icon));
    Some(Entry {
        id: info.id()?.to_string(),
        name: info.name().to_string(),
        icon: icon.map(String::from),
    })
}

impl Entries {
    pub fn find(&mut self, name: &str) -> Option<Entry> {
        if let Some(found) = self.known.get(name) {
            return found.clone();
        }
        let found = self.look(name);
        self.known.insert(name.to_string(), found.clone());
        found
    }

    fn look(&mut self, name: &str) -> Option<Entry> {
        let bare = name.strip_suffix(".desktop").unwrap_or(name);
        if bare.is_empty() || bare.contains('/') {
            return None;
        }
        let lower = bare.to_lowercase();
        let direct = [bare, lower.as_str()]
            .into_iter()
            .find_map(|id| gio::DesktopAppInfo::new(&format!("{id}.desktop")));
        if let Some(info) = direct {
            return entry(&info);
        }
        let all = self.all.get_or_insert_with(|| {
            gio::AppInfo::all()
                .into_iter()
                .filter_map(|info| info.downcast::<gio::DesktopAppInfo>().ok())
                .collect()
        });
        all.iter()
            .find(|info| {
                info.startup_wm_class()
                    .is_some_and(|class| class.eq_ignore_ascii_case(bare))
            })
            .and_then(entry)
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
