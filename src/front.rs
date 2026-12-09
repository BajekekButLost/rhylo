use std::sync::atomic::{AtomicBool, Ordering};

static DESKTOP: AtomicBool = AtomicBool::new(false);

pub fn set_desktop() {
    DESKTOP.store(true, Ordering::Relaxed);
}

pub fn desktop() -> bool {
    DESKTOP.load(Ordering::Relaxed)
}
