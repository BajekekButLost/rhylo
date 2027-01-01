use std::collections::HashMap;

use super::effects::{SCROLL_CURVE, ripple_delay, spring_step};
use crate::anim::{Spring, physical};

const MANUAL_FREQ: f64 = 5.0;
const SPRING_REST: f64 = 0.0005;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollPhysics {
    pub spring: (f64, f64, f64),
    pub line_delay: f64,
}

#[derive(Debug, Clone, Copy)]
struct Tween {
    from: f64,
    start: f64,
    duration: f64,
    spring: Option<((f64, f64, f64), f64)>,
}

impl Tween {
    fn value(&self, now: f64) -> f64 {
        if now <= self.start {
            return self.from;
        }
        match self.spring {
            Some((spring, rate)) => self.from * (1.0 - spring_step((now - self.start) * rate, spring).min(1.0)),
            None => self.from * (1.0 - SCROLL_CURVE.ease((now - self.start) / self.duration)),
        }
    }

    fn done(&self, now: f64) -> bool {
        now >= self.start + self.duration
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollMode {
    Rigid,
    Ripple,
}

#[derive(Debug, Clone)]
pub struct Scroller {
    spring: Spring,
    base: f64,
    tweens: HashMap<usize, Tween>,
    last_target: Option<usize>,
    initialized: bool,
    jumped: bool,
}

impl Default for Scroller {
    fn default() -> Self {
        Self {
            spring: Spring::new(0.0, 1.0, 1.0),
            base: 0.0,
            tweens: HashMap::new(),
            last_target: None,
            initialized: false,
            jumped: false,
        }
    }
}

pub struct ScrollInput<'a> {
    pub now: f64,
    pub dt: f64,
    pub desired: f64,
    pub target: usize,
    pub tops: &'a [f64],
    pub mode: ScrollMode,
    pub silence: f64,
    pub viewport: f64,
    pub manual: bool,
    pub direct: bool,
    pub speed: f64,
    pub physics: Option<ScrollPhysics>,
}

fn settle_time((mass, stiffness, damping): (f64, f64, f64)) -> f64 {
    let (freq, z) = physical((mass, stiffness, damping));
    let w = freq * std::f64::consts::TAU;
    let decay = if z < 1.0 { z * w } else { w * (z - (z * z - 1.0).sqrt()) };
    (1.0 / SPRING_REST).ln() / decay.max(1e-6)
}

impl Scroller {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn shift(&mut self, by: f64) {
        self.base += by;
        self.spring.position += by;
        self.spring.goal += by;
    }

    pub fn base(&self) -> f64 {
        self.base
    }

    pub fn item_offset(&self, item: usize, now: f64) -> f64 {
        self.tweens.get(&item).map(|t| t.value(now)).unwrap_or(0.0)
    }

    pub fn jumped(&self) -> bool {
        self.jumped
    }

    pub fn is_animating(&self) -> bool {
        !self.tweens.is_empty() || !self.spring.is_settled()
    }

