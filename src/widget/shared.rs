use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Result, anyhow};
use serde_json::{Map, Value, json};
use smithay_client_toolkit::reexports::calloop::channel;
use tokio::sync::{mpsc, oneshot};

use super::options::{self, Options};
use super::socket::{self, Request};
use super::view::{self, Canvas, Ctx, Geometry, View};
use crate::app::mirror::Reflection;
use crate::app::{App, AppMsg, LyricsState};
use crate::config::Config;
use crate::desktop::animated::CoverEvent;
use crate::desktop::frame_step;
use crate::desktop::gpu::Gpu;
use crate::desktop::renderer::Renderer;
use crate::desktop::text::Text;
use crate::ipc::{self, Server};
use crate::launch::Launch;
use crate::overrides::Override;
use crate::player::{self, PlayerEvent};
use crate::state::State;

pub const IDLE_TICK: Duration = Duration::from_millis(250);
pub const DEFAULT_INTERVAL: f64 = 1.0 / 60.0;
const STATE_CHECK: Duration = Duration::from_secs(1);
const SCROLL_MARGIN: Duration = Duration::from_millis(40);
const SETTLE_STEPS: u32 = 3;
const SETTLE_SECS: f64 = 20.0;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

pub fn catch_signals() {
    unsafe {
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, on_signal as *const () as libc::sighandler_t);
    }
}

pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

pub fn stopped() -> bool {
    STOP.load(Ordering::Relaxed)
}

pub enum Event {
    Player(PlayerEvent),
    Msg(AppMsg),
    Ipc(socket::Incoming),
    Cover(CoverEvent),
    Reflect(Box<Reflection>),
    Options(Box<Options>),
    Watch(bool),
    Wake,
}

pub enum Outcome {
    Done,
    Changed(Box<Options>),
    State(oneshot::Sender<Value>),
}

pub struct Core {
    pub view: View,
    pub text: Text,
    pub app: App,
    pub opts: Options,
    pub geo: Geometry,
    pub interval: f64,
    pub animating: bool,
    pub resting: bool,
    skipped: f64,
    pub wake: Option<Instant>,
    pub pointer_at: Option<Instant>,
    runtime: Vec<Override>,
    server: Option<Server>,
    socket: PathBuf,
    start: Instant,
    next_frame: Instant,
    state_stamp: Option<(SystemTime, u64)>,
    next_state_check: Instant,
}

impl Core {
    pub fn start(opts: Options, launch: Launch) -> Result<(Self, channel::Channel<Event>)> {
        let path = socket::path(&opts.name);
        let (ipc_tx, ipc_rx) = mpsc::unbounded_channel();
        let Some(server) = ipc::serve(path.clone(), ipc_tx) else {
            return Err(anyhow!("a widget named “{}” is already running, or its socket {} can't be made; pick another --name", opts.name, path.display()));
        };
        log::info!("widget options: {}", opts.describe());
        let effective = launch.effective();
        let (player_tx, player_rx) = player::spawn(effective.player.clone());
        let (msg_tx, msg_rx) = mpsc::unbounded_channel();
        let mut app = App::new(launch.cfg, launch.stamp, crate::term::TermCaps::default(), player_tx, msg_tx);
        app.persist = false;
        app.state.read_only = true;
        let (tx, rx) = channel::channel::<Event>();
        let core = Self::around(app, opts, path, Some(server), tx.clone());
        forward(player_rx, msg_rx, ipc_rx, tx);
        Ok((core, rx))
    }

    pub fn mirror(opts: Options, cfg: Config, tx: channel::Sender<Event>) -> Self {
        Self::around(App::mirror(cfg), opts, PathBuf::new(), None, tx)
    }

    fn around(mut app: App, opts: Options, socket: PathBuf, server: Option<Server>, tx: channel::Sender<Event>) -> Self {
        app.set_layers(socket::defaults(&opts), socket::forced(&opts));
        let wake = Arc::new(move |ev| {
            let _ = tx.send(Event::Cover(ev));
        });
        let now = Instant::now();
        Self {
            view: View::new(wake, app.client.clone()),
            text: Text::new(),
            app,
            opts,
            geo: Geometry::default(),
            interval: DEFAULT_INTERVAL,
            animating: true,
            resting: false,
            skipped: 0.0,
            wake: None,
            pointer_at: None,
            runtime: Vec::new(),
            server,
            socket,
            start: now,
            next_frame: now,
            state_stamp: State::stamp(),
            next_state_check: now + STATE_CHECK,
        }
    }

    fn mirrored(&self) -> bool {
        self.server.is_none() && self.socket.as_os_str().is_empty()
    }

    pub fn close(&mut self) {
        log::info!("the widget is closing");
        self.server = None;
    }

