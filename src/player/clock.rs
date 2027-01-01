use std::time::{Duration, Instant};

const SLACK: f64 = 0.02;
const SEEK_GUARD: Duration = Duration::from_millis(3000);
const STALE_JUMP: f64 = 1.2;
const RECENT: usize = 4;
const HELD_CORRECTION: f64 = 1.0;

#[derive(Debug, Clone, Copy)]
struct Observation {
    value: f64,
    first_seen: Instant,
    not_before: Instant,
}

#[derive(Debug, Clone)]
pub struct PlaybackClock {
    anchor_pos: f64,
    anchor_at: Instant,
    rate: f64,
    playing: bool,
    observation: Option<Observation>,
    last_sample_at: Option<Instant>,
    freshness: i32,
    guard_until: Option<Instant>,
    stale_values: Vec<f64>,
    recent_values: Vec<f64>,
    display: f64,
    display_at: Instant,
    reached: f64,
    jumps: u64,
    pub smoothing: bool,
    pub snap_threshold: f64,
    pub duration: Option<f64>,
}

impl Default for PlaybackClock {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            anchor_pos: 0.0,
            anchor_at: now,
            rate: 1.0,
            playing: false,
            observation: None,
            last_sample_at: None,
            freshness: 0,
            guard_until: None,
            stale_values: Vec::new(),
            recent_values: Vec::new(),
            display: 0.0,
            display_at: now,
            reached: 0.0,
            jumps: 0,
            smoothing: true,
            snap_threshold: 0.5,
            duration: None,
        }
    }
}

fn secs(later: Instant, earlier: Instant) -> f64 {
    later.saturating_duration_since(earlier).as_secs_f64()
}

impl PlaybackClock {
    pub fn reset(&mut self, position: f64, at: Instant, playing: bool, rate: f64) {
        self.playing = playing;
        self.rate = if rate > 0.0 { rate } else { 1.0 };
        self.observation = None;
        self.last_sample_at = None;
        self.freshness = 0;
        self.guard_until = None;
        self.stale_values.clear();
        self.recent_values.clear();
        self.exact(position, at);
        self.display = self.raw(Instant::now());
        self.display_at = Instant::now();
        self.reached = self.display;
        self.jumps += 1;
    }

    pub fn switch_player(&mut self, position: f64, at: Instant, playing: bool, rate: f64) {
        let (reached, jumps) = (self.reached, self.jumps);
        self.reset(position, at, playing, rate);
        (self.reached, self.jumps) = (reached, jumps);
    }

    pub fn jump(&mut self, position: f64, at: Instant) {
        self.sample(position, at, true);
        self.reached = self.display;
        self.jumps += 1;
    }

    fn arm_guard(&mut self, position: f64, at: Instant) {
        let mut stale = std::mem::take(&mut self.recent_values);
        if let Some(o) = self.observation {
            stale.push(o.value);
        }
        stale.retain(|v| (v - position).abs() > 1e-6);
        self.stale_values = stale;
        self.guard_until = Some(at + SEEK_GUARD);
    }

    fn is_stale(&mut self, position: f64, at: Instant) -> bool {
        let Some(until) = self.guard_until else { return false };
        if at > until {
            self.guard_until = None;
            self.stale_values.clear();
            return false;
        }
        let repeats_old = self.stale_values.iter().any(|v| (v - position).abs() < 1e-6);
        repeats_old || (position - self.raw(at)).abs() > STALE_JUMP
    }

    fn exact(&mut self, position: f64, at: Instant) {
        self.anchor_pos = position;
        self.anchor_at = at;
        self.observation = Some(Observation {
            value: position,
            first_seen: at,
            not_before: at,
        });
        self.last_sample_at = Some(at);
    }

    pub fn set_playing(&mut self, playing: bool, rate: f64, now: Instant) {
        if playing != self.playing || (rate > 0.0 && (rate - self.rate).abs() > f64::EPSILON) {
            let pos = self.raw(now);
            self.anchor_pos = pos;
            self.anchor_at = now;
            self.playing = playing;
            if rate > 0.0 {
                self.rate = rate;
            }
            self.observation = None;
            if !playing {
                self.display = pos;
                self.display_at = now;
            }
        }
    }

