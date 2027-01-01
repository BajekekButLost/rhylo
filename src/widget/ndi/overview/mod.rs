mod gpu;
mod look;
pub(super) mod page;
mod peers;
mod screen;
mod snapshot;
mod usage;
mod view;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

pub use self::screen::Screen;
pub use self::snapshot::{Lines, Pace, Rendering, Snapshot, Song, Stream, System};
use self::usage::Usage;
use crate::anim::Rgb;
use crate::app::App;
use crate::theme::Theme;

pub const PUBLISH_EVERY: Duration = Duration::from_millis(200);
const SAMPLE_EVERY: Duration = Duration::from_secs(1);
const FIRST_SAMPLE: Duration = Duration::from_millis(300);

#[derive(Default)]
struct State {
    snapshot: Option<Snapshot>,
    theme: Option<Theme>,
    terminal: Option<Rgb>,
    system: System,
    addresses: Vec<String>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    reset: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone)]
pub struct Feed {
    shared: Arc<Shared>,
}

impl Feed {
    pub fn start(pci: String) -> Self {
        let shared = Arc::new(Shared::default());
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new().name("rhylo-usage".into()).spawn(move || sample(&weak, &pci));
        Self { shared }
    }

    pub fn publish(&self, snapshot: Snapshot, app: &App) {
        let mut state = self.shared.lock();
        state.theme = Some(Theme::build(&app.cfg.appearance, app.artwork.as_ref().map(|a| a.palette), state.terminal));
        state.snapshot = Some(snapshot);
    }

    pub fn latest(&self) -> Option<Snapshot> {
        let state = self.shared.lock();
        let mut snapshot = state.snapshot.clone()?;
        snapshot.system = state.system;
        if snapshot.stream.receivers > 0 {
            snapshot.stream.addresses = state.addresses.clone();
        }
        Some(snapshot)
    }

    pub fn reset_counters(&self) {
        self.shared.reset.store(true, Ordering::Relaxed);
    }

    pub fn take_reset(&self) -> bool {
        self.shared.reset.swap(false, Ordering::Relaxed)
    }

    fn theme(&self) -> Option<Theme> {
        self.shared.lock().theme
    }

    fn set_terminal(&self, background: Option<Rgb>) {
        self.shared.lock().terminal = background;
    }
}

fn sample(shared: &Weak<Shared>, pci: &str) {
    let mut usage = Usage::new(pci);
    std::thread::sleep(FIRST_SAMPLE);
    loop {
        let Some(receivers) = shared.upgrade().map(|s| s.lock().snapshot.as_ref().map_or(0, |n| n.stream.receivers)) else { return };
        let system = usage.sample(Instant::now());
        let addresses = if receivers > 0 { peers::addresses() } else { Vec::new() };
        {
            let Some(shared) = shared.upgrade() else { return };
            let mut state = shared.lock();
            state.system = system;
            state.addresses = addresses;
        }
        std::thread::sleep(SAMPLE_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_is_taken_once() {
        let feed = Feed { shared: Arc::default() };
        assert!(!feed.take_reset());
        feed.clone().reset_counters();
        assert!(feed.take_reset());
        assert!(!feed.take_reset());
        assert_eq!(feed.latest(), None);
    }
}