    pub fn update(&mut self, input: ScrollInput) {
        let ScrollInput {
            now,
            dt,
            desired,
            target,
            tops,
            mode,
            silence,
            viewport,
            manual,
            direct,
            speed,
            physics,
        } = input;
        let speed = speed.clamp(0.1, 5.0);
        let (freq, damping) = physics.map_or((1.0, 1.0), |p| physical(p.spring));
        (self.spring.frequency, self.spring.damping) = if manual { (MANUAL_FREQ, 1.0) } else { (freq * speed, damping) };
        self.tweens.retain(|_, t| !t.done(now));
        self.jumped = !self.initialized || (desired - self.base).abs() > viewport * 1.5;
        if !self.initialized {
            self.initialized = true;
            self.spring.snap(desired);
            self.base = desired;
            self.last_target = Some(target);
            return;
        }
        let jump = self.jumped;
        if manual || mode == ScrollMode::Rigid {
            if jump || !manual {
                self.tweens.clear();
            }
            if jump {
                self.spring.snap(desired);
            } else {
                if manual && direct {
                    self.spring.position += desired - self.spring.goal;
                }
                self.spring.set_goal(desired);
                let ahead = desired - self.spring.position;
                self.spring.step(dt);
                if !manual && (desired - self.spring.position) * ahead < 0.0 {
                    self.spring.snap(desired);
                }
            }
            self.base = self.spring.position;
            self.last_target = Some(target);
            return;
        }
        let target_changed = self.last_target != Some(target);
        if (desired - self.base).abs() < 1e-9 {
            self.spring.snap(desired);
            self.last_target = Some(target);
            return;
        }
        if jump {
            self.tweens.clear();
            self.base = desired;
            self.spring.snap(desired);
            self.last_target = Some(target);
            return;
        }
        let old_base = self.base;
        let duration = match physics {
            Some(p) => settle_time(p.spring) / speed,
            None => super::effects::scroll_duration(silence) / speed,
        };
        let lo = tops.partition_point(|&y| y < old_base.min(desired) - viewport);
        let hi = tops.partition_point(|&y| y < old_base.max(desired) + viewport * 2.0);
        for (item, _) in tops.iter().enumerate().take(hi).skip(lo) {
            let current = self.item_offset(item, now);
            let from = desired - old_base + current;
            if from.abs() < 1e-6 {
                self.tweens.remove(&item);
                continue;
            }
            let delay = match physics {
                _ if !target_changed || item <= target => 0.0,
                Some(p) => p.line_delay * (item - target) as f64 / speed,
                None => ripple_delay(item - target) / speed,
            };
            self.tweens.insert(
                item,
                Tween {
                    from,
                    start: now + delay,
                    duration,
                    spring: physics.map(|p| (p.spring, speed)),
                },
            );
        }
        self.base = desired;
        self.spring.snap(desired);
        self.last_target = Some(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ripple_converges_to_target() {
        let tops = [0.0, 3.0, 6.0, 9.0, 12.0];
        let mut s = Scroller::default();
        let input = |now: f64, desired: f64, target: usize| ScrollInput {
            now,
            dt: 1.0 / 60.0,
            desired,
            target,
            tops: &tops,
            mode: ScrollMode::Ripple,
            silence: 0.5,
            viewport: 20.0,
            manual: false,
            direct: false,
            speed: 1.0,
            physics: None,
        };
        s.update(input(0.0, 0.0, 0));
        s.update(input(1.0, 3.0, 1));
        assert_eq!(s.base(), 3.0);
        assert!((s.item_offset(2, 1.0) - 3.0).abs() < 1e-9);
        assert!(s.item_offset(2, 3.0).abs() < 1e-9);
    }

    #[test]
    fn spring_ripple_cascades_by_line_delay() {
        let tops = [0.0, 3.0, 6.0, 9.0, 12.0];
        let physics = ScrollPhysics { spring: (1.0, 100.0, 18.0), line_delay: 0.05 };
        let mut s = Scroller::default();
        let input = |now: f64, desired: f64, target: usize| ScrollInput {
            now,
            dt: 1.0 / 60.0,
            desired,
            target,
            tops: &tops,
            mode: ScrollMode::Ripple,
            silence: 0.5,
            viewport: 20.0,
            manual: false,
            direct: false,
            speed: 1.0,
            physics: Some(physics),
        };
        s.update(input(0.0, 0.0, 0));
        s.update(input(1.0, 3.0, 1));
        assert!((s.item_offset(3, 1.1) - 3.0).abs() < 1e-9);
        assert!(s.item_offset(1, 1.05) < 3.0);
        assert!(s.item_offset(2, 1.2) < s.item_offset(3, 1.2));
        assert!(s.item_offset(4, 3.0).abs() < 1e-2);
    }

    fn by_hand(desired: f64, direct: bool) -> ScrollInput<'static> {
        ScrollInput {
            now: 1.0,
            dt: 1.0 / 60.0,
            desired,
            target: 0,
            tops: &[0.0, 100.0],
            mode: ScrollMode::Ripple,
            silence: 0.5,
            viewport: 1000.0,
            manual: true,
            direct,
            speed: 0.6,
            physics: None,
        }
    }

    #[test]
    fn a_touchpad_moves_the_page_without_delay() {
        let mut s = Scroller::default();
        s.update(by_hand(0.0, true));
        s.update(by_hand(37.0, true));
        assert_eq!(s.base(), 37.0);
    }

    #[test]
    fn a_wheel_notch_lands_quickly_at_any_scroll_speed() {
        let mut s = Scroller::default();
        s.update(by_hand(0.0, false));
        for _ in 0..9 {
            s.update(by_hand(60.0, false));
        }
        assert!(s.base() > 54.0 && s.base() < 60.0, "{}", s.base());
    }

    #[test]
    fn springs_stop_at_the_line_instead_of_bouncing_back() {
        let tops = [0.0, 100.0, 200.0, 300.0];
        for mode in [ScrollMode::Ripple, ScrollMode::Rigid] {
            let mut s = Scroller::default();
            let mut last = f64::MAX;
            for frame in 0..240 {
                let target = (frame / 12).min(3);
                s.update(ScrollInput {
                    now: frame as f64 / 60.0,
                    dt: 1.0 / 60.0,
                    desired: tops[target],
                    target,
                    tops: &tops,
                    mode,
                    silence: 0.5,
                    viewport: 800.0,
                    manual: false,
                    direct: false,
                    speed: 1.0,
                    physics: Some(ScrollPhysics { spring: (1.0, 100.0, 6.0), line_delay: 0.05 }),
                });
                let place = s.item_offset(3, frame as f64 / 60.0) - s.base();
                assert!(mode == ScrollMode::Ripple || place <= last, "{last} -> {place} at frame {frame}");
                assert!(place >= -300.0 - 1e-9, "{mode:?} passed the line: {place}");
                last = place;
            }
        }
    }

    #[test]
    fn rigid_spring_moves_smoothly() {
        let tops = [0.0, 10.0];
        let mut s = Scroller::default();
        let mk = |desired: f64| ScrollInput {
            now: 0.0,
            dt: 1.0 / 60.0,
            desired,
            target: 0,
            tops: &tops,
            mode: ScrollMode::Rigid,
            silence: 0.5,
            viewport: 20.0,
            manual: false,
            direct: false,
            speed: 1.0,
            physics: None,
        };
        s.update(mk(0.0));
        s.update(mk(10.0));
        assert!(s.base() > 0.0 && s.base() < 10.0);
    }
}