    pub fn sample(&mut self, position: f64, at: Instant, forced: bool) {
        if forced {
            self.arm_guard(position, at);
            self.exact(position, at);
            self.display = self.raw(Instant::now());
            self.display_at = Instant::now();
            return;
        }
        if self.is_stale(position, at) {
            return;
        }
        self.recent_values.push(position);
        if self.recent_values.len() > RECENT {
            self.recent_values.remove(0);
        }
        if !self.playing {
            self.exact(position, at);
            return;
        }
        let previous = self.last_sample_at.unwrap_or(at);
        self.last_sample_at = Some(at);
        let gap = secs(at, previous);
        if let Some(prev) = self.observation
            && gap > 0.02
            && gap < 0.35
        {
            let advanced = position - prev.value;
            if advanced.abs() < 1e-6 {
                self.freshness = (self.freshness - 1).max(-4);
            } else if (advanced - gap * self.rate).abs() < 0.04 {
                self.freshness = (self.freshness + 1).min(4);
            }
        }
        if self.freshness >= 2 {
            self.observation = Some(Observation {
                value: position,
                first_seen: at,
                not_before: at,
            });
            if (self.raw(at) - position).abs() > SLACK {
                self.anchor_pos = position;
                self.anchor_at = at;
            }
            return;
        }
        let obs = match self.observation {
            Some(o) if (o.value - position).abs() < 1e-6 => o,
            _ => Observation {
                value: position,
                first_seen: at,
                not_before: previous.min(at),
            },
        };
        self.observation = Some(obs);
        let lo = obs.value + secs(at, obs.first_seen) * self.rate;
        let hi = obs.value + secs(at, obs.not_before) * self.rate;
        let predicted = self.raw(at);
        if predicted < lo - SLACK {
            self.anchor_pos = lo;
            self.anchor_at = at;
        } else if predicted > hi + SLACK {
            self.anchor_pos = hi;
            self.anchor_at = at;
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn drift(&self, other: &Self) -> Option<f64> {
        let alike = self.jumps == other.jumps
            && self.rate == other.rate
            && self.playing == other.playing
            && self.duration == other.duration
            && self.smoothing == other.smoothing
            && self.snap_threshold == other.snap_threshold;
        let at = self.anchor_at.max(other.anchor_at);
        alike.then(|| (self.raw(at) - other.raw(at)).abs())
    }

    pub fn follow(&mut self, other: &Self) {
        self.anchor_pos = other.anchor_pos;
        self.anchor_at = other.anchor_at;
        self.rate = other.rate;
        self.playing = other.playing;
        self.duration = other.duration;
        self.smoothing = other.smoothing;
        self.snap_threshold = other.snap_threshold;
        if self.jumps != other.jumps {
            self.jumps = other.jumps;
            self.display_at = Instant::now();
            self.display = self.raw(self.display_at);
            self.reached = self.display;
        }
    }

    pub fn raw(&self, now: Instant) -> f64 {
        let elapsed = if self.playing { secs(now, self.anchor_at) * self.rate } else { 0.0 };
        let p = (self.anchor_pos + elapsed).max(0.0);
        match self.duration {
            Some(d) if d > 0.0 => p.min(d),
            _ => p,
        }
    }

    pub fn now(&mut self, now: Instant) -> f64 {
        let raw = self.raw(now);
        if !self.smoothing || !self.playing {
            self.display = raw;
            self.display_at = now;
            return raw;
        }
        let dt = secs(now, self.display_at);
        let predicted = self.display + dt * self.rate;
        let err = raw - predicted;
        self.display = if err.abs() > self.snap_threshold {
            raw
        } else {
            predicted + err * (1.0 - (-dt / 0.3).exp())
        };
        self.display_at = now;
        self.display
    }

    pub fn held_back(&mut self, now: Instant) -> f64 {
        let shown = self.now(now);
        let behind = self.reached - shown;
        if behind > 0.0 && behind <= HELD_CORRECTION {
            return behind;
        }
        self.reached = shown;
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn coarse_player_does_not_pull_clock_back() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(10.0, t0, true, 1.0);
        for step in 1..=20u64 {
            let at = t0 + ms(step * 250);
            let true_pos = 10.0 + (step * 250) as f64 / 1000.0;
            let reported = 10.0 + (true_pos - 10.0).floor();
            c.sample(reported, at, false);
            assert!((c.raw(at) - true_pos).abs() < 0.03, "step {step}: {} vs {true_pos}", c.raw(at));
        }
    }

    #[test]
    fn coarse_player_corrects_a_late_start() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        let true_start = 10.7;
        c.reset(10.0, t0, true, 1.0);
        for step in 1..=16u64 {
            let at = t0 + ms(step * 100);
            let true_pos = true_start + (step * 100) as f64 / 1000.0;
            let reported = 10.0 + (true_pos - 10.0).floor();
            c.sample(reported, at, false);
        }
        let at = t0 + ms(1600);
        let true_pos = true_start + 1.6;
        assert!((c.raw(at) - true_pos).abs() < 0.12, "{} vs {true_pos}", c.raw(at));
    }

    #[test]
    fn fresh_player_tracks_exactly() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(5.0, t0, true, 1.0);
        let at = t0 + ms(1000);
        c.sample(6.4, at, false);
        assert!((c.raw(at) - 6.4).abs() < 1e-6);
        let at2 = t0 + ms(2000);
        c.sample(7.4, at2, false);
        assert!((c.raw(at2) - 7.4).abs() < 0.03);
    }

