use std::time::{Duration, Instant};

use crate::config::DesktopConfig;

const SAME_RATE: f64 = 1.05;
const HIDDEN_AFTER: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pace {
    Screen,
    Below(Duration),
    Free(Duration),
}

impl Pace {
    pub fn choose(cfg: &DesktopConfig, refresh: f64, resting: bool, can_run_free: bool) -> Self {
        let idle = if resting { cfg.unfocused_fps } else { 0 };
        let cap = match (cfg.max_fps, idle) {
            (0, 0) => return Pace::Screen,
            (0, idle) => (idle as f64).min(1.0 / refresh),
            (max, 0) => max as f64,
            (max, idle) => max.min(idle) as f64,
        };
        let step = 1.0 / cap.clamp(1.0, 1000.0);
        if step > refresh * SAME_RATE {
            Pace::Below(Duration::from_secs_f64(step))
        } else if step * SAME_RATE < refresh && can_run_free {
            Pace::Free(Duration::from_secs_f64(step))
        } else {
            Pace::Screen
        }
    }

    pub fn is_free(self) -> bool {
        matches!(self, Pace::Free(_))
    }

    pub fn fps(self, refresh: f64) -> f64 {
        match self {
            Pace::Screen => 1.0 / refresh,
            Pace::Below(step) | Pace::Free(step) => 1.0 / step.as_secs_f64(),
        }
    }

    pub fn wait(self, now: Instant, next: Instant, refresh: f64) -> Option<Instant> {
        let early = match self {
            Pace::Screen => return None,
            Pace::Below(_) => Duration::from_secs_f64(refresh * 0.5),
            Pace::Free(_) => Duration::ZERO,
        };
        (now + early < next).then_some(next)
    }

    pub fn after(self, now: Instant, due: Instant) -> Instant {
        let step = match self {
            Pace::Screen => return now,
            Pace::Below(step) | Pace::Free(step) => step,
        };
        let next = due + step;
        match self {
            Pace::Free(_) => next.max(now),
            _ if next > now => next,
            _ => now + step,
        }
    }
}

#[derive(Default)]
pub struct Beacon {
    asked: Option<Instant>,
    lost: bool,
}

impl Beacon {
    pub fn waiting(&self) -> bool {
        self.asked.is_some()
    }

    pub fn ask(&mut self, now: Instant) {
        self.asked.get_or_insert(now);
    }

    pub fn answer(&mut self) -> bool {
        self.lost = false;
        self.asked.take().is_some()
    }

    pub fn hidden(&mut self, now: Instant) -> bool {
        self.lost |= self.asked.is_some_and(|at| now.saturating_duration_since(at) > HIDDEN_AFTER);
        self.lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ60: f64 = 1.0 / 60.0;

    fn cfg(max_fps: u32, unfocused_fps: u32) -> DesktopConfig {
        DesktopConfig { max_fps, unfocused_fps, ..Default::default() }
    }

    #[test]
    fn the_limit_is_not_bound_to_the_screen() {
        assert_eq!(Pace::choose(&cfg(0, 0), HZ60, false, true), Pace::Screen);
        assert_eq!(Pace::choose(&cfg(60, 0), HZ60, false, true), Pace::Screen);
        assert!(matches!(Pace::choose(&cfg(30, 0), HZ60, false, true), Pace::Below(_)));
        let free = Pace::choose(&cfg(360, 0), HZ60, false, true);
        assert!(free.is_free() && (free.fps(HZ60) - 360.0).abs() < 0.01);
        assert_eq!(Pace::choose(&cfg(360, 0), HZ60, false, false), Pace::Screen);
    }

    #[test]
    fn the_unfocused_limit_only_lowers_the_rate() {
        assert!((Pace::choose(&cfg(360, 15), HZ60, true, true).fps(HZ60) - 15.0).abs() < 0.01);
        assert!((Pace::choose(&cfg(0, 15), HZ60, true, true).fps(HZ60) - 15.0).abs() < 0.01);
        assert!(Pace::choose(&cfg(360, 15), HZ60, false, true).is_free());
        assert_eq!(Pace::choose(&cfg(0, 60), 1.0 / 60.0, true, true), Pace::Screen);
        assert!((Pace::choose(&cfg(30, 60), HZ60, true, true).fps(HZ60) - 30.0).abs() < 0.01);
    }

    #[test]
    fn late_frames_keep_the_rhythm_without_a_burst() {
        let start = Instant::now();
        let step = Duration::from_millis(3);
        let free = Pace::Free(step);
        let slightly = start + Duration::from_millis(1);
        assert_eq!(free.after(slightly, start), start + step);
        let very = start + Duration::from_millis(40);
        assert_eq!(free.after(very, start), very);
    }

    #[test]
    fn a_window_counts_as_hidden_until_the_screen_answers() {
        let start = Instant::now();
        let mut b = Beacon::default();
        assert!(!b.hidden(start + Duration::from_secs(9)));
        b.ask(start);
        assert!(!b.hidden(start + Duration::from_millis(100)));
        assert!(b.hidden(start + Duration::from_secs(1)));
        assert!(b.answer());
        assert!(!b.hidden(start + Duration::from_secs(2)));
    }
}
