use std::collections::VecDeque;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(2);

pub struct Meter {
    started: Instant,
    step: Duration,
    steady: bool,
    recent: VecDeque<(Instant, Duration)>,
    pub worst: Duration,
    pub sent: u64,
    pub late: u64,
    pub dropped: u64,
}

impl Meter {
    pub fn new(now: Instant) -> Self {
        Self {
            started: now,
            step: Duration::ZERO,
            steady: false,
            recent: VecDeque::new(),
            worst: Duration::ZERO,
            sent: 0,
            late: 0,
            dropped: 0,
        }
    }

    pub fn begin(&mut self, now: Instant, step: Duration) {
        if self.steady && !step.is_zero() {
            let slots = (now.saturating_duration_since(self.started).as_secs_f64() / step.as_secs_f64()).round() as u64;
            self.dropped += slots.saturating_sub(1);
        }
        self.started = now;
        self.step = step;
    }

    pub fn settle(&mut self, moving: bool) {
        self.steady = moving;
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    pub fn lost(&mut self) {
        self.dropped += 1;
    }

    pub fn done(&mut self, started: Instant, now: Instant) {
        let took = now.saturating_duration_since(started);
        self.sent += 1;
        self.worst = self.worst.max(took);
        if self.steady && took > self.step {
            self.late += 1;
        }
        self.recent.push_back((now, took));
        self.forget(now);
    }

    fn forget(&mut self, now: Instant) {
        while self.recent.len() > 1 && self.recent.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) > WINDOW) {
            self.recent.pop_front();
        }
    }

    pub fn average(&self) -> Option<Duration> {
        let count = self.recent.len() as u32;
        (count > 0).then(|| self.recent.iter().map(|(_, took)| *took).sum::<Duration>() / count)
    }

    pub fn reset(&mut self) {
        self.worst = Duration::ZERO;
        self.sent = 0;
        self.late = 0;
        self.dropped = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(20);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn skipped_slots_count_only_while_something_moves() {
        let t = Instant::now();
        let mut m = Meter::new(t);
        m.begin(t + ms(1000), STEP);
        m.settle(true);
        assert_eq!(m.dropped, 0);
        m.begin(t + ms(1021), STEP);
        m.begin(t + ms(1040), STEP);
        assert_eq!(m.dropped, 0);
        m.begin(t + ms(1100), STEP);
        assert_eq!(m.dropped, 2);
        m.settle(false);
        m.begin(t + ms(3000), STEP);
        assert_eq!(m.dropped, 2);
        m.lost();
        assert_eq!(m.dropped, 3);
    }

    #[test]
    fn frames_slower_than_their_slot_are_late() {
        let t = Instant::now();
        let mut m = Meter::new(t);
        assert_eq!(m.average(), None);
        m.begin(t, STEP);
        m.settle(true);
        m.done(t, t + ms(4));
        m.done(t + ms(20), t + ms(50));
        assert_eq!((m.sent, m.late, m.worst), (2, 1, ms(30)));
        assert_eq!(m.average(), Some(ms(17)));
        m.done(t + ms(5000), t + ms(5002));
        assert_eq!(m.average(), Some(ms(2)));
        m.reset();
        assert_eq!((m.sent, m.late, m.dropped, m.worst), (0, 0, 0, Duration::ZERO));
        assert_eq!(m.average(), Some(ms(2)));
    }
}
