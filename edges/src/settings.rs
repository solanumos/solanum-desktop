use std::time::Duration;

use solanum_common::config::Conf;

use crate::spots::Corner;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Launcher,
    Desktop,
    Lock,
    Notifications,
    Overview,
}

const ACTIONS: [&str; 6] = [
    "off",
    "launcher",
    "desktop",
    "lock",
    "notifications",
    "overview",
];

fn key(corner: Corner) -> &'static str {
    match corner {
        Corner::TopLeft => "hot_corner_top_left",
        Corner::TopRight => "hot_corner_top_right",
        Corner::BottomLeft => "hot_corner_bottom_left",
        Corner::BottomRight => "hot_corner_bottom_right",
    }
}

pub struct Settings {
    pub top: &'static str,
    pub wait: Duration,
    pub full_screen: bool,
    actions: [Option<Action>; 4],
}

impl Settings {
    pub fn load() -> Settings {
        let conf = Conf::load("desktop", "edges.conf");
        let action = |corner: Corner| match conf.word(key(corner), &ACTIONS).as_deref() {
            Some("launcher") => Some(Action::Launcher),
            Some("desktop") => Some(Action::Desktop),
            Some("lock") => Some(Action::Lock),
            Some("notifications") => Some(Action::Notifications),
            Some("overview") => Some(Action::Overview),
            _ => None,
        };
        Settings {
            top: match conf.word("snap_top", &["fill", "half"]).as_deref() {
                Some("half") => "top",
                _ => "full",
            },
            wait: Duration::from_millis(conf.number("hot_corner_wait", 150..=1000).unwrap_or(300)),
            full_screen: conf.yes("hot_corner_fullscreen").unwrap_or(false),
            actions: Corner::ALL.map(action),
        }
    }

    pub fn action(&self, corner: Corner) -> Option<Action> {
        self.actions[corner as usize]
    }
}