    #[test]
    fn fresh_player_is_followed_after_slow_polls() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(100.0, t0, true, 1.0);
        let speed = 1.005;
        for step in 1..=30u64 {
            let at = t0 + ms(step * 100);
            c.sample(100.0 + (step * 100) as f64 / 1000.0 * speed, at, false);
        }
        for step in 1..=10u64 {
            let at = t0 + ms(3000 + step * 1000);
            let truth = 100.0 + (3000 + step * 1000) as f64 / 1000.0 * speed;
            c.sample(truth, at, false);
            assert!((c.raw(at) - truth).abs() <= SLACK + 1e-9, "{} vs {truth}", c.raw(at));
        }
    }

    #[test]
    fn coarse_player_converges_with_spread_polls() {
        let t0 = Instant::now();
        let reported = |t: f64| {
            let step = (t - 0.037).floor() + 0.037;
            50.0 + step.max(0.0)
        };
        let mut c = PlaybackClock::default();
        c.reset(49.91, t0, true, 1.0);
        let mut t = 0.0;
        let mut phase = 0.0;
        while t < 12.0 {
            let base = if t < 3.5 { 0.1 } else { 1.0 };
            phase = (phase + 0.618_033_988_749_895) % 1.0;
            t += base * (0.5 + phase);
            let at = t0 + Duration::from_secs_f64(t);
            c.sample(reported(t), at, false);
        }
        let at = t0 + Duration::from_secs_f64(t);
        assert!((c.raw(at) - (50.0 + t)).abs() < 0.025, "{} vs {}", c.raw(at), 50.0 + t);
    }

    #[test]
    fn switching_from_a_fresh_player_does_not_drag_a_coarse_one_back() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(100.0, t0, true, 1.0);
        for step in 1..=10u64 {
            c.sample(100.0 + step as f64 * 0.1, t0 + ms(step * 100), false);
        }
        let switch = t0 + ms(1050);
        c.reset(15.0, switch, true, 1.0);
        for step in 1..=5u64 {
            let at = switch + ms(step * 100);
            c.sample(15.0, at, false);
            let truth = 15.0 + step as f64 * 0.1;
            assert!((c.raw(at) - truth).abs() < 0.03, "step {step}: {} vs {truth}", c.raw(at));
        }
    }

    #[test]
    fn pauses_hold_position() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(5.0, t0, true, 1.0);
        let t1 = t0 + Duration::from_secs(1);
        c.set_playing(false, 1.0, t1);
        assert!((c.raw(t1 + Duration::from_secs(10)) - 6.0).abs() < 1e-6);
    }

    #[test]
    fn stale_positions_after_a_seek_are_ignored() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(10.0, t0, true, 1.0);
        for step in 1..=20u64 {
            let at = t0 + ms(step * 100);
            let truth = 10.0 + step as f64 * 0.1;
            c.sample(10.0 + (truth - 10.0).floor(), at, false);
        }
        let seek_at = t0 + ms(2050);
        c.sample(60.0, seek_at, true);
        for step in 1..=30u64 {
            let at = seek_at + ms(step * 100);
            let truth = 60.0 + step as f64 * 0.1;
            let reported = if step <= 6 { 12.0 } else { 60.0 + (truth - 60.0 - 0.6).floor() + 0.6 };
            c.sample(reported, at, false);
            assert!((c.raw(at) - truth).abs() < 0.15, "step {step}: clock {} vs {truth}", c.raw(at));
        }
    }

    #[test]
    fn paused_seek_is_not_undone_by_stale_polls() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(30.0, t0, false, 1.0);
        c.sample(30.0, t0 + ms(100), false);
        c.sample(50.0, t0 + ms(200), true);
        c.sample(30.0, t0 + ms(300), false);
        c.sample(30.0, t0 + ms(400), false);
        assert!((c.raw(t0 + ms(400)) - 50.0).abs() < 1e-9);
        c.sample(50.0, t0 + ms(500), false);
        assert!((c.raw(t0 + ms(500)) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn small_corrections_do_not_take_the_scroll_back() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(20.0, t0, true, 1.0);
        let at = t0 + ms(5000);
        assert_eq!(c.held_back(at), 0.0);
        c.set_playing(false, 1.0, at);
        c.sample(24.78, at, true);
        assert!((c.held_back(at) - 0.22).abs() < 1e-9);
        c.set_playing(true, 1.0, at);
        let mut last = 0.0;
        for step in 0..60u64 {
            let now = at + ms(step * 16);
            let held = c.held_back(now);
            let follow = c.now(now) + held;
            assert!(follow >= last - 1e-9, "{last} -> {follow}");
            last = follow;
        }
        assert_eq!(c.held_back(at + ms(1000)), 0.0);
    }

    #[test]
    fn a_correction_larger_than_the_hold_is_followed() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(20.0, t0, false, 1.0);
        assert_eq!(c.held_back(t0), 0.0);
        c.sample(18.5, t0 + ms(100), false);
        assert_eq!(c.held_back(t0 + ms(100)), 0.0);
        c.sample(18.0, t0 + ms(200), false);
        assert!((c.held_back(t0 + ms(200)) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_seek_in_the_app_is_never_held() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(20.0, t0, false, 1.0);
        c.held_back(t0);
        c.jump(19.6, t0 + ms(100));
        assert_eq!(c.held_back(t0 + ms(100)), 0.0);
        c.sample(19.5, t0 + ms(150), true);
        assert!((c.held_back(t0 + ms(150)) - 0.1).abs() < 1e-9);
    }

    #[test]
    fn switching_players_mid_song_keeps_the_hold() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(20.0, t0, false, 1.0);
        c.held_back(t0);
        c.switch_player(19.7, t0 + ms(100), false, 1.0);
        assert!((c.held_back(t0 + ms(100)) - 0.3).abs() < 1e-9);
        c.reset(19.7, t0 + ms(200), false, 1.0);
        assert_eq!(c.held_back(t0 + ms(200)), 0.0);
    }

    #[test]
    fn genuine_jumps_without_a_seek_signal_are_followed() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(10.0, t0, true, 1.0);
        let at = t0 + ms(4000);
        c.sample(90.0, at, false);
        assert!((c.raw(at) - 90.0).abs() < 0.2);
    }

    #[test]
    fn forced_samples_reanchor() {
        let t0 = Instant::now();
        let mut c = PlaybackClock::default();
        c.reset(5.0, t0, true, 1.0);
        let at = t0 + ms(500);
        c.sample(42.0, at, true);
        assert!((c.raw(at) - 42.0).abs() < 1e-6);
    }
}
