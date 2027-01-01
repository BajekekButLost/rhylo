use std::collections::HashMap;
use std::f64::consts::TAU;

use super::effects::{SCROLL_CURVE, ripple_delay, scroll_duration, spring_step};
use crate::anim::{Spring, physical};

const MANUAL_FREQ: f64 = 5.0;
const SPRING_REST: f64 = 0.0005;
const RIGID_SPRING: (f64, f64, f64) = (1.0, TAU * TAU, 2.0 * TAU);
const ARRIVED: f64 = 0.02;
const ARRIVAL_STEPS: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollPhysics {
    pub spring: (f64, f64, f64),
    pub line_delay: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollMotion {
    pub mode: ScrollMode,
    pub speed: f64,
    pub physics: Option<ScrollPhysics>,
}

impl ScrollMotion {
    fn rate(&self) -> f64 {
        self.speed.clamp(0.1, 5.0)
    }

    fn spring(&self) -> Option<(f64, f64, f64)> {
        match (self.physics, self.mode) {
            (Some(p), _) => Some(p.spring),
            (None, ScrollMode::Rigid) => Some(RIGID_SPRING),
            (None, ScrollMode::Ripple) => None,
        }
    }

    pub fn duration(&self, silence: f64) -> f64 {
        self.spring().map_or_else(|| scroll_duration(silence), settle_time) / self.rate()
    }

    fn progress(&self, share: f64) -> f64 {
        match self.spring() {
            Some(spring) => spring_step(share * settle_time(spring), spring).min(1.0),
            None => SCROLL_CURVE.ease(share),
        }
    }

    pub fn arrival_share(&self) -> f64 {
        (0..ARRIVAL_STEPS)
            .rev()
            .map(|i| i as f64 / ARRIVAL_STEPS as f64)
            .find(|&share| 1.0 - self.progress(share) > ARRIVED)
            .map_or(0.0, |share| share + 1.0 / ARRIVAL_STEPS as f64)
    }
}

#[derive(Debug, Clone, Copy)]
struct Tween {
    from: f64,
    start: f64,
    duration: f64,
    motion: ScrollMotion,
}

impl Tween {
    fn value(&self, now: f64) -> f64 {
        if now <= self.start {
            return self.from;
        }
        self.from * (1.0 - self.motion.progress((now - self.start) / self.duration))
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
    pub motion: ScrollMotion,
    pub silence: f64,
    pub viewport: f64,
    pub manual: bool,
    pub direct: bool,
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
            motion,
            silence,
            viewport,
            manual,
            direct,
        } = input;
        let speed = motion.rate();
        let (freq, damping) = physical(motion.spring().unwrap_or(RIGID_SPRING));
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
        if manual || motion.mode == ScrollMode::Rigid {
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
        let duration = motion.duration(silence);
        let lo = tops.partition_point(|&y| y < old_base.min(desired) - viewport);
        let hi = tops.partition_point(|&y| y < old_base.max(desired) + viewport * 2.0);
        for (item, _) in tops.iter().enumerate().take(hi).skip(lo) {
            let current = self.item_offset(item, now);
            let from = desired - old_base + current;
            if from.abs() < 1e-6 {
                self.tweens.remove(&item);
                continue;
            }
            let delay = match motion.physics {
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
                    motion,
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

    const PHYSICS: ScrollPhysics = ScrollPhysics { spring: (1.0, 100.0, 18.0), line_delay: 0.05 };

    fn motion(mode: ScrollMode, speed: f64, physics: Option<ScrollPhysics>) -> ScrollMotion {
        ScrollMotion { mode, speed, physics }
    }

    #[test]
    fn arrival_matches_the_drawn_scroll() {
        let tops = [0.0, 100.0];
        let step = 1.0 / 240.0;
        for mode in [ScrollMode::Rigid, ScrollMode::Ripple] {
            for physics in [None, Some(PHYSICS)] {
                for speed in [0.25, 1.0, 3.0] {
                    for silence in [0.0, 1.0] {
                        let motion = motion(mode, speed, physics);
                        let arrival = motion.arrival_share() * motion.duration(silence);
                        let mut s = Scroller::default();
                        let mut now = 0.0;
                        let mut arrived = None;
                        let mut goal = 0.0;
                        while now < 20.0 {
                            s.update(ScrollInput {
                                now,
                                dt: step,
                                desired: goal,
                                target: (goal > 0.0) as usize,
                                tops: &tops,
                                motion,
                                silence,
                                viewport: 1000.0,
                                manual: false,
                                direct: false,
                            });
                            let left = 100.0 - s.base() + s.item_offset(1, now);
                            if left.abs() > 2.0 {
                                arrived = None;
                            } else {
                                arrived = arrived.or(Some(now));
                            }
                            goal = 100.0;
                            now += step;
                        }
                        let drawn = arrived.unwrap() - step;
                        assert!((drawn - arrival).abs() < 0.03 * motion.duration(silence), "{motion:?}: {drawn} {arrival}");
                    }
                }
            }
        }
    }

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
            motion: motion(ScrollMode::Ripple, 1.0, None),
            silence: 0.5,
            viewport: 20.0,
            manual: false,
            direct: false,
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
        let mut s = Scroller::default();
        let input = |now: f64, desired: f64, target: usize| ScrollInput {
            now,
            dt: 1.0 / 60.0,
            desired,
            target,
            tops: &tops,
            motion: motion(ScrollMode::Ripple, 1.0, Some(PHYSICS)),
            silence: 0.5,
            viewport: 20.0,
            manual: false,
            direct: false,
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
            motion: motion(ScrollMode::Ripple, 0.6, None),
            silence: 0.5,
            viewport: 1000.0,
            manual: true,
            direct,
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
                    motion: motion(mode, 1.0, Some(ScrollPhysics { spring: (1.0, 100.0, 6.0), line_delay: 0.05 })),
                    silence: 0.5,
                    viewport: 800.0,
                    manual: false,
                    direct: false,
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
            motion: motion(ScrollMode::Rigid, 1.0, None),
            silence: 0.5,
            viewport: 20.0,
            manual: false,
            direct: false,
        };
        s.update(mk(0.0));
        s.update(mk(10.0));
        assert!(s.base() > 0.0 && s.base() < 10.0);
    }
}
