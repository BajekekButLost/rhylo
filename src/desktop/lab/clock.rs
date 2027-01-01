use std::time::{Duration, Instant};

const TAPS: u8 = 3;
const TAP_GAP: Duration = Duration::from_millis(1500);
pub const STEP: Duration = Duration::from_nanos(16_666_667);

#[derive(Default)]
pub struct Taps {
    count: u8,
    last: Option<Instant>,
}

impl Taps {
    pub fn tap(&mut self, now: Instant) -> bool {
        let close = self.last.is_some_and(|at| now.saturating_duration_since(at) <= TAP_GAP);
        self.count = if close { self.count + 1 } else { 1 };
        log::debug!("F12, press {} of {TAPS}, {:?} after the last", self.count, self.last.map(|at| now.saturating_duration_since(at)));
        self.last = Some(now);
        let done = self.count >= TAPS;
        if done {
            *self = Self::default();
        }
        done
    }
}

pub struct Timebase {
    real: Instant,
    shown: Instant,
    stepped: Duration,
    pub pace: f64,
    pub paused: bool,
}

impl Timebase {
    pub fn new(now: Instant) -> Self {
        Self {
            real: now,
            shown: now,
            stepped: Duration::ZERO,
            pace: 1.0,
            paused: false,
        }
    }

    pub fn rate(&self) -> f64 {
        if self.paused { 0.0 } else { self.pace }
    }

    pub fn normal(&self) -> bool {
        !self.paused && self.pace == 1.0
    }

    pub fn at(&self, now: Instant) -> Instant {
        if self.normal() {
            return now;
        }
        self.shown + now.saturating_duration_since(self.real).mul_f64(self.rate())
    }

    pub fn set(&mut self, now: Instant, pace: f64, paused: bool) {
        self.shown = self.at(now);
        self.real = now;
        self.pace = pace;
        self.paused = paused;
        if self.normal() {
            self.stepped = Duration::ZERO;
        }
    }

    pub fn step(&mut self) {
        self.shown += STEP;
        self.stepped += STEP;
    }

    pub fn stretch(&mut self, dt: f64) -> f64 {
        dt * self.rate() + std::mem::take(&mut self.stepped).as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn only_three_quick_taps_count() {
        let t = Instant::now();
        let mut taps = Taps::default();
        assert!(!taps.tap(t) && !taps.tap(t + ms(200)) && taps.tap(t + ms(400)));
        assert!(!taps.tap(t + ms(500)) && !taps.tap(t + ms(700)));
        assert!(!taps.tap(t + ms(3000)) && !taps.tap(t + ms(3200)) && taps.tap(t + ms(3400)));
    }

    #[test]
    fn taps_seen_late_by_a_busy_app_still_count() {
        let t = Instant::now();
        let mut taps = Taps::default();
        assert!(!taps.tap(t) && !taps.tap(t + ms(1000)) && taps.tap(t + ms(1000)));
    }

    #[test]
    fn time_slows_pauses_steps_and_catches_up() {
        let t = Instant::now();
        let mut time = Timebase::new(t);
        assert_eq!(time.at(t + ms(500)), t + ms(500));
        time.set(t + ms(1000), 0.5, false);
        assert_eq!(time.at(t + ms(2000)), t + ms(1500));
        assert!((time.stretch(0.1) - 0.05).abs() < 1e-9);
        time.set(t + ms(2000), 0.5, true);
        assert_eq!(time.at(t + ms(9000)), t + ms(1500));
        time.step();
        assert!((time.stretch(0.1) - STEP.as_secs_f64()).abs() < 1e-9 && time.stretch(0.1) == 0.0);
        time.set(t + ms(9000), 1.0, false);
        assert_eq!(time.at(t + ms(9100)), t + ms(9100));
    }
}
