use super::effects::{SCROLL_CURVE, ripple_delay, scroll_duration, spring_step};
use crate::anim::{Spring, physical};

const MANUAL_FREQ: f64 = 5.0;
const SPRING_REST: f64 = 0.0001;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollPhysics {
    pub spring: (f64, f64, f64),
    pub line_delay: f64,
}

#[derive(Debug, Clone, Copy)]
enum Cascade {
    Together,
    Down { from: usize, rows: usize, line_delay: Option<f64> },
    Up { from: usize, rows: usize },
}

impl Cascade {
    fn after(self, rank: usize) -> f64 {
        match self {
            Cascade::Together => 0.0,
            Cascade::Down { rows, line_delay: Some(delay), .. } => delay * rank.min(rows) as f64,
            Cascade::Down { rows, .. } | Cascade::Up { rows, .. } => ripple_delay(rank.min(rows)),
        }
    }

    fn delay(self, item: usize) -> f64 {
        match self {
            Cascade::Together => 0.0,
            Cascade::Down { from, .. } => self.after(item.saturating_sub(from)),
            Cascade::Up { from, .. } => self.after(from.saturating_sub(item)),
        }
    }

    fn longest(self) -> f64 {
        self.after(usize::MAX)
    }
}

#[derive(Debug, Clone, Copy)]
struct Step {
    delta: f64,
    start: f64,
    speed: f64,
    duration: f64,
    spring: Option<(f64, f64, f64)>,
    cascade: Cascade,
}

impl Step {
    fn left(&self, item: usize, now: f64) -> f64 {
        let t = (now - self.start) * self.speed - self.cascade.delay(item);
        let covered = match self.spring {
            Some(spring) => spring_step(t, spring),
            None => SCROLL_CURVE.ease(t / self.duration),
        };
        self.delta * (1.0 - covered)
    }

    fn done(&self, now: f64) -> bool {
        (now - self.start) * self.speed >= self.cascade.longest() + self.duration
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
    steps: Vec<Step>,
    last_target: Option<usize>,
    initialized: bool,
    jumped: bool,
}

impl Default for Scroller {
    fn default() -> Self {
        Self {
            spring: Spring::new(0.0, 1.0, 1.0),
            base: 0.0,
            steps: Vec::new(),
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

    pub fn base(&self) -> f64 {
        self.base
    }

    pub fn item_offset(&self, item: usize, now: f64) -> f64 {
        self.steps.iter().map(|s| s.left(item, now)).sum()
    }

    pub fn jumped(&self) -> bool {
        self.jumped
    }

    pub fn is_animating(&self) -> bool {
        !self.steps.is_empty() || !self.spring.is_settled()
    }

    fn cascade(&self, input: &ScrollInput) -> Cascade {
        let &ScrollInput { now, desired, target, tops, viewport, physics, .. } = input;
        if self.last_target == Some(target) {
            return Cascade::Together;
        }
        if desired > self.spring.goal {
            let end = tops.partition_point(|&y| y < desired + viewport);
            return Cascade::Down {
                from: target,
                rows: end.saturating_sub(target),
                line_delay: physics.map(|p| p.line_delay),
            };
        }
        let lowest = (0..tops.len())
            .rev()
            .find(|&i| tops[i] - self.base + self.item_offset(i, now) < viewport)
            .unwrap_or(target);
        let highest = tops.partition_point(|&y| y < desired).saturating_sub(1);
        Cascade::Up {
            from: lowest,
            rows: lowest.saturating_sub(highest),
        }
    }

    pub fn update(&mut self, input: ScrollInput) {
        let ScrollInput {
            now,
            dt,
            desired,
            target,
            mode,
            silence,
            viewport,
            manual,
            direct,
            speed,
            physics,
            ..
        } = input;
        let speed = speed.clamp(0.1, 5.0);
        let (freq, damping) = physics.map_or((1.0, 1.0), |p| physical(p.spring));
        let ripple = mode == ScrollMode::Ripple && !manual;
        (self.spring.frequency, self.spring.damping) = if manual || ripple { (MANUAL_FREQ, 1.0) } else { (freq * speed, damping) };
        self.steps.retain(|s| !s.done(now));
        self.jumped = !self.initialized || (desired - self.base).abs() > viewport * 1.5;
        if !self.initialized {
            self.initialized = true;
            self.spring.snap(desired);
            self.base = desired;
            self.last_target = Some(target);
            return;
        }
        if self.jumped {
            self.steps.clear();
            self.spring.snap(desired);
        } else {
            let delta = desired - self.spring.goal;
            if ripple && delta.abs() > 1e-9 {
                self.steps.push(Step {
                    delta,
                    start: now,
                    speed,
                    duration: physics.map_or_else(|| scroll_duration(silence), |p| settle_time(p.spring)),
                    spring: physics.map(|p| p.spring),
                    cascade: self.cascade(&input),
                });
            }
            if ripple || (manual && direct) {
                self.spring.position += delta;
            }
            self.spring.set_goal(desired);
            self.spring.step(dt);
        }
        self.base = self.spring.position;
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

    const FLOW: ScrollPhysics = ScrollPhysics { spring: (1.0, 100.0, 18.0), line_delay: 0.05 };
    const VIEWPORT: f64 = 900.0;
    const FRAME: f64 = 1.0 / 120.0;

    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % sides as u64) as usize
        }
    }

