use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Result;
use smithay_client_toolkit::reexports::calloop::channel;

use super::overview::{self, Feed, Snapshot};
use super::sdk::Fault;
use crate::app::App;
use crate::app::mirror::Tracker;
use crate::config::{Config, GraphicsCard, NdiBackground, NdiConfig, NdiPart};
use crate::desktop::ndi_view::{Command, Page, Tone};
use crate::origin::Origin;
use crate::widget::options::Options;
use crate::widget::shared::{Core, Event};

const STACK: usize = 8 * 1024 * 1024;
const LAST_WORD: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    Missing,
    Outdated,
    Refused,
    Taken(String),
    Crashed,
    Other(String),
}

impl Trouble {
    fn of(e: &anyhow::Error) -> Self {
        match e.downcast_ref::<Fault>() {
            Some(Fault::Missing) => Self::Missing,
            Some(Fault::Outdated(_)) => Self::Outdated,
            Some(Fault::Refused) => Self::Refused,
            Some(Fault::Taken(name)) => Self::Taken(name.clone()),
            None => Self::Other(format!("{e:#}")),
        }
    }

    pub fn title(&self) -> String {
        match self {
            Self::Missing => "The NDI runtime isn't installed".into(),
            Self::Outdated => "The NDI runtime is too old".into(),
            Self::Refused => "The NDI runtime didn't start".into(),
            Self::Taken(name) => format!("The NDI name “{name}” is taken"),
            Self::Crashed => "The NDI stream stopped unexpectedly".into(),
            Self::Other(_) => "The NDI stream couldn't run".into(),
        }
    }

