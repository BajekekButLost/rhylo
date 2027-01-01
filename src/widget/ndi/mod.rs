mod activity;
mod capture;
mod meter;
mod overview;
mod sdk;
pub mod session;

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use serde_json::{Map, Value, json};
use smithay_client_toolkit::reexports::calloop::{self, EventLoop, channel};

use self::activity::{Activity, Change, IDLE_FPS, Mode, Monitor};
use self::capture::{Capture, pack};
use self::overview::{Feed, Lines, PUBLISH_EVERY, Pace, Rendering, Screen, Snapshot, Song, Stream, System};
use self::sdk::Sender;
use self::session::Report;
use super::options::Options;
use super::shared::{self, Core, Event, Outcome};
use crate::config::GraphicsCard;
use crate::launch::Launch;
use crate::player::PlayerEvent;

const SLACK: Duration = Duration::from_millis(1);
const REFRESH_GAP: Duration = Duration::from_millis(250);

struct Ndi {
    core: Core,
    capture: Capture,
    sender: Sender,
    source: String,
    monitor: Monitor,
    woken: bool,
    drawn: Instant,
    next_frame: Instant,
    started: Instant,
    feed: Option<Feed>,
    screen: Option<Screen>,
    next_publish: Instant,
    report: Option<Arc<Report>>,
}

pub fn available() -> Result<()> {
    sdk::available()
}

pub fn run(opts: Options, launch: Launch, source: String) -> Result<()> {
    let (core, events) = Core::start(opts, launch)?;
    shared::catch_signals();
    serve(core, events, source, GraphicsCard::Automatic, &shared::stopped, None)
}

fn serve(core: Core, events: channel::Channel<Event>, source: String, card: GraphicsCard, stop: &dyn Fn() -> bool, report: Option<Arc<Report>>) -> Result<()> {
    let (size, fps) = (core.opts.ndi_size(), core.opts.ndi_fps);
    let sender = Sender::new(&source, fps)?;
    let capture = Capture::new(size, card)?;
    let (counts, connections) = channel::channel::<u32>();
    let _watcher = sender.watch(move |count| {
        let _ = counts.send(count);
    })?;
    log::info!("streaming “{source}” over NDI at {}x{} and {fps} fps, idle until a receiver connects", size.0, size.1);
    let mut event_loop: EventLoop<Ndi> = EventLoop::try_new().context("starting the event loop")?;
    let handle = event_loop.handle();
    handle
        .insert_source(events, |ev, _, n: &mut Ndi| {
            if let channel::Event::Msg(e) = ev {
                n.on_event(e);
            }
        })
        .map_err(|e| anyhow!("watching the player: {}", e.error))?;
    handle
        .insert_source(connections, |ev, _, n: &mut Ndi| {
            if let channel::Event::Msg(count) = ev {
                n.on_connections(count);
            }
        })
        .map_err(|e| anyhow!("watching for NDI receivers: {}", e.error))?;
    let now = Instant::now();
    let mut n = Ndi {
        core,
        capture,
        sender,
        source,
        monitor: Monitor::default(),
        woken: true,
        drawn: now,
        next_frame: now,
        started: now,
        feed: None,
        screen: None,
        next_publish: now,
        report,
    };
    n.apply();
    if let Some(report) = n.report.as_ref() {
        report.running();
    }
    let result = loop {
        if stop() {
            break Ok(());
        }
        match event_loop.dispatch(n.core.timeout(), &mut n) {
            Ok(()) => {}
            Err(calloop::Error::IoError(e)) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => break Err(anyhow!("running the widget: {e}")),
        }
        n.after();
    };
    n.screen = None;
    n.core.close();
    result
}

fn idle_step() -> Duration {
    Duration::from_secs_f32(1.0 / IDLE_FPS)
}

impl Ndi {
    fn wake(&mut self, at: Instant) {
        self.core.wake = Some(self.core.wake.map_or(at, |w| w.min(at)));
    }