    #[derive(Clone)]
    struct Page {
        scroller: Scroller,
        tops: Vec<f64>,
        physics: Option<ScrollPhysics>,
        speed: f64,
        now: f64,
        target: usize,
        wheel: Option<f64>,
        squeeze: f64,
        ys: Vec<f64>,
    }

    impl Page {
        fn new(heights: &[f64], physics: Option<ScrollPhysics>, speed: f64, target: usize) -> Self {
            let tops = heights
                .iter()
                .scan(0.0, |y, h| {
                    let top = *y;
                    *y += h;
                    Some(top)
                })
                .collect();
            let mut page = Self {
                scroller: Scroller::default(),
                tops,
                physics,
                speed,
                now: 0.0,
                target,
                wheel: None,
                squeeze: 0.0,
                ys: Vec::new(),
            };
            page.frame();
            page
        }

        fn desired(&self) -> f64 {
            self.wheel.unwrap_or(self.tops[self.target] - VIEWPORT * 0.4)
        }

        fn frame(&mut self) {
            self.now += FRAME;
            self.scroller.update(ScrollInput {
                now: self.now,
                dt: FRAME,
                desired: self.desired(),
                target: self.target,
                tops: &self.tops,
                mode: ScrollMode::Ripple,
                silence: 0.5,
                viewport: VIEWPORT,
                manual: self.wheel.is_some(),
                direct: false,
                speed: self.speed,
                physics: self.physics,
            });
            self.ys = (0..self.tops.len())
                .map(|i| self.tops[i] - self.scroller.base() + self.scroller.item_offset(i, self.now))
                .collect();
            for i in 1..self.ys.len() {
                let rest = self.tops[i] - self.tops[i - 1];
                self.squeeze = self.squeeze.max(rest - (self.ys[i] - self.ys[i - 1]));
            }
        }

        fn run(&mut self, secs: f64) {
            for _ in 0..(secs / FRAME).ceil() as usize {
                self.frame();
            }
        }

        fn click(&mut self, target: usize, secs: f64) {
            self.target = target;
            self.wheel = None;
            self.run(secs);
        }

        fn strays(&self) -> f64 {
            let desired = self.desired();
            self.ys.iter().zip(&self.tops).map(|(y, top)| (y - (top - desired)).abs()).fold(0.0, f64::max)
        }

        fn moved_since(&self, earlier: &Page) -> Vec<f64> {
            self.ys.iter().zip(&earlier.ys).map(|(a, b)| a - b).collect()
        }
    }

