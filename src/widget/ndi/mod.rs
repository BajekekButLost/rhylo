mod capture;
mod sdk;

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use serde_json::{Map, Value, json};
use smithay_client_toolkit::reexports::calloop::{self, EventLoop, channel};

use self::capture::{Capture, pack};
use self::sdk::Sender;
use super::options::Options;
use super::shared::{self, Core, Event, Outcome};
use crate::launch::Launch;

const CONNECTION_CHECK: Duration = Duration::from_millis(250);
const SLACK: Duration = Duration::from_millis(1);

struct Ndi {
    core: Core,
    capture: Capture,
    sender: Sender,
    source: String,
    connections: u32,
    next_check: Instant,
    next_frame: Instant,
}

pub fn available() -> Result<()> {
    sdk::available()
}

pub fn run(opts: Options, launch: Launch, source: String) -> Result<()> {
    let size = opts.ndi_size();
    let fps = opts.ndi_fps;
    let (core, events) = Core::start(opts, launch)?;
    let sender = Sender::new(&source, fps)?;
    let capture = Capture::new(size)?;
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
    shared::catch_signals();
    let now = Instant::now();
    let mut n = Ndi {
        core,
        capture,
        sender,
        source,
        connections: 0,
        next_check: now,
        next_frame: now,
    };
    n.apply();
    let result = loop {
        if shared::stopped() {
            break Ok(());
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
        let Self { capture, sender, .. } = self;
        capture.collect(&mut |w, h, data: &[u8]| sender.send(w, h, |dst| pack(data, w, h, dst)));
        if now >= self.next_check {
            self.next_check = now + CONNECTION_CHECK;
            let count = self.sender.connections();
            if count != self.connections {
                log::info!("NDI receivers connected: {count}");
            }
            if count > self.connections {
                self.core.app.dirty = true;
            }
            self.connections = count;
        }
        if self.connections > 0 {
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
        let Self { core, capture, sender, .. } = self;
        core.build(&capture.gpu, &mut capture.renderer, core.opts.ndi_scale, now);
        capture.render(&mut core.view.frame, &mut core.text, &mut |w, h, data: &[u8]| sender.send(w, h, |dst| pack(data, w, h, dst)));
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

    fn status(&self) -> Map<String, Value> {
        let opts = &self.core.opts;
        let (w, h) = self.capture.gpu.size();
        let v = json!({
            "mapped": true,
            "output": null,
            "size": [opts.size.0, opts.size.1],
            "scale": opts.ndi_scale,
            "ndi": {
                "source": self.source,
                "connections": self.connections,
                "resolution": [w, h],
                "fps": opts.ndi_fps,
                "adapter": self.capture.gpu.adapter,
            },
        });
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }
}