    fn idle(&self) -> bool {
        self.monitor.mode() == Mode::Idle
    }

    fn after(&mut self) {
        let now = Instant::now();
        if self.monitor.rest(now) {
            log::info!("NDI idle, no receiver left: {IDLE_FPS} fps");
            self.capture.meter.settle(false);
        }
        self.core.resting = self.idle();
        self.core.tick(now);
        self.collect(now);
        if let Some(at) = self.monitor.rest_at() {
            self.wake(at);
        }
        if !self.core.wants() {
            self.capture.meter.settle(false);
        }
        if std::mem::take(&mut self.woken) {
            self.draw(now, true);
        } else if self.idle() {
            if self.core.wants() {
                if now >= self.next_frame {
                    self.draw(now, true);
                }
                self.wake(self.next_frame);
            }
        } else if now + SLACK < self.next_frame {
            self.wake(self.next_frame);
        } else if self.core.due(now) || now >= self.drawn + idle_step() {
            self.draw(now, false);
        } else {
            self.wake(self.drawn + idle_step());
        }
        if self.capture.busy() {
            self.wake(now + SLACK);
        }
        if now >= self.next_publish {
            self.next_publish = now + PUBLISH_EVERY;
            self.publish(now);
        }
    }

    fn step(&self) -> Duration {
        self.core.step().unwrap_or(Duration::from_secs_f64(self.core.interval))
    }

    fn moving(&self) -> bool {
        !self.idle() && !self.core.hidden() && (self.core.animating || self.core.app.needs_animation())
    }

    fn publish(&mut self, now: Instant) {
        let Some(feed) = self.feed.clone() else { return };
        if feed.take_reset() {
            self.capture.meter.reset();
        }
        feed.publish(self.snapshot(now), &self.core.app);
    }

    fn snapshot(&mut self, now: Instant) -> Snapshot {
        let scrolled = self.core.scroll_time(now);
        let activity = self.activity();
        let tally = self.sender.tally();
        let meter = &self.capture.meter;
        let pace = match activity.mode {
            Mode::Idle => Pace::Idle,
            Mode::Active if self.moving() => Pace::Moving,
            Mode::Active => Pace::Still,
        };
        Snapshot {
            at: now,
            stream: Stream {
                source: self.sender.full_name().unwrap_or_else(|| self.source.clone()),
                runtime: self.sender.runtime(),
                format: sdk::FORMAT_NAME,
                uptime: now.saturating_duration_since(self.started),
                receivers: activity.connections,
                addresses: Vec::new(),
                program: tally.program,
                preview: tally.preview,
                sent: meter.sent,
            },
            rendering: Rendering {
                size: self.capture.gpu.size(),
                pace,
                fps: activity.measured_fps,
                target_fps: match activity.mode {
                    Mode::Idle => activity.target_fps,
                    Mode::Active => 1.0 / self.step().as_secs_f32(),
                },
                frame: meter.average(),
                worst: meter.worst,
                late: meter.late,
                dropped: meter.dropped,
                adapter: self.capture.gpu.adapter.clone(),
            },
            song: Song::of(&self.core.app, now),
            lines: Lines::of(&self.core.app, scrolled),
            system: System::default(),
        }
    }

    fn watch(&mut self, on: bool) {
        let Some(report) = self.report.clone() else { return };
        self.feed = on.then(|| Feed::start(self.capture.gpu.pci.clone()));
        self.publish(Instant::now());
        report.show(self.feed.clone());
    }

    fn oversee(&mut self) {
        if self.report.is_some() {
            return;
        }
        if !self.core.opts.ndi_overview {
            if self.screen.take().is_some() {
                self.feed = None;
            }
        } else if self.screen.is_none() && Screen::available() {
            let feed = Feed::start(self.capture.gpu.pci.clone());
            self.feed = Some(feed.clone());
            self.publish(Instant::now());
            self.screen = Screen::open(feed);
        }
    }

