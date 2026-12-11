use solanum_common::config::Conf;

pub struct Settings {
    pub pinned: Vec<String>,
}

impl Settings {
    pub fn load() -> Settings {
        let conf = Conf::load("desktop", "dock.conf");
        let pinned = conf.text("pinned").unwrap_or_default();
        Settings {
            pinned: pinned.split_whitespace().map(String::from).collect(),
        }
    }
}
