use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const IDLE_FPS: f32 = 1.0;
const LINGER: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Idle,
    Active,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Idle => "idle",
            Mode::Active => "active",
        }
    }

    fn window(self) -> Duration {
        match self {
            Mode::Idle => Duration::from_secs(5),
            Mode::Active => Duration::from_secs(2),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Activity {
    pub mode: Mode,
    pub connections: u32,
    pub measured_fps: f32,
    pub target_fps: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    None,
    Joined,
    Woke,
}

#[derive(Default)]
pub struct Monitor {
    mode: Mode,
    connections: u32,
    left: Option<Instant>,
    sent: VecDeque<Instant>,
}

impl Monitor {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    fn enter(&mut self, mode: Mode) {
        self.mode = mode;
        self.left = None;
        self.sent.clear();
    }

    pub fn connected(&mut self, count: u32, now: Instant) -> Change {
        let before = std::mem::replace(&mut self.connections, count);
        if count > 0 {
            self.left = None;
        } else if before > 0 {
            self.left = Some(now);
        }
        match self.mode {
            _ if count <= before => Change::None,
            Mode::Active => Change::Joined,
            Mode::Idle => {
                self.enter(Mode::Active);
                Change::Woke
            }
        }
    }

    pub fn rest_at(&self) -> Option<Instant> {
        self.left.map(|at| at + LINGER)
    }

    pub fn rest(&mut self, now: Instant) -> bool {
        let due = self.rest_at().is_some_and(|at| now >= at);
        if due {
            self.enter(Mode::Idle);
        }
        due
    }

    pub fn sent(&mut self, now: Instant) {
        self.sent.push_back(now);
        let window = self.mode.window();
        while self.sent.front().is_some_and(|at| now.saturating_duration_since(*at) > window) {
            self.sent.pop_front();
        }
    }

    fn measured_fps(&self, now: Instant) -> f32 {
        let window = self.mode.window();
        let mut recent = self.sent.iter().filter(|at| now.saturating_duration_since(**at) <= window);
        let (Some(first), Some(last)) = (recent.next(), self.sent.back()) else { return 0.0 };
        let gaps = recent.count();
        if gaps == 0 {
            return 0.0;
        }
        let step = last.saturating_duration_since(*first).as_secs_f32() / gaps as f32;
        let silence = now.saturating_duration_since(*last).as_secs_f32();
        1.0 / step.max(silence).max(1.0e-4)
    }

    pub fn activity(&self, full_fps: f32, now: Instant) -> Activity {
        Activity {
            mode: self.mode,
            connections: self.connections,
            measured_fps: self.measured_fps(now),
            target_fps: match self.mode {
                Mode::Idle => IDLE_FPS,
                Mode::Active => full_fps,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_client_wakes_it_at_once_and_a_second_one_only_joins() {
        let t = Instant::now();
        let mut m = Monitor::default();
        assert_eq!(m.mode(), Mode::Idle);
        assert_eq!(m.connected(0, t), Change::None);
        assert_eq!(m.connected(1, t), Change::Woke);
        assert_eq!(m.mode(), Mode::Active);
        assert_eq!(m.connected(1, t), Change::None);
        assert_eq!(m.connected(2, t), Change::Joined);
        assert_eq!(m.connected(1, t), Change::None);
        assert!(!m.rest(t + ms(60_000)));
        assert_eq!(m.mode(), Mode::Active);
    }

    #[test]
    fn it_rests_only_after_every_client_stayed_away() {
        let t = Instant::now();
        let mut m = Monitor::default();
        m.connected(1, t);
        m.connected(0, t + ms(1000));
        assert!(!m.rest(t + ms(3000)));
        assert_eq!(m.connected(1, t + ms(3000)), Change::Joined);
        assert!(!m.rest(t + ms(20_000)));
        m.connected(0, t + ms(20_000));
        m.connected(0, t + ms(22_000));
        assert_eq!(m.rest_at(), Some(t + ms(20_000) + LINGER));
        assert!(m.rest(t + ms(20_000) + LINGER));
        assert_eq!(m.mode(), Mode::Idle);
        assert_eq!(m.rest_at(), None);
        assert_eq!(m.connected(1, t + ms(40_000)), Change::Woke);
    }

    #[test]
    fn the_rate_is_measured_from_the_frames_sent() {
        let t = Instant::now();
        let mut m = Monitor::default();
        assert_eq!(m.activity(60.0, t).measured_fps, 0.0);
        for i in 0..6 {
            m.sent(t + ms(1000 * i));
        }
        let idle = m.activity(60.0, t + ms(5400));
        assert!((idle.measured_fps - 1.0).abs() < 0.01, "{}", idle.measured_fps);
        assert_eq!(idle.target_fps, IDLE_FPS);
        let t = t + ms(6000);
        m.connected(1, t);
        assert_eq!(m.activity(60.0, t).measured_fps, 0.0);
        for i in 0..300 {
            m.sent(t + ms(20 * i));
        }
        let end = t + ms(20 * 299);
        let live = m.activity(60.0, end + ms(5));
        assert!((live.measured_fps - 50.0).abs() < 0.5, "{}", live.measured_fps);
        assert_eq!((live.target_fps, live.connections, live.mode), (60.0, 1, Mode::Active));
        assert!(m.activity(60.0, end + ms(1000)).measured_fps <= 1.0);
        assert_eq!(m.activity(60.0, end + ms(5000)).measured_fps, 0.0);
    }
}
