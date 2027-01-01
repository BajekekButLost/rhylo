use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::app::App;
use crate::config::{CoverCache, CoverShape, ImmersiveCover, WindowLayout};
use crate::covers::player::{self, Frame, Player, Spec};
use crate::covers::own::{self, Shelf};
use crate::covers::store::{Found, Store};
use crate::covers::{self, CoverChoice, Offer, Subject};

pub const GRACE: Duration = Duration::from_millis(500);
const PAUSE_DELAY: Duration = Duration::from_millis(800);

pub enum CoverEvent {
    Found { key: String, result: Result<Option<Found>, String> },
    Renewed { key: String, found: Option<Found> },
    Prepared { ticket: u64, result: Result<Spec, String> },
    Standby { ticket: u64, result: Result<Spec, String> },
    Frame,
}

pub type Wake = Arc<dyn Fn(CoverEvent) + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
struct Want {
    master: String,
    height: u32,
    cache: CoverCache,
}

struct Running {
    player: Player,
    want: Want,
    aspect: f32,
    id: u64,
}

pub struct Animated {
    wake: Wake,
    client: reqwest::Client,
    store: Store,
    key: Option<String>,
    album: Option<(Vec<String>, String)>,
    choice: Option<CoverChoice>,
    renewed: bool,
    since: Instant,
    looking: bool,
    found: Option<Found>,
    ticket: u64,
    preparing: Option<Want>,
    failed: Option<Want>,
    running: Option<Running>,
    next: Option<Running>,
    standby: Option<Running>,
    standby_prep: Option<(u64, Want)>,
    standby_failed: Option<Want>,
    standby_ticket: u64,
    carried: Vec<Running>,
    ids: u64,
    limit: Option<u32>,
    wake_pending: Arc<AtomicBool>,
    cleared: u64,
    warned: bool,
    gated: bool,
    stopped_since: Option<Instant>,
    keep: bool,
    no_ffmpeg: bool,
    pub notice: Option<String>,
    pub revised: Option<(String, CoverChoice)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Availability {
    #[default]
    Loading,
    Ready,
    NoFfmpeg,
    Missing,
}

fn unprepared(e: anyhow::Error) -> String {
    log::warn!("could not open an animated cover: {e:#}");
    e.to_string()
}

impl Animated {
    pub fn new(wake: Wake, client: reqwest::Client) -> Self {
        Self {
            wake,
            client,
            store: Store::default(),
            key: None,
            album: None,
            choice: None,
            renewed: false,
            since: Instant::now(),
            looking: false,
            found: None,
            ticket: 0,
            preparing: None,
            failed: None,
            running: None,
            next: None,
            standby: None,
            standby_prep: None,
            standby_failed: None,
            standby_ticket: 0,
            carried: Vec::new(),
            ids: 0,
            limit: None,
            wake_pending: Arc::new(AtomicBool::new(false)),
            cleared: 0,
            warned: false,
            gated: false,
            stopped_since: None,
            keep: true,
            no_ffmpeg: false,
            notice: None,
            revised: None,
        }
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    fn reset(&mut self) {
        self.key = None;
        self.album = None;
        self.choice = None;
        self.renewed = false;
        self.looking = false;
        self.found = None;
        self.preparing = None;
        self.failed = None;
        self.running = None;
        self.next = None;
        self.standby = None;
        self.standby_prep = None;
        self.standby_failed = None;
        self.carried.clear();
        self.ticket += 1;
    }

    pub fn stop(&mut self) {
        if self.key.is_some() {
            self.reset();
        }
    }

    fn carry(&mut self) {
        let players = [self.running.take(), self.next.take(), self.standby.take()];
        self.reset();
        self.carried = players.into_iter().flatten().collect();
    }

    fn reuse(&mut self, want: &Want) -> Option<Running> {
        let at = self.carried.iter().position(|r| &r.want == want)?;
        Some(self.carried.swap_remove(at))
    }

    pub fn resolving(&self) -> bool {
        self.looking
    }

    pub fn gated(&self) -> bool {
        self.gated
    }

    fn shelve(&mut self, alt: Option<&Want>) {
        self.preparing = None;
        let ready = |r: &Option<Running>| r.as_ref().is_some_and(|r| r.player.started() && Some(&r.want) == alt);
        if ready(&self.running) {
            self.standby = self.running.take();
        } else if ready(&self.next) {
            self.standby = self.next.take();
        }
        self.running = None;
        self.next = None;
    }

    fn halted(&mut self, app: &App, occluded: bool, now: Instant) -> bool {
        if app.clock.is_playing() || app.cfg.desktop.animated_covers.play_when_paused {
            self.stopped_since = None;
        } else if self.stopped_since.is_none() {
            self.stopped_since = Some(now);
        }
        occluded || self.stopped_since.is_some_and(|t| now.saturating_duration_since(t) >= PAUSE_DELAY)
    }

    pub fn update(&mut self, app: &App, (immersive, upright): (bool, bool), occluded: bool, now: Instant) {
        let paused = self.halted(app, occluded, now);
        if app.covers_cleared != self.cleared {
            self.cleared = app.covers_cleared;
            self.reset();
        }
        let cfg = &app.cfg.desktop.animated_covers;
        let demo = app.demo_shown();
        self.keep = !demo;
        let cache = if demo { CoverCache::Stream } else { cfg.cache };
        let immersive_tall = upright || app.cfg.desktop.expand_immersive_cover == ImmersiveCover::Off || cfg.expanded_shape == CoverShape::Tall;
        let tall = immersive && immersive_tall;
        self.gated = (cfg.immersive_only && !immersive) || (demo && !cfg.enabled);
        let subject = app.track.as_ref().filter(|_| demo || (cfg.enabled && app.cfg.appearance.album_art)).and_then(Subject::of);
        let Some(subject) = subject else {
            if self.key.is_some() {
                self.reset();
            }
            return;
        };
        let choice = app.state.covers.get(&subject.key).filter(|_| !demo);
        let moved = self.key.as_deref() != Some(subject.key.as_str());
        if moved {
            self.carry();
            self.key = Some(subject.key.clone());
            self.album = Some((subject.artists.clone(), subject.album.clone()));
            self.since = now;
        }
        if moved || self.choice.as_ref() != choice {
            self.choice = choice.cloned();
            self.follow_choice(subject, cfg.lookup_days, !demo);
        }
        if let Some(found) = self.found.clone() {
            let pick = |tall: bool| {
                let master = if tall { found.tall.clone().or(found.square.clone()) } else { found.square.clone().or(found.tall.clone()) };
                let tall_stream = master.is_some() && master == found.tall;
                master.map(|master| Want {
                    master,
                    height: if tall_stream { cfg.tall_quality } else { cfg.square_quality },
                    cache,
                })
            };
            let desktop = &app.cfg.desktop;
            let may_immerse = desktop.immersive_cover != ImmersiveCover::Off && desktop.layout != WindowLayout::Stacked;
            let (want, alt) = if demo && self.gated {
                (None, pick(tall))
            } else if demo {
                let want = pick(tall);
                let alt = pick(!tall).filter(|a| Some(a) != want.as_ref());
                (want, alt)
            } else if self.gated {
                (None, pick(immersive_tall).filter(|_| may_immerse))
            } else if cfg.immersive_only {
                (pick(tall), None)
            } else {
                let want = pick(tall);
                let alt = pick(!tall).filter(|a| Some(a) != want.as_ref());
                (want, alt)
            };
            match want {
                Some(want) => self.ensure(want),
                None => self.shelve(alt.as_ref()),
            }
            match alt {
                Some(alt) => self.ensure_standby(alt),
                None => self.standby = None,
            }
        }
        if !self.looking {
            self.carried.clear();
        }
        if self.next.as_ref().is_some_and(|n| n.player.started()) {
            self.running = self.next.take();
        }
        for r in [self.running.as_ref(), self.next.as_ref()].into_iter().flatten() {
            r.player.set_paused(paused && r.player.started());
        }
        if let Some(s) = self.standby.as_ref() {
            s.player.set_paused(s.player.started());
        }
        self.watch_failures(app);
        let limit_changed = self.limit.replace(cfg.cache_limit_mb).is_some_and(|old| old != cfg.cache_limit_mb);
        let saved = self.running.as_ref().is_some_and(|r| r.player.take_saved());
        if saved || limit_changed {
            let store = self.store.clone();
            let limit = cfg.cache_limit_mb;
            let keep = self
                .running
                .as_ref()
                .filter(|r| r.want.cache == CoverCache::Disk && !own::is_local(&r.want.master))
                .map(|r| store.video_path(&format!("{}|{}", r.want.master, r.want.height)));
            tokio::task::spawn_blocking(move || store.prune(limit, keep.as_deref()));
        }
    }

    fn follow_choice(&mut self, subject: Subject, days: u32, keep: bool) {
        self.renewed = false;
        self.failed = None;
        self.standby_failed = None;
        self.standby_prep = None;
        self.preparing = None;
        self.ticket += 1;
        let found = match self.choice.as_ref() {
            Some(CoverChoice::Still) => None,
            Some(CoverChoice::Apple(offer)) => Some(offer.found.clone()),
            Some(CoverChoice::Own { id }) => match Shelf::default().found(id) {
                Some(found) => Some(found),
                None => return self.look_up(subject, days, keep),
            },
            None => return self.look_up(subject, days, keep),
        };
        self.looking = false;
        self.settle(found);
    }

    fn look_up(&mut self, subject: Subject, days: u32, keep: bool) {
        self.looking = true;
        self.spawn_lookup(subject.key, subject.artists, subject.album, subject.title, days, keep);
    }

    fn settle(&mut self, found: Option<Found>) {
        if found.is_none() {
            self.preparing = None;
            self.running = None;
            self.next = None;
            self.standby = None;
        }
        self.found = found;
    }

    fn renew(&mut self) -> bool {
        let Some(CoverChoice::Apple(offer)) = self.choice.as_ref().filter(|_| !self.renewed) else { return false };
        let Some(key) = self.key.clone() else { return false };
        self.renewed = true;
        let id = offer.found.album_id.clone();
        let client = self.client.clone();
        let store = self.store.clone();
        let wake = self.wake.clone();
        tokio::spawn(async move {
            let found = covers::apple::refresh(&client, &store, &id).await.unwrap_or_else(|e| {
                log::warn!("could not refresh the chosen animated cover: {e:#}");
                None
            });
            wake(CoverEvent::Renewed { key, found });
        });
        true
    }

    fn ensure_standby(&mut self, alt: Want) {
        if !(self.gated || self.running.as_ref().is_some_and(|r| r.player.started()))
            || self.standby.as_ref().is_some_and(|s| s.want == alt)
            || self.standby_prep.as_ref().is_some_and(|(_, w)| *w == alt)
            || self.standby_failed.as_ref() == Some(&alt)
        {
            return;
        }
        if let Some(r) = self.reuse(&alt) {
            self.standby = Some(r);
            return;
        }
        self.standby = None;
        self.standby_ticket += 1;
        let ticket = self.standby_ticket;
        self.standby_prep = Some((ticket, alt.clone()));
        let client = self.client.clone();
        let store = self.store.clone();
        let wake = self.wake.clone();
        tokio::spawn(async move {
            let result = player::prepare(&client, &store, &alt.master, alt.height, alt.cache).await.map_err(unprepared);
            wake(CoverEvent::Standby { ticket, result });
        });
    }

    fn launch(&mut self, spec: Spec, want: Want) -> Running {
        let aspect = spec.meta.width as f32 / spec.meta.height.max(1) as f32;
        let wake = self.wake.clone();
        let pending = self.wake_pending.clone();
        let player = Player::share(spec, move || {
            if !pending.swap(true, Ordering::Relaxed) {
                wake(CoverEvent::Frame);
            }
        });
        self.ids += 1;
        Running {
            player,
            want,
            aspect,
            id: self.ids,
        }
    }

    fn ensure(&mut self, want: Want) {
        if self.standby.as_ref().is_some_and(|s| s.want == want && s.player.started()) {
            let promoted = self.standby.take();
            self.next = None;
            self.preparing = None;
            self.standby = self.running.take();
            self.running = promoted;
            return;
        }
        let current = self.next.as_ref().or(self.running.as_ref()).map(|r| &r.want);
        if current == Some(&want) || self.preparing.as_ref() == Some(&want) || self.failed.as_ref() == Some(&want) {
            return;
        }
        if self.running.as_ref().is_some_and(|r| r.want == want) {
            self.next = None;
            return;
        }
        if let Some(r) = self.reuse(&want) {
            self.next = Some(r);
            return;
        }
        self.ticket += 1;
        self.preparing = Some(want.clone());
        let ticket = self.ticket;
        let client = self.client.clone();
        let store = self.store.clone();
        let wake = self.wake.clone();
        tokio::spawn(async move {
            let result = player::prepare(&client, &store, &want.master, want.height, want.cache).await.map_err(unprepared);
            wake(CoverEvent::Prepared { ticket, result });
        });
    }

    fn spawn_lookup(&self, key: String, artists: Vec<String>, album: String, title: String, days: u32, keep: bool) {
        let client = self.client.clone();
        let store = self.store.clone();
        let wake = self.wake.clone();
        tokio::spawn(async move {
            let q = covers::apple::Query {
                artists: &artists,
                album: &album,
                title: &title,
            };
            let result = covers::lookup(&client, &store, &q, days, keep).await.map_err(|e| {
                log::warn!("could not look up the animated cover of “{album}”: {e:#}");
                e.to_string()
            });
            wake(CoverEvent::Found { key, result });
        });
    }

    fn watch_failures(&mut self, _app: &App) {
        let failed = |r: &Option<Running>| r.as_ref().and_then(|r| r.player.failed().map(|e| (e, r.want.clone())));
        for (which, (err, want)) in [(0, failed(&self.running)), (1, failed(&self.next))].into_iter().filter_map(|(i, f)| f.map(|f| (i, f))) {
            if which == 0 {
                self.running = None;
            } else {
                self.next = None;
            }
            self.failed = Some(want);
            self.no_ffmpeg |= err.contains("need ffmpeg");
            if err.contains("need ffmpeg") && !self.warned {
                self.warned = true;
                self.notice = Some("Animated covers need ffmpeg".into());
            }
        }
        if let Some(err) = self.standby.as_ref().and_then(|s| s.player.failed()) {
            self.no_ffmpeg |= err.contains("need ffmpeg");
            self.standby_failed = self.standby.take().map(|s| s.want);
        }
    }

    pub fn on_event(&mut self, ev: CoverEvent) {
        match ev {
            CoverEvent::Frame => self.wake_pending.store(false, Ordering::Relaxed),
            CoverEvent::Found { key, result } => {
                if self.key.as_deref() != Some(key.as_str()) || !self.looking {
                    return;
                }
                self.looking = false;
                self.settle(result.ok().flatten());
            }
            CoverEvent::Renewed { key, found } => {
                let Some(CoverChoice::Apple(offer)) = self.choice.as_ref().filter(|_| self.key.as_deref() == Some(key.as_str())) else { return };
                if let Some(found) = found.filter(|f| *f != offer.found) {
                    let offer = Offer { found, ..offer.clone() };
                    self.revised = Some((key, CoverChoice::Apple(offer)));
                }
            }
            CoverEvent::Prepared { ticket, result } => {
                if ticket != self.ticket {
                    return;
                }
                let Some(want) = self.preparing.take() else { return };
                match result {
                    Ok(spec) => self.next = Some(self.launch(spec, want)),
                    Err(_) => {
                        if !self.renew()
                            && self.choice.is_none()
                            && let Some((artists, album)) = self.album.as_ref().filter(|_| self.keep)
                        {
                            covers::forget(&self.store, artists, album);
                        }
                        self.failed = Some(want);
                    }
                }
            }
            CoverEvent::Standby { ticket, result } => {
                if self.standby_prep.as_ref().is_none_or(|(t, _)| *t != ticket) {
                    return;
                }
                let Some((_, want)) = self.standby_prep.take() else { return };
                match result {
                    Ok(spec) => self.standby = Some(self.launch(spec, want)),
                    Err(_) => self.standby_failed = Some(want),
                }
            }
        }
    }

    pub fn holding(&self, now: Instant) -> bool {
        !self.gated
            && self.key.is_some()
            && now.saturating_duration_since(self.since) < GRACE
            && (self.looking || self.preparing.is_some() || self.next.as_ref().is_some_and(|n| !n.player.started()))
    }

    pub fn expecting(&self) -> bool {
        !self.gated && self.key.is_some() && (self.looking || self.preparing.is_some() || self.next.is_some() || self.running.is_some())
    }

    pub fn within_grace(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < GRACE
    }

    pub fn availability(&self) -> Availability {
        let started = |r: &Option<Running>| r.as_ref().is_some_and(|r| r.player.started());
        if self.no_ffmpeg {
            Availability::NoFfmpeg
        } else if started(&self.running) || started(&self.next) || started(&self.standby) {
            Availability::Ready
        } else if self.looking || self.preparing.is_some() || self.standby_prep.is_some() || self.next.is_some() || self.running.is_some() || self.standby.is_some() {
            Availability::Loading
        } else if self.key.is_some() {
            Availability::Missing
        } else {
            Availability::Loading
        }
    }

    pub fn active(&self) -> Option<(f32, u64)> {
        self.running.as_ref().filter(|r| r.player.started()).map(|r| (r.aspect, r.id))
    }

    pub fn frame(&self) -> Option<Frame> {
        self.running.as_ref()?.player.take()
    }

    pub fn recycle(&self, data: Vec<u8>) {
        if let Some(r) = self.running.as_ref() {
            r.player.recycle(data);
        }
    }
}
