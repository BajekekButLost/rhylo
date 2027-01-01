mod activity;
mod capture;
mod sdk;
pub mod session;

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use serde_json::{Map, Value, json};
use smithay_client_toolkit::reexports::calloop::{self, EventLoop, channel};

use self::activity::{Activity, Change, Mode, Monitor};
use self::capture::{Capture, pack};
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
}

pub fn run(opts: Options, launch: Launch, source: String) -> Result<()> {
    let (core, events) = Core::start(opts, launch)?;
    shared::catch_signals();
    serve(core, events, source, GraphicsCard::Automatic, &shared::stopped, None)
}

fn serve(core: Core, events: channel::Channel<Event>, source: String, card: GraphicsCard, stop: &dyn Fn() -> bool, report: Option<&Report>) -> Result<()> {
    let sender = Sender::new(&source, core.opts.ndi_fps)?;
    let capture = Capture::new(core.opts.ndi_size(), card)?;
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
    };
    n.apply();
    let result = loop {
        if stop() {
            break Ok(());
        }
        if let Some(report) = report {
            let activity = n.activity();
            report.publish(Instant::now(), activity.connections, || activity);
        }
        match event_loop.dispatch(n.core.timeout(), &mut n) {
            Ok(()) => {}
            Err(calloop::Error::IoError(e)) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => break Err(anyhow!("running the widget: {e}")),
        }
        n.after();
    };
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
    }

    fn draw(&mut self, now: Instant) {
        let Self { core, capture, sender, monitor, .. } = self;
        core.build(&capture.gpu, &mut capture.renderer, core.opts.ndi_scale, now);
        capture.render(&mut core.view.frame, &mut core.text, &mut |w, h, data: &[u8]| {
            sender.send(w, h, |dst| pack(data, w, h, dst));
            monitor.sent(now);
        });
        let step = Duration::from_secs_f64(self.core.interval);
        let next = self.next_frame + step;
        self.next_frame = if next > now { next } else { now + step };
        self.core.paced(now);
    }

    fn on_event(&mut self, ev: Event) {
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
