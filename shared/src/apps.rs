use std::collections::HashMap;

use solanum_common::look::gtk::gio;
use solanum_common::look::gtk::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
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
    pub fn forget(&mut self) {
        *self = Entries::default();
    }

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