    fn assert_motion_carries_on(before: &Page, interrupt: impl Fn(&mut Page)) {
        let (mut left_alone, mut interrupted) = (before.clone(), before.clone());
        left_alone.frame();
        interrupt(&mut interrupted);
        let moved = interrupted.moved_since(before);
        assert!(moved.iter().any(|m| m.abs() > 4.0), "nothing was moving");
        for (a, b) in moved.iter().zip(left_alone.moved_since(before)) {
            assert!((a - b).abs() < 2.0, "{:?} moved {a} instead of {b}", before.physics);
        }
    }

    #[test]
    fn one_click_back_keeps_the_gaps() {
        for physics in [None, Some(FLOW)] {
            let mut page = Page::new(&[100.0; 40], physics, 1.0, 20);
            page.click(16, 3.0);
            assert!(page.squeeze < 1.0, "{physics:?} squeezed {}", page.squeeze);
        }
    }

    #[test]
    fn going_back_starts_at_the_lowest_visible_line() {
        for physics in [None, Some(FLOW)] {
            let mut page = Page::new(&[100.0; 40], physics, 1.0, 20);
            let rest = page.clone();
            page.click(17, 0.15);
            let moved = page.moved_since(&rest);
            assert!(moved[25] > 1.0);
            assert!((moved[30] - moved[25]).abs() < 1e-9);
            for i in 21..25 {
                assert!(moved[i] < moved[i + 1], "{physics:?} {i} {moved:?}");
            }
            assert!(moved[17].abs() < 1e-9);
            page.run(0.1);
            assert!(page.moved_since(&rest)[17] > 1.0);
        }
    }

    #[test]
    fn a_new_click_carries_the_motion_on() {
        for physics in [None, Some(FLOW)] {
            for (first, second) in [(17, 14), (17, 19), (23, 20), (23, 25)] {
                let mut page = Page::new(&[100.0; 40], physics, 1.0, 20);
                page.click(first, 0.25);
                assert_motion_carries_on(&page, |p| p.click(second, FRAME));
            }
        }
    }

    #[test]
    fn a_click_carries_a_wheel_glide_on() {
        for physics in [None, Some(FLOW)] {
            let mut page = Page::new(&[100.0; 40], physics, 1.0, 20);
            page.wheel = Some(page.desired() - 300.0);
            page.run(0.03);
            assert_motion_carries_on(&page, |p| p.click(18, FRAME));
            page.click(18, 8.0);
            assert!(page.strays() < 0.01 && page.squeeze < 1.0);
            assert!(!page.scroller.is_animating());
        }
    }

    #[test]
    fn random_fast_clicks_never_overlap_and_always_settle() {
        let mut worst: f64 = 0.0;
        for seed in 1..200u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let heights: Vec<f64> = (0..60).map(|_| [60.0, 90.0, 180.0, 420.0][dice.roll(4)]).collect();
            let physics = [None, Some(FLOW)][dice.roll(2)];
            let speed = [0.5, 1.0, 2.0][dice.roll(3)];
            let mut page = Page::new(&heights, physics, speed, 30);
            for _ in 0..25 {
                let step = 1 + dice.roll(3);
                let back = dice.roll(3) > 0;
                let target = if back { page.target.saturating_sub(step) } else { (page.target + step).min(59) };
                if dice.roll(5) == 0 {
                    page.wheel = Some(page.desired() + [-240.0, 240.0][dice.roll(2)]);
                    page.run(0.05);
                }
                page.click(target, [0.01, 0.03, 0.08, 0.15, 0.3][dice.roll(5)]);
            }
            page.run(8.0);
            assert!(page.strays() < 0.01, "seed {seed} strays {}", page.strays());
            assert!(!page.scroller.is_animating(), "seed {seed}");
            worst = worst.max(page.squeeze);
        }
        assert!(worst < 1.5, "squeezed {worst}");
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
