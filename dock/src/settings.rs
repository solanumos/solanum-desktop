use solanum_common::config::Conf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Auto,
    Always,
    Off,
}

pub struct Settings {
    pub show: Show,
    pub pinned: Vec<String>,
}

impl Settings {
    pub fn load() -> Settings {
        let conf = Conf::load("desktop", "dock.conf");
        let show = match conf.word("show", &["auto", "always", "off"]).as_deref() {
            Some("always") => Show::Always,
            Some("off") => Show::Off,
            _ => Show::Auto,
        };
        let pinned = conf.text("pinned").unwrap_or_default();
        Settings {
            show,
            pinned: pinned.split_whitespace().map(String::from).collect(),
        }
    }
}
