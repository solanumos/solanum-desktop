use solanum_common::config::Conf;

pub struct Settings {
    pub top: &'static str,
}

impl Settings {
    pub fn load() -> Settings {
        let conf = Conf::load("desktop", "edges.conf");
        Settings {
            top: match conf.word("snap_top", &["fill", "half"]).as_deref() {
                Some("half") => "top",
                _ => "full",
            },
        }
    }
}
