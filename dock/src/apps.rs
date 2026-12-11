use crate::desk::Window;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub key: String,
    pub name: String,
    pub windows: Vec<Window>,
}

pub fn group(windows: &[Window]) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    for window in windows {
        let key = if window.app.is_empty() {
            format!("window {}", window.id)
        } else {
            format!("app {}", window.app.to_lowercase())
        };
        let at = apps.iter().position(|app| app.key == key);
        let at = at.unwrap_or_else(|| {
            let name = if window.app.is_empty() {
                window.title.clone()
            } else {
                window.app.clone()
            };
            apps.push(App {
                key,
                name,
                windows: Vec::new(),
            });
            apps.len() - 1
        });
        apps[at].windows.push(window.clone());
    }
    apps
}