    pub fn hint(&self) -> String {
        match self {
            Self::Missing if matches!(crate::origin::current(), Origin::Flatpak { .. }) => "Rhylo needs libndi.so.6 to stream, and the Flatpak only sees your home folder. Put the file from ndi.video in a folder there, set NDI_RUNTIME_DIR_V6 to that folder with flatpak override --env, then start Rhylo again.".into(),
            Self::Missing => "Rhylo needs libndi.so.6 to stream. Install it from ndi.video or your distribution, such as ndi-sdk on the AUR, then retry. If it is in an unusual place, point NDI_RUNTIME_DIR_V6 at its folder and start Rhylo again.".into(),
            Self::Outdated => "Rhylo needs NDI 5 or newer. Update the runtime, then start Rhylo again.".into(),
            Self::Refused => "The runtime needs a processor with SSE4.2.".into(),
            Self::Taken(_) => "Another program on this computer, perhaps a Rhylo widget, already streams under this name. Close it or choose another source name below, then retry.".into(),
            Self::Crashed => "The app itself is not affected. Retry starts the stream again.".into(),
            Self::Other(e) => e.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub enum Phase {
    #[default]
    Stopped,
    Starting,
    Running,
    Failed(Trouble),
}

impl Phase {
    fn page(&self) -> Page {
        let plain = |tone, title: &str, detail: String| Page {
            tone,
            title: title.into(),
            detail,
            groups: Vec::new(),
        };
        match self {
            Self::Stopped => Page::default(),
            Self::Starting => plain(Tone::Busy, "Starting", "Opening the graphics card and the NDI runtime.".into()),
            Self::Running => plain(Tone::Ready, "Running", "Reading how the stream is doing.".into()),
            Self::Failed(t) => plain(Tone::Failed, &t.title(), t.hint()),
        }
    }
}

#[derive(Default)]
pub struct Report {
    phase: Mutex<(u64, Phase)>,
    feed: Mutex<Option<Feed>>,
}

impl Report {
    pub fn running(&self) {
        self.set(Phase::Running);
    }

    pub fn show(&self, feed: Option<Feed>) {
        if let Ok(mut slot) = self.feed.lock() {
            *slot = feed;
        }
    }

    fn latest(&self) -> Option<Snapshot> {
        self.feed.lock().ok()?.as_ref()?.latest()
    }

    fn set(&self, phase: Phase) {
        if let Ok(mut slot) = self.phase.lock() {
            slot.0 += 1;
            slot.1 = phase;
        }
    }

    fn newer_than(&self, seen: u64) -> Option<(u64, Phase)> {
        self.phase.lock().ok().filter(|p| p.0 != seen).map(|p| p.clone())
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Setup {
    source: String,
    card: GraphicsCard,
}

impl Setup {
    fn of(cfg: &Config) -> Self {
        Self {
            source: cfg.ndi.source_name(),
            card: cfg.desktop.graphics_card,
        }
    }
}

struct Session {
    tx: channel::Sender<Event>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    report: Arc<Report>,
    seen: u64,
    setup: Setup,
    look: NdiConfig,
    tracker: Tracker,
    watched: bool,
    snapshot: Option<Snapshot>,
}

pub fn options(cfg: &NdiConfig) -> Options {
    let (w, h) = cfg.size();
    let part = |p: NdiPart| match p {
        NdiPart::App => "auto",
        NdiPart::On => "on",
        NdiPart::Off => "off",
    };
    let mut opts = Options::default();
    let pairs = [
        ("full", "on".to_string()),
        ("size", format!("{w}x{h}")),
        ("ndi-fps", cfg.rate().to_string()),
        ("ndi-scale", cfg.zoom().to_string()),
        ("background", if cfg.background == NdiBackground::Transparent { "none" } else { "scenery" }.into()),
        ("hide-when-idle", if cfg.hide_when_idle { "on" } else { "off" }.into()),
        ("cover", part(cfg.cover).into()),
        ("title", part(cfg.title).into()),
        ("progress", part(cfg.progress).into()),
        ("buttons", part(cfg.buttons).into()),
        ("volume", part(cfg.volume).into()),
        ("lyrics", part(cfg.lyrics).into()),
    ];
    for (name, value) in pairs {
        let _ = opts.set(name, &value);
    }
    opts.ndi = Some(cfg.source_name());
    opts
}

impl Session {
    fn start(app: &App) -> Self {
        let (tx, rx) = channel::channel::<Event>();
        let setup = Setup::of(&app.cfg);
        let look = app.cfg.ndi.clone();
        let (w, h) = options(&look).ndi_size();
        log::info!("starting the NDI stream “{}” at {w}x{h}, {} fps", setup.source, look.rate());
        let stop = Arc::new(AtomicBool::new(false));
        let report = Arc::new(Report::default());
        report.set(Phase::Starting);
        let mut tracker = Tracker::default();
        if let Some(first) = tracker.changes(app) {
            let _ = tx.send(Event::Reflect(first));
        }
        let job = {
            let (tx, stop, report, setup) = (tx.clone(), stop.clone(), report.clone(), setup.clone());
            let (opts, cfg) = (options(&look), app.cfg.clone());
            let runtime = tokio::runtime::Handle::current();
            move || {
                let _runtime = runtime.enter();
                let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
                    let core = Core::mirror(opts, cfg, tx);
                    super::serve(core, rx, setup.source, setup.card, &|| stop.load(Ordering::Relaxed), Some(report.clone()))
                }));
                report.set(match outcome {
                    Ok(Ok(())) => {
                        log::info!("the NDI stream ended");
                        Phase::Stopped
                    }
                    Ok(Err(e)) => {
                        log::error!("the NDI stream failed: {e:#}");
                        Phase::Failed(Trouble::of(&e))
                    }
                    Err(_) => {
                        log::error!("the NDI stream stopped after a panic");
                        Phase::Failed(Trouble::Crashed)
                    }
                });
            }
        };
        let thread = match std::thread::Builder::new().name("rhylo-ndi".into()).stack_size(STACK).spawn(job) {
            Ok(t) => Some(t),
            Err(e) => {
                report.set(Phase::Failed(Trouble::Other(format!("No thread could be started: {e}"))));
                None
            }
        };
        Self {
            tx,
            stop,
            thread,
            report,
            seen: 0,
            setup,
            look,
            tracker,
            watched: false,
            snapshot: None,
        }
    }

    fn watch(&mut self, on: bool) {
        if self.watched != on {
            self.watched = on;
            let _ = self.tx.send(Event::Watch(on));
        }
        if on && let Some(latest) = self.report.latest() {
            self.snapshot = Some(latest);
        }
    }

    fn follow(&mut self, app: &App) {
        if app.cfg.ndi != self.look {
            self.look = app.cfg.ndi.clone();
            let _ = self.tx.send(Event::Options(Box::new(options(&self.look))));
        }
        if let Some(change) = self.tracker.changes(app) {
            let _ = self.tx.send(Event::Reflect(change));
        }
    }

    fn end(self) -> Option<JoinHandle<()>> {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.tx.send(Event::Wake);
        self.thread
    }
}

#[derive(Default)]
pub struct Host {
    session: Option<Session>,
    ending: Option<JoinHandle<()>>,
    enabled: bool,
    wanted: bool,
    phase: Phase,
}

impl Host {
    pub fn page(&self) -> Page {
        let snapshot = self.session.as_ref().and_then(|s| s.snapshot.as_ref());
        match (&self.phase, snapshot) {
            (Phase::Running, Some(s)) => overview::page::of(s, Instant::now()),
            _ => self.phase.page(),
        }
    }

    pub fn command(&mut self, command: Command) {
        match command {
            Command::Start => self.wanted = true,
            Command::Stop => {
                self.wanted = false;
                self.stop();
            }
            Command::Restart => {
                self.wanted = true;
                self.stop();
            }
        }
    }

    fn stop(&mut self) {
        if let Some(s) = self.session.take() {
            self.ending = s.end();
        }
        self.phase = Phase::Stopped;
    }

    pub fn sync(&mut self, app: &mut App) {
        let enabled = app.cfg.ndi.enabled;
        if enabled != self.enabled {
            self.enabled = enabled;
            self.wanted = enabled;
            if !enabled {
                self.stop();
            }
            app.dirty = true;
        }
        if self.session.as_ref().is_some_and(|s| s.setup != Setup::of(&app.cfg)) {
            self.stop();
        }
        if self.ending.as_ref().is_some_and(JoinHandle::is_finished) {
            self.ending = None;
        }
        if self.wanted && self.session.is_none() && self.ending.is_none() {
            self.session = Some(Session::start(app));
            app.dirty = true;
        }
        let Some(session) = self.session.as_mut() else { return };
        session.follow(app);
        let showing = app.showing_ndi();
        session.watch(showing);
        if let Some((seen, phase)) = session.report.newer_than(session.seen) {
            session.seen = seen;
            if let Phase::Failed(t) = &phase
                && !showing
            {
                app.notify(format!("{} · more in Settings → NDI", t.title()));
            }
            self.phase = phase;
            app.dirty |= showing;
        }
        app.dirty |= showing && matches!(self.phase, Phase::Running) && session.snapshot.is_none();
    }

    pub fn close(&mut self) {
        self.wanted = false;
        self.stop();
        let Some(thread) = self.ending.take() else { return };
        let since = Instant::now();
        while !thread.is_finished() && since.elapsed() < LAST_WORD {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::NdiResolution;
    use crate::widget::options::{Fill, Part, Show};

    #[test]
    fn the_output_looks_like_a_full_widget_unless_told_otherwise() {
        let mut cfg = NdiConfig::default();
        let o = options(&cfg);
        assert!(o.full && o.ndi_source().as_deref() == Some("Rhylo"));
        assert_eq!((o.ndi_size(), o.ndi_fps, o.background), ((1920, 1080), 60.0, Fill::Scenery));
        assert!(Part::ALL.iter().all(|p| o.part(*p) == Show::Auto));
        cfg.source = "on".into();
        cfg.resolution = NdiResolution::Hd;
        cfg.scale = 1.5;
        cfg.background = NdiBackground::Transparent;
        cfg.cover = NdiPart::Off;
        cfg.lyrics = NdiPart::On;
        cfg.hide_when_idle = true;
        let o = options(&cfg);
        assert_eq!(o.ndi_source().as_deref(), Some("on"));
        assert_eq!((o.ndi_size(), o.background, o.hide_when_idle), ((1920, 1080), Fill::None, true));
        assert_eq!((o.part(Part::Cover), o.part(Part::Lyrics), o.part(Part::Title)), (Show::Off, Show::On, Show::Auto));
        assert!(o.placement_error().is_none());
    }

    #[test]
    fn every_trouble_says_what_to_do() {
        for t in [Trouble::Missing, Trouble::Outdated, Trouble::Refused, Trouble::Taken("Stage".into()), Trouble::Crashed, Trouble::Other("no graphics adapter".into())] {
            assert!(!t.title().is_empty() && !t.hint().is_empty());
        }
        assert!(Trouble::Taken("Stage".into()).title().contains("Stage"));
        assert_eq!(Trouble::of(&Fault::Taken("x".into()).into()), Trouble::Taken("x".into()));
        assert_eq!(Trouble::of(&anyhow::anyhow!("boom")), Trouble::Other("boom".into()));
    }
}
