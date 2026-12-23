use std::sync::OnceLock;

const RENDERER: &str = "GSK_RENDERER";

static OURS: OnceLock<bool> = OnceLock::new();

pub fn choose() {
    let ours = std::env::var_os(RENDERER).is_none();
    if ours {
        unsafe { std::env::set_var(RENDERER, "cairo") };
    }
    let _ = OURS.set(ours);
}

pub fn without() -> &'static [&'static str] {
    if OURS.get() == Some(&true) {
        &["env", "-u", RENDERER]
    } else {
        &[]
    }
}
