const RENDERER: &str = "GSK_RENDERER";

pub fn choose() {
    if std::env::var_os(RENDERER).is_none() {
        unsafe { std::env::set_var(RENDERER, "cairo") };
    }
}