    fn collect(&mut self, now: Instant) {
        let Self { capture, sender, monitor, .. } = self;
        capture.collect(&mut |w, h, data: &[u8]| {
            sender.send(w, h, |dst| pack(data, w, h, dst));
            monitor.sent(now);
        });
    }

    fn draw(&mut self, now: Instant, settle: bool) {
        let pace = self.step();
        let Self { core, capture, sender, monitor, .. } = self;
        capture.meter.begin(now, pace);
        let scale = core.opts.ndi_scale;
        if settle {
            core.settle(&capture.gpu, &mut capture.renderer, scale, now);
        } else {
            core.build(&capture.gpu, &mut capture.renderer, scale, now);
        }
        capture.render(&mut core.view.frame, &mut core.text, &mut |w, h, data: &[u8]| {
            sender.send(w, h, |dst| pack(data, w, h, dst));
            monitor.sent(now);
        });
        self.drawn = now;
        let step = if self.idle() { idle_step() } else { Duration::from_secs_f64(self.core.interval) };
        let next = self.next_frame + step;
        self.next_frame = if next > now && !settle { next } else { now + step };
        if self.idle()
            && let Some(at) = self.core.next_scroll(now)
        {
            self.next_frame = self.next_frame.min(at.max(now + REFRESH_GAP));
        }
        self.core.paced(now);
        let moving = self.moving();
        self.capture.meter.settle(moving);
    }

    fn on_connections(&mut self, count: u32) {
        log::info!("NDI receivers connected: {count}");
        match self.monitor.connected(count, Instant::now()) {
            Change::Woke => {
                log::info!("NDI active: {} fps", self.core.opts.ndi_fps);
                self.woken = true;
            }
            Change::Joined => self.core.app.dirty = true,
            Change::None => {}
        }
    }

    fn on_event(&mut self, ev: Event) {
        if let Event::Watch(on) = ev {
            return self.watch(on);
        }
        let routine = match &ev {
            Event::Player(e) => matches!(e, PlayerEvent::Position { seeked: false, .. } | PlayerEvent::Players(_)),
            Event::Reflect(r) => r.routine(),
            _ => false,
        };
        let dirty = std::mem::take(&mut self.core.app.dirty);
        match self.core.on_event(ev) {
            Outcome::Done => {}
            Outcome::State(reply) => {
                let _ = reply.send(self.core.state(self.status()));
            }
            Outcome::Changed(_) => self.apply(),
        }
        if self.idle() && routine {
            self.core.app.dirty &= self.core.app.clock.is_playing();
        } else if self.idle() && self.core.app.dirty {
            self.next_frame = self.next_frame.min(self.drawn + REFRESH_GAP);
        }
        self.core.app.dirty |= dirty;
    }

    fn apply(&mut self) {
        let opts = &self.core.opts;
        self.capture.resize(opts.ndi_size());
        self.sender.set_fps(opts.ndi_fps);
        self.core.interval = 1.0 / opts.ndi_fps as f64;
        self.oversee();
    }

    fn activity(&self) -> Activity {
        self.monitor.activity(self.core.opts.ndi_fps, Instant::now())
    }

    fn status(&self) -> Map<String, Value> {
        let opts = &self.core.opts;
        let activity = self.activity();
        let (w, h) = self.capture.gpu.size();
        let v = json!({
            "mapped": true,
            "output": null,
            "size": [opts.size.0, opts.size.1],
            "scale": opts.ndi_scale,
            "ndi": {
                "source": self.source,
                "mode": activity.mode.name(),
                "connections": activity.connections,
                "resolution": [w, h],
                "fps": opts.ndi_fps,
                "target-fps": activity.target_fps,
                "measured-fps": (activity.measured_fps as f64 * 10.0).round() / 10.0,
                "adapter": self.capture.gpu.adapter,
            },
        });
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }
}
