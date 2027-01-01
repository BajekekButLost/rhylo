use std::io::{Read, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::renderer::{IntroDraw, IntroLogo};
use crate::covers::player::Frame;

const VIDEO: &[u8] = include_bytes!("../../assets/intro/logo.webm");
const FPS: f64 = 60.0;
const REVEAL_AT: Duration = Duration::from_millis(750);
const REVEAL: Duration = Duration::from_millis(800);
const EXIT: Duration = Duration::from_millis(400);
pub const TOUR_STRETCH: f32 = 1.6;
const HANDOFF_STRETCH: f32 = 1.5;
const HANDOFF_LIMIT: Duration = Duration::from_millis(900);
const FIRST_FRAME_WAIT: Duration = Duration::from_millis(700);
const READY_LIMIT: Duration = Duration::from_secs(4);
const LOGO_SIZE: f32 = 220.0;
const LOGO_SHARE: f32 = 0.42;
const EXIT_BLUR: f32 = 200.0;
const WAVE: f32 = 26.0;
const GLOW: f32 = 0.1;
const EDGE: f32 = 0.1;
const FLAT_EDGE: f32 = 1000.0;

struct Decoder {
    rx: Receiver<Frame>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Decoder {
    fn start(px: u32) -> Option<Self> {
        let mut child = crate::tools::ffmpeg()
            .args(["-hide_banner", "-loglevel", "error", "-i", "pipe:0", "-map", "0:v:0", "-an", "-sn", "-vf"])
            .arg(format!("scale={px}:{px}:out_range=tv:flags=lanczos"))
            .args(["-pix_fmt", "yuv420p", "-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdin = child.stdin.take()?;
        let mut stdout = child.stdout.take()?;
        let child = Arc::new(Mutex::new(Some(child)));
        let _ = thread::Builder::new().name("rhylo-intro-feed".into()).spawn(move || {
            let _ = stdin.write_all(VIDEO);
        });
        let (tx, rx) = sync_channel(3);
        let owner = child.clone();
        let _ = thread::Builder::new().name("rhylo-intro".into()).spawn(move || {
            let len = (px * px * 3 / 2) as usize;
            loop {
                let mut data = vec![0u8; len];
                if stdout.read_exact(&mut data).is_err() {
                    break;
                }
                if tx.send(Frame { width: px, height: px, data }).is_err() {
                    break;
                }
            }
            kill(&owner);
        });
        Some(Self { rx, child })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        kill(&self.child);
    }
}

fn kill(child: &Mutex<Option<Child>>) {
    if let Some(mut c) = child.lock().ok().and_then(|mut c| c.take()) {
        let _ = c.kill();
        let _ = c.wait();
    }
}

pub struct Intro {
    created: Instant,
    decoder: Option<Decoder>,
    start: Option<Instant>,
    shown: Option<u64>,
    queued: Option<(u64, Frame)>,
    decoded: u64,
    video: bool,
    player_seen: bool,
    reveal_at: Option<Instant>,
    dark: bool,
    wave: bool,
    stretch: f32,
    limit: Duration,
}

impl Intro {
    pub fn new(scale: f32, stretch: f32, wave: bool) -> Self {
        let px = (((LOGO_SIZE * scale).round() as u32).clamp(64, 1080) + 1) & !1;
        Self {
            created: Instant::now(),
            decoder: Decoder::start(px),
            start: None,
            shown: None,
            queued: None,
            decoded: 0,
            video: false,
            player_seen: false,
            reveal_at: None,
            dark: false,
            wave,
            stretch,
            limit: READY_LIMIT,
        }
    }

    pub fn handoff() -> Self {
        Self {
            created: Instant::now(),
            decoder: None,
            start: None,
            shown: None,
            queued: None,
            decoded: 0,
            video: false,
            player_seen: true,
            reveal_at: None,
            dark: true,
            wave: true,
            stretch: HANDOFF_STRETCH,
            limit: HANDOFF_LIMIT,
        }
    }

    pub fn starting(mut self, now: Instant) -> Self {
        self.created = now;
        self
    }

    fn scaled(&self, d: Duration) -> Duration {
        d.mul_f32(self.stretch)
    }

    pub fn saw_player(&mut self) {
        self.player_seen = true;
    }

    fn next_decoded(&mut self) -> Option<(u64, Frame)> {
        if let Some(q) = self.queued.take() {
            return Some(q);
        }
        let decoder = self.decoder.as_ref()?;
        match decoder.rx.try_recv() {
            Ok(frame) => {
                let index = self.decoded;
                self.decoded += 1;
                Some((index, frame))
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.decoder = None;
                None
            }
        }
    }

    pub fn tick(&mut self, now: Instant, loaded: bool) -> Option<Frame> {
        let mut upload = None;
        if self.start.is_none() {
            if let Some(first) = self.next_decoded() {
                self.start = Some(now);
                self.video = true;
                self.shown = Some(first.0);
                upload = Some(first.1);
            } else if self.decoder.is_none() || now.saturating_duration_since(self.created) >= FIRST_FRAME_WAIT {
                self.start = Some(now);
                self.decoder = None;
            }
        } else if let Some(start) = self.start {
            let due = (now.saturating_duration_since(start).as_secs_f64() * FPS / self.stretch as f64).floor() as u64;
            while self.shown.is_none_or(|s| s < due) {
                let Some((index, frame)) = self.next_decoded() else { break };
                if index > due {
                    self.queued = Some((index, frame));
                    break;
                }
                self.shown = Some(index);
                upload = Some(frame);
            }
        }
        if let (Some(start), None) = (self.start, self.reveal_at) {
            let elapsed = now.saturating_duration_since(start);
            let earliest = if self.video { self.scaled(REVEAL_AT) } else { Duration::ZERO };
            let ready = loaded && self.player_seen;
            if (ready && elapsed >= earliest) || elapsed >= self.limit.max(earliest) {
                self.reveal_at = Some(now);
            }
        }
        upload
    }

    fn since_reveal(&self, now: Instant) -> Option<f32> {
        self.reveal_at.map(|at| now.saturating_duration_since(at).as_secs_f32())
    }

    pub fn hides_content(&self, now: Instant) -> bool {
        self.since_reveal(now).is_none()
    }

    fn span(&self) -> f32 {
        self.scaled(if self.wave { REVEAL } else { EXIT }).as_secs_f32()
    }

    pub fn finished(&self, now: Instant) -> bool {
        self.since_reveal(now).is_some_and(|t| t >= self.span())
    }

    pub fn revealed(&self, now: Instant) -> f32 {
        self.since_reveal(now).map_or(0.0, |t| (t / self.span()).clamp(0.0, 1.0))
    }

    pub fn draw(&self, now: Instant, (w, h): (f32, f32), scale: f32) -> IntroDraw {
        let p = self.revealed(now);
        let center = [w * 0.5, h * 0.5];
        let reach = (w * w + h * h).sqrt() * 0.5;
        let edge = if self.wave { (reach * EDGE).max(24.0 * scale) } else { reach * FLAT_EDGE };
        let radius = match self.reveal_at {
            None => -edge * 2.0,
            Some(_) if self.wave => -edge + (reach + edge * 2.0) * ease_in_out_cubic(p),
            Some(_) => edge * (p - 0.5),
        };
        let logo = self.video.then(|| {
            let exit = self
                .since_reveal(now)
                .map_or(0.0, |t| (t / self.scaled(EXIT).as_secs_f32()).clamp(0.0, 1.0));
            let size = (LOGO_SIZE * scale).min(w.min(h) * LOGO_SHARE);
            IntroLogo {
                rect: [center[0] - size * 0.5, center[1] - size * 0.5, size, size],
                opacity: 1.0 - exit * exit,
                blur: EXIT_BLUR * scale * exit * exit,
            }
        });
        let calm = if self.wave { 1.0 - p } else { 0.0 };
        IntroDraw {
            center,
            radius,
            edge,
            wave: WAVE * scale * calm,
            glow: GLOW * calm,
            logo: logo.filter(|l| l.opacity > 0.002),
            dark: self.dark,
        }
    }
}

fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) * 0.5 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (1180.0, 760.0);

    fn inside(d: &IntroDraw, x: f32, y: f32) -> f32 {
        let away = ((x - d.center[0]).powi(2) + (y - d.center[1]).powi(2)).sqrt();
        let k = ((away - d.radius) / d.edge + 0.5).clamp(0.0, 1.0);
        1.0 - k * k * (3.0 - 2.0 * k)
    }

    fn revealing(wave: bool, k: f32) -> (Intro, Instant) {
        let now = Instant::now();
        let mut intro = Intro::handoff();
        intro.wave = wave;
        intro.reveal_at = Some(now);
        let at = now + Duration::from_secs_f32(intro.span() * k);
        (intro, at)
    }

    #[test]
    fn nothing_shows_before_the_reveal() {
        for wave in [true, false] {
            let mut intro = Intro::handoff();
            intro.wave = wave;
            let d = intro.draw(Instant::now(), SIZE, 1.0);
            assert_eq!(inside(&d, 590.0, 380.0), 0.0);
            assert_eq!(inside(&d, 0.0, 0.0), 0.0);
        }
    }

    #[test]
    fn the_wave_opens_from_the_centre_to_the_corners() {
        let (intro, at) = revealing(true, 0.5);
        let d = intro.draw(at, SIZE, 1.0);
        assert_eq!(inside(&d, 590.0, 380.0), 1.0);
        assert_eq!(inside(&d, 0.0, 0.0), 0.0);
        let (intro, at) = revealing(true, 1.0);
        assert_eq!(inside(&intro.draw(at, SIZE, 1.0), 0.0, 0.0), 1.0);
    }

    #[test]
    fn without_a_wave_the_whole_window_fades_in_evenly() {
        let (intro, at) = revealing(false, 0.5);
        let d = intro.draw(at, SIZE, 1.0);
        let (middle, corner) = (inside(&d, 590.0, 380.0), inside(&d, 0.0, 0.0));
        assert!((middle - 0.5).abs() < 0.01 && (corner - middle).abs() < 0.01);
        assert!(d.wave == 0.0 && d.glow == 0.0);
        let (intro, at) = revealing(false, 1.0);
        assert!(inside(&intro.draw(at, SIZE, 1.0), 0.0, 0.0) > 0.99);
    }
}
