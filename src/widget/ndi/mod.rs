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

use self::activity::{Activity, Change, Mode, Monitor};
use self::capture::{Capture, pack};
use self::overview::{Feed, Lines, PUBLISH_EVERY, Pace, Rendering, Screen, Snapshot, Song, Stream, System};
use self::sdk::Sender;
use self::session::Report;
use super::options::Options;
use super::shared::{self, Core, Event, Outcome};
use crate::config::GraphicsCard;
use crate::launch::Launch;

const CONNECTION_CHECK: Duration = Duration::from_millis(250);
const SLACK: Duration = Duration::from_millis(1);

struct Ndi {
    core: Core,
    capture: Capture,
    sender: Sender,
    source: String,
    monitor: Monitor,
    next_check: Instant,
    next_frame: Instant,
    started: Instant,
    feed: Option<Feed>,
    screen: Option<Screen>,
    next_publish: Instant,
    report: Option<Arc<Report>>,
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
    log::info!("streaming “{source}” over NDI at {}x{} and {fps} fps", size.0, size.1);
    let mut event_loop: EventLoop<Ndi> = EventLoop::try_new().context("starting the event loop")?;
    event_loop
        .handle()
        .insert_source(events, |ev, _, n: &mut Ndi| {
            if let channel::Event::Msg(e) = ev {
                n.on_event(e);
            }
        })
        .map_err(|e| anyhow!("watching the player: {}", e.error))?;
    let now = Instant::now();
    let mut n = Ndi {
        core,
        capture,
        sender,
        source,
        monitor: Monitor::default(),
        next_check: now,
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

impl Ndi {
    fn wake(&mut self, at: Instant) {
        self.core.wake = Some(self.core.wake.map_or(at, |w| w.min(at)));
    }

    fn after(&mut self) {
        let now = Instant::now();
        self.core.tick(now);
        let Self { capture, sender, monitor, .. } = self;
        capture.collect(&mut |w, h, data: &[u8]| {
            sender.send(w, h, |dst| pack(data, w, h, dst));
            monitor.sent(now);
        });
        if now >= self.next_check {
            self.next_check = now + CONNECTION_CHECK;
            let count = self.sender.connections();
            if count != self.activity().connections {
                log::info!("NDI receivers connected: {count}");
            }
            if self.monitor.connected(count, now) != Change::None {
                self.core.app.dirty = true;
            }
        }
        self.monitor.rest(now);
        if self.monitor.mode() == Mode::Active {
            if now + SLACK < self.next_frame {
                self.wake(self.next_frame);
            } else if self.core.due(now) {
                self.draw(now);
            }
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
        self.monitor.mode() == Mode::Active && (self.core.animating || self.core.app.needs_animation())
    }

    fn publish(&mut self, now: Instant) {
        let Some(feed) = self.feed.as_ref() else { return };
        if feed.take_reset() {
            self.capture.meter.reset();
        }
        feed.publish(self.snapshot(now), &self.core.app);
    }

    fn snapshot(&self, now: Instant) -> Snapshot {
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
            lines: Lines::of(&self.core.app, now),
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

    fn draw(&mut self, now: Instant) {
        let step = self.step();
        let Self { core, capture, sender, monitor, .. } = self;
        capture.meter.begin(now, step);
        core.build(&capture.gpu, &mut capture.renderer, core.opts.ndi_scale, now);
        capture.render(&mut core.view.frame, &mut core.text, &mut |w, h, data: &[u8]| {
            sender.send(w, h, |dst| pack(data, w, h, dst));
            monitor.sent(now);
        });
        let step = Duration::from_secs_f64(self.core.interval);
        let next = self.next_frame + step;
        self.next_frame = if next > now { next } else { now + step };
        self.core.paced(now);
        let moving = self.moving();
        self.capture.meter.settle(moving);
    }

    fn on_event(&mut self, ev: Event) {
        if let Event::Watch(on) = ev {
            return self.watch(on);
        }
        match self.core.on_event(ev) {
            Outcome::Done => {}
            Outcome::State(reply) => {
                let _ = reply.send(self.core.state(self.status()));
            }
            Outcome::Changed(_) => self.apply(),
        }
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