    pub fn timeout(&self) -> Duration {
        match self.wake {
            Some(at) => IDLE_TICK.min(at.saturating_duration_since(Instant::now())),
            None => IDLE_TICK,
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.app.tick(now);
        self.watch_state(now);
        let unseen = self.resting || self.hidden();
        self.view.tick(&mut self.app, &self.opts, unseen, now);
        self.wake = None;
    }

    pub fn hidden(&self) -> bool {
        self.view.settled_hidden(&self.app, &self.opts, &self.geo)
    }

    pub fn wants(&self) -> bool {
        !self.hidden() && (self.app.dirty || self.animating || self.app.needs_animation())
    }

    pub fn due(&mut self, now: Instant) -> bool {
        if !self.wants() {
            return false;
        }
        let early = Duration::from_secs_f64(self.interval * 0.5);
        if self.step().is_some() && now + early < self.next_frame {
            self.wake = Some(self.wake.map_or(self.next_frame, |w| w.min(self.next_frame)));
            return false;
        }
        true
    }

    pub fn build(&mut self, gpu: &Gpu, renderer: &mut Renderer, scale: f32, now: Instant) {
        let dt = self.app.begin_frame(now);
        let dt = if self.animating { dt } else { dt.min(self.interval) };
        self.compose(gpu, renderer, scale, (dt, false), now);
    }

    pub fn scroll_time(&mut self, now: Instant) -> f64 {
        self.app.song_time(now) + self.app.follow.held + self.app.cfg.scroll.lead_ms as f64 / 1000.0
    }

    pub fn next_scroll(&mut self, now: Instant) -> Option<Instant> {
        if !self.app.clock.is_playing() {
            return None;
        }
        let (prepared, _) = self.app.prepared()?;
        let t = self.scroll_time(now);
        let rate = self.app.snapshot.as_ref().map_or(1.0, |s| s.rate);
        let wait = Duration::try_from_secs_f64((prepared.next_stop(t)? - t) / rate).ok()?;
        now.checked_add(wait + SCROLL_MARGIN)
    }

    pub fn settle(&mut self, gpu: &Gpu, renderer: &mut Renderer, scale: f32, now: Instant) {
        self.app.begin_frame(now);
        let mut changed = false;
        for _ in 0..SETTLE_STEPS {
            self.skipped += SETTLE_SECS;
            self.compose(gpu, renderer, scale, (SETTLE_SECS, true), now);
            changed |= self.view.frame.lyrics_dirty;
        }
        self.view.frame.lyrics_dirty = changed;
    }

    fn compose(&mut self, gpu: &Gpu, renderer: &mut Renderer, scale: f32, (dt, leap): (f64, bool), now: Instant) {
        let size = gpu.size();
        let ctx = Ctx {
            size: (size.0 as f32, size.1 as f32),
            scale,
            dt,
            leap,
            wall: now.saturating_duration_since(self.start).as_secs_f64() + self.skipped,
            now,
        };
        let mut canvas = Canvas { gpu, renderer, text: &mut self.text };
        self.animating = self.view.build(&mut self.app, &mut canvas, &self.opts, &self.geo, &ctx);
    }

    pub fn step(&self) -> Option<Duration> {
        frame_step(self.app.cfg.desktop.max_fps, self.interval).filter(|_| !self.mirrored())
    }

    pub fn paced(&mut self, now: Instant) {
        if let Some(step) = self.step() {
            let next = self.next_frame + step;
            self.next_frame = if next > now { next } else { now + step };
        }
    }

    fn watch_state(&mut self, now: Instant) {
        if self.mirrored() || now < self.next_state_check {
            return;
        }
        self.next_state_check = now + STATE_CHECK;
        let stamp = State::stamp();
        if stamp != self.state_stamp {
            self.state_stamp = stamp;
            self.app.state_changed(State::load());
        }
    }

    pub fn on_event(&mut self, ev: Event) -> Outcome {
        match ev {
            Event::Player(e) => self.app.on_player(e),
            Event::Msg(m) => self.app.on_msg(m),
            Event::Cover(e) => {
                self.app.dirty = true;
                self.view.artwork.animated.on_event(e);
            }
            Event::Ipc(m) => return self.on_request(m),
            Event::Reflect(r) => self.app.reflect(*r),
            Event::Options(o) => return self.replace_options(*o),
            Event::Watch(_) | Event::Wake => {}
        }
        Outcome::Done
    }

    fn replace_options(&mut self, opts: Options) -> Outcome {
        let before = std::mem::replace(&mut self.opts, opts);
        self.app.set_layers(socket::defaults(&self.opts), socket::forced(&self.opts));
        self.app.dirty = true;
        Outcome::Changed(Box::new(before))
    }

    fn forward(&mut self, request: ipc::Request, reply: oneshot::Sender<Value>) -> Outcome {
        self.app.on_ipc(ipc::Incoming { request, reply });
        Outcome::Done
    }

    fn on_request(&mut self, m: socket::Incoming) -> Outcome {
        let (answer, outcome) = match m.request {
            Request::NowPlaying => return self.forward(ipc::Request::NowPlaying, m.reply),
            Request::ReloadConfig => return self.forward(ipc::Request::ReloadConfig, m.reply),
            Request::LibraryChanged(c) => return self.forward(ipc::Request::LibraryChanged(c), m.reply),
            Request::State => return Outcome::State(m.reply),
            Request::Geometry(map) => match socket::geometry(&map, &self.geo) {
                Ok(g) => {
                    if g != self.geo {
                        self.geo = g;
                        self.app.dirty = true;
                    }
                    (ipc::ok(json!({})), Outcome::Done)
                }
                Err(e) => (ipc::error(e), Outcome::Done),
            },
            Request::Set(map) => self.set(&map),
            Request::Show | Request::Hide => {
                self.geo.visible = matches!(m.request, Request::Show);
                self.app.dirty = true;
                (ipc::ok(json!({})), Outcome::Done)
            }
        };
        let _ = m.reply.send(answer);
        outcome
    }

    fn set(&mut self, map: &Map<String, Value>) -> (Value, Outcome) {
        let pairs = match socket::pairs(map) {
            Ok(p) => p,
            Err(e) => return (ipc::error(e), Outcome::Done),
        };
        let mut opts = self.opts.clone();
        let mut runtime = self.runtime.clone();
        for (key, value) in &pairs {
            let result = match options::canonical(key) {
                Some("name") if value.trim() != opts.name => Err("the name can't change while the widget runs; start another one with --name".to_string()),
                Some(name) => opts.set(name, value),
                None => socket::settings(key, value).map(|list| {
                    for o in list {
                        runtime.retain(|r| r.key != o.key);
                        runtime.push(o);
                    }
                }),
            };
            if let Err(e) = result {
                log::warn!("socket: could not set {key}: {e}");
                return (ipc::error(e), Outcome::Done);
            }
        }
        if opts.ndi != self.opts.ndi {
            return (ipc::error("ndi can't change while the widget runs; start another one with --name"), Outcome::Done);
        }
        if let Some(e) = opts.placement_error() {
            return (ipc::error(e), Outcome::Done);
        }
        let before = std::mem::replace(&mut self.opts, opts);
        log::debug!("socket: set {}", pairs.iter().map(|(k, v)| format!("{k} = {v}")).collect::<Vec<_>>().join(", "));
        let layers = |o: &Options| (socket::defaults(o), socket::forced(o));
        let (defaults, forced) = layers(&self.opts);
        if runtime != self.runtime || layers(&before) != (defaults.clone(), forced.clone()) {
            self.runtime = runtime;
            let mut after = self.runtime.clone();
            after.extend(forced);
            self.app.set_layers(defaults, after);
        }
        self.app.dirty = true;
        (ipc::ok(json!({ "options": self.opts.describe() })), Outcome::Changed(Box::new(before)))
    }

    pub fn state(&self, backend: Map<String, Value>) -> Value {
        let mut out = json!({
            "name": self.opts.name,
            "socket": self.socket.display().to_string(),
            "visible": self.geo.visible,
            "shown": self.view.shown(),
            "idle": view::idle(&self.app),
            "playing": self.app.clock.is_playing(),
            "lyrics": lyrics_name(&self.app.lyrics),
            "geometry": {
                "content": self.geo.content,
                "clip": self.geo.clip,
                "radius": self.geo.radius,
                "opacity": self.geo.opacity,
            },
            "options": self.opts.describe(),
            "track": crate::now_playing::snapshot(&self.app, Instant::now()),
        });
        if let Some(map) = out.as_object_mut() {
            map.extend(backend);
        }
        ipc::ok(out)
    }
}

fn forward(
    mut player_rx: mpsc::UnboundedReceiver<PlayerEvent>,
    mut msg_rx: mpsc::UnboundedReceiver<AppMsg>,
    mut ipc_rx: mpsc::UnboundedReceiver<socket::Incoming>,
    tx: channel::Sender<Event>,
) {
    tokio::spawn(async move {
        loop {
            let ev = tokio::select! {
                Some(ev) = player_rx.recv() => Event::Player(ev),
                Some(m) = msg_rx.recv() => Event::Msg(m),
                Some(m) = ipc_rx.recv() => Event::Ipc(m),
                else => break,
            };
            if tx.send(ev).is_err() {
                break;
            }
        }
    });
}

fn lyrics_name(state: &LyricsState) -> &'static str {
    match state {
        LyricsState::NoPlayer => "no-player",
        LyricsState::NoTrack => "no-track",
        LyricsState::Unsupported(_) => "unsupported",
        LyricsState::Waiting | LyricsState::Loading => "loading",
        LyricsState::Ready { .. } => "ready",
        LyricsState::NotFound => "not-found",
    }
}
