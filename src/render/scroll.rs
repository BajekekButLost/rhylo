use std::f64::consts::{PI, TAU};

use super::effects::{QUICK_SCROLL_CURVE, SCROLL_CURVE, bloom, quick_scroll_duration, ripple_delay, scroll_duration, spring_step};
use crate::anim::{Spring, physical};

const MANUAL_FREQ: f64 = 5.0;
const SPRING_REST: f64 = 0.00001;
const ARRIVED: f64 = 0.02;
const ARRIVAL_STEPS: u32 = 100;
const GLIDE_SPRING: (f64, f64) = (1.0, 1.0);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    Quick,
    Timed,
    Spring { frequency: f64, damping: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stagger {
    Together,
    Ripple,
    Every(f64),
}

impl Stagger {
    fn delay(self, rows_below: usize) -> f64 {
        match self {
            Stagger::Together => 0.0,
            Stagger::Ripple => ripple_delay(rows_below),
            Stagger::Every(secs) => secs * rows_below as f64,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollMode {
    pub motion: Motion,
    pub stagger: Stagger,
}

impl ScrollMode {
    pub fn chosen(staggered: bool, smooth: bool) -> Self {
        let (frequency, damping) = GLIDE_SPRING;
        Self {
            motion: match (staggered, smooth) {
                (_, true) => Motion::Spring { frequency, damping },
                (true, false) => Motion::Timed,
                (false, false) => Motion::Quick,
            },
            stagger: if staggered { Stagger::Ripple } else { Stagger::Together },
        }
    }

    pub fn flow() -> Self {
        let (frequency, damping) = physical(bloom::LINE_CHANGE_SPRING);
        Self {
            motion: Motion::Spring { frequency, damping },
            stagger: Stagger::Every(bloom::LINE_DELAY),
        }
    }

    pub fn as_one_page(self) -> Self {
        let motion = match self.motion {
            Motion::Spring { .. } => self.motion,
            _ => Self::chosen(false, true).motion,
        };
        Self {
            motion,
            stagger: Stagger::Together,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollMotion {
    pub mode: ScrollMode,
    pub speed: f64,
}

impl ScrollMotion {
    fn rate(&self) -> f64 {
        self.speed.clamp(0.1, 5.0)
    }

    pub fn duration(&self, distance_px: f64, silence: f64) -> f64 {
        let secs = match self.mode.motion {
            Motion::Quick => quick_scroll_duration(distance_px),
            Motion::Timed => scroll_duration(silence),
            Motion::Spring { frequency, damping } => settle_time(frequency, damping),
        };
        secs / self.rate()
    }

    fn progress(&self, share: f64) -> f64 {
        match self.mode.motion {
            Motion::Quick => QUICK_SCROLL_CURVE.ease(share),
            Motion::Timed => SCROLL_CURVE.ease(share),
            Motion::Spring { frequency, damping } => {
                let w = frequency * TAU;
                let t = share * settle_time(frequency, damping);
                if t >= first_arrival(frequency, damping) { 1.0 } else { spring_step(t, (1.0, w * w, 2.0 * damping * w)) }
            }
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

fn settle_time(frequency: f64, damping: f64) -> f64 {
    let w = frequency * TAU;
    let decay = if damping < 1.0 { damping * w } else { w * (damping - (damping * damping - 1.0).sqrt()) };
    (1.0 / SPRING_REST).ln() / decay.max(1e-6)
}

fn first_arrival(frequency: f64, damping: f64) -> f64 {
    if damping >= 1.0 {
        return f64::INFINITY;
    }
    (PI - damping.acos()) / (frequency * TAU * (1.0 - damping * damping).sqrt())
}

fn step_without_bouncing(spring: &mut Spring, dt: f64) {
    let ahead = spring.goal - spring.position;
    spring.step(dt);
    if (spring.goal - spring.position) * ahead < 0.0 {
        spring.snap(spring.goal);
    }
}

#[derive(Debug, Clone, Copy)]
struct Cascade {
    stagger: Stagger,
    from: usize,
    rows: usize,
    rising: bool,
}

impl Cascade {
    const TOGETHER: Cascade = Cascade {
        stagger: Stagger::Together,
        from: 0,
        rows: 0,
        rising: false,
    };

    fn delay(&self, item: usize) -> f64 {
        let rank = if self.rising { self.from.saturating_sub(item) } else { item.saturating_sub(self.from) };
        self.stagger.delay(rank.min(self.rows))
    }

    fn longest(&self) -> f64 {
        self.stagger.delay(self.rows)
    }
}

#[derive(Debug, Clone, Copy)]
struct Step {
    delta: f64,
    start: f64,
    duration: f64,
    motion: ScrollMotion,
    cascade: Cascade,
}

impl Step {
    fn left(&self, item: usize, now: f64) -> f64 {
        let t = now - self.start - self.cascade.delay(item) / self.motion.rate();
        if t <= 0.0 {
            return self.delta;
        }
        self.delta * (1.0 - self.motion.progress(t / self.duration))
    }

    fn done(&self, now: f64) -> bool {
        now >= self.start + self.cascade.longest() / self.motion.rate() + self.duration
    }
}

#[derive(Debug, Clone)]
pub struct Scroller {
    page: Spring,
    base: f64,
    steps: Vec<Step>,
    last_target: Option<usize>,
    initialized: bool,
    jumped: bool,
}

impl Default for Scroller {
    fn default() -> Self {
        Self {
            page: Spring::new(0.0, 1.0, 1.0),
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
    pub motion: ScrollMotion,
    pub silence: f64,
    pub viewport: f64,
    pub unit_px: f64,
    pub manual: bool,
    pub direct: bool,
}

impl Scroller {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn shift(&mut self, by: f64) {
        self.base += by;
        self.page.position += by;
        self.page.goal += by;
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
        !self.steps.is_empty() || !self.page.is_settled()
    }

    fn cascade(&self, input: &ScrollInput) -> Cascade {
        let &ScrollInput { now, desired, target, tops, viewport, .. } = input;
        let stagger = input.motion.mode.stagger;
        if desired > self.page.goal {
            let end = tops.partition_point(|&y| y < desired + viewport);
            return Cascade {
                stagger,
                from: target,
                rows: end.saturating_sub(target),
                rising: false,
            };
        }
        let lowest = (0..tops.len())
            .rev()
            .find(|&i| tops[i] - self.base + self.item_offset(i, now) < viewport)
            .unwrap_or(target);
        let highest = tops.partition_point(|&y| y < desired).saturating_sub(1);
        Cascade {
            stagger: match stagger {
                Stagger::Every(_) => Stagger::Ripple,
                other => other,
            },
            from: lowest,
            rows: lowest.saturating_sub(highest),
            rising: true,
        }
    }

    fn land(&mut self, desired: f64) {
        self.page.snap(desired);
        self.base = desired;
    }

    pub fn update(&mut self, input: ScrollInput) {
        let ScrollInput {
            now,
            dt,
            desired,
            target,
            motion,
            silence,
            viewport,
            unit_px,
            manual,
            direct,
            ..
        } = input;
        self.steps.retain(|s| !s.done(now));
        self.jumped = !self.initialized || (desired - self.base).abs() > viewport * 1.5;
        let target_changed = self.last_target.replace(target) != Some(target);
        if !self.initialized {
            self.initialized = true;
            self.land(desired);
            return;
        }
        if self.jumped {
            self.steps.clear();
            self.land(desired);
            return;
        }
        let glide = match motion.mode.motion {
            Motion::Spring { frequency, damping } if !manual && motion.mode.stagger == Stagger::Together => Some((frequency * motion.rate(), damping)),
            _ => None,
        };
        (self.page.frequency, self.page.damping) = glide.unwrap_or((MANUAL_FREQ, 1.0));
        let by_steps = !manual && glide.is_none();
        let delta = desired - self.page.goal;
        if by_steps && delta.abs() >= 1e-6 {
            self.steps.push(Step {
                delta,
                start: now,
                duration: motion.duration(delta * unit_px, silence),
                motion,
                cascade: if target_changed { self.cascade(&input) } else { Cascade::TOGETHER },
            });
        }
        if by_steps || (manual && direct) {
            self.page.position += delta;
        }
        self.page.set_goal(desired);
        if manual {
            self.page.step(dt);
        } else {
            step_without_bouncing(&mut self.page, dt);
        }
        self.base = self.page.position;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOPS: [f64; 8] = [0.0, 100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0];
    const STEP: f64 = 1.0 / 120.0;

    fn combos() -> [ScrollMode; 4] {
        [
            ScrollMode::chosen(false, false),
            ScrollMode::chosen(true, false),
            ScrollMode::chosen(false, true),
            ScrollMode::chosen(true, true),
        ]
    }

    struct Rig {
        scroller: Scroller,
        mode: ScrollMode,
        speed: f64,
        now: f64,
    }

    impl Rig {
        fn new(mode: ScrollMode, speed: f64) -> Self {
            let mut rig = Self {
                scroller: Scroller::default(),
                mode,
                speed,
                now: 0.0,
            };
            rig.frame(0);
            rig
        }

        fn frame(&mut self, target: usize) {
            self.now += STEP;
            self.scroller.update(ScrollInput {
                now: self.now,
                dt: STEP,
                desired: TOPS[target],
                target,
                tops: &TOPS,
                motion: ScrollMotion { mode: self.mode, speed: self.speed },
                silence: 0.0,
                viewport: 600.0,
                unit_px: 1.0,
                manual: false,
                direct: false,
            });
        }

        fn run(&mut self, target: usize, secs: f64) {
            for _ in 0..(secs / STEP).round() as usize {
                self.frame(target);
            }
        }

        fn y(&self, item: usize) -> f64 {
            TOPS[item] - self.scroller.base() + self.scroller.item_offset(item, self.now)
        }

        fn arrival(&mut self, target: usize, item: usize) -> f64 {
            let start = self.now;
            while (self.y(item) - (TOPS[item] - TOPS[target])).abs() > 1.0 {
                self.frame(target);
                assert!(self.now - start < 10.0, "{:?} never arrives", self.mode);
            }
            self.now - start
        }
    }

    #[test]
    fn arrival_matches_the_drawn_scroll() {
        let step = 1.0 / 480.0;
        for mode in combos().into_iter().chain([ScrollMode::flow()]) {
            for speed in [0.25, 1.0, 3.0] {
                for (distance, silence) in [(40.0, 0.0), (100.0, 1.0), (900.0, 0.4)] {
                    for unit_px in [1.0, 20.0] {
                        let motion = ScrollMotion { mode, speed };
                        let duration = motion.duration(distance * unit_px, silence);
                        let arrival = motion.arrival_share() * duration;
                        let tops = [0.0, distance];
                        let mut s = Scroller::default();
                        let mut arrived = None;
                        for frame in 0..(duration * 1.5 / step) as usize {
                            let now = frame as f64 * step;
                            let target = (frame > 0) as usize;
                            s.update(ScrollInput {
                                now,
                                dt: step,
                                desired: tops[target],
                                target,
                                tops: &tops,
                                motion,
                                silence,
                                viewport: 1000.0,
                                unit_px,
                                manual: false,
                                direct: false,
                            });
                            let left = distance - s.base() + s.item_offset(1, now);
                            arrived = if left.abs() > ARRIVED * distance { None } else { arrived.or(Some(now)) };
                        }
                        let drawn = arrived.unwrap() - step;
                        assert!((drawn - arrival).abs() < 0.03 * duration + 2.0 * step, "{motion:?} over {distance}: {drawn} {arrival}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_combination_reaches_the_line_and_comes_to_rest() {
        for mode in combos().into_iter().chain([ScrollMode::flow()]) {
            let mut rig = Rig::new(mode, 1.0);
            rig.run(1, 6.0);
            for (item, top) in TOPS.iter().enumerate() {
                assert!((rig.y(item) - (top - 100.0)).abs() < 1e-2, "{mode:?} leaves line {item} at {}", rig.y(item));
            }
            assert!(!rig.scroller.is_animating(), "{mode:?}");
        }
    }

    #[test]
    fn a_line_change_starts_without_a_jump() {
        for mode in combos().into_iter().chain([ScrollMode::flow()]) {
            let mut rig = Rig::new(mode, 1.0);
            rig.frame(1);
            for (item, top) in TOPS.iter().enumerate() {
                assert!((rig.y(item) - top).abs() < 3.0, "{mode:?} moves line {item} to {}", rig.y(item));
            }
        }
    }

    #[test]
    fn only_staggered_combinations_spread_the_lines() {
        for (mode, spread) in combos().into_iter().zip([false, true, false, true]) {
            let mut rig = Rig::new(mode, 1.0);
            rig.run(1, 0.1);
            let moved = |item: usize| TOPS[item] - rig.y(item);
            assert!(moved(1) > 1.0, "{mode:?}");
            if spread {
                assert!(moved(1) > moved(2) && moved(2) >= moved(4), "{mode:?}");
                assert!(moved(4).abs() < 1e-9, "{mode:?}");
            } else {
                assert!((moved(1) - moved(4)).abs() < 1e-9, "{mode:?}");
            }
        }
    }

    #[test]
    fn the_default_scroll_is_quicker_than_the_others() {
        let [quick, staggered, smooth, both] = combos().map(|mode| Rig::new(mode, 1.0).arrival(1, 1));
        assert!(quick < 0.2, "{quick}");
        assert!(quick < staggered && staggered < smooth, "{quick} {staggered} {smooth}");
        assert!((smooth - both).abs() < 0.05, "{smooth} {both}");
    }

    #[test]
    fn the_default_scroll_takes_longer_over_longer_distances_up_to_a_limit() {
        assert!((quick_scroll_duration(144.0) - 0.2).abs() < 1e-9);
        assert_eq!(quick_scroll_duration(-144.0), quick_scroll_duration(144.0));
        assert_eq!(quick_scroll_duration(1e6), 1.5);
    }

    #[test]
    fn speed_applies_to_every_combination() {
        for mode in combos().into_iter().chain([ScrollMode::flow()]) {
            let slow = Rig::new(mode, 0.5).arrival(1, 4);
            let fast = Rig::new(mode, 2.0).arrival(1, 4);
            assert!((slow / fast - 4.0).abs() < 0.6, "{mode:?} {slow} {fast}");
        }
    }

    #[test]
    fn smooth_staggered_lines_keep_moving_when_the_next_line_comes_early() {
        let mut rig = Rig::new(ScrollMode::chosen(true, true), 1.0);
        rig.run(1, 0.35);
        let before = rig.y(5);
        rig.frame(1);
        let pace = before - rig.y(5);
        assert!(pace > 0.1);
        let mut last = rig.y(5);
        for _ in 0..12 {
            rig.frame(2);
            let moved = last - rig.y(5);
            assert!(moved > pace * 0.5, "{moved} after {pace}");
            last = rig.y(5);
        }
    }

    #[test]
    fn springs_stop_at_the_line_instead_of_bouncing_back() {
        let (frequency, damping) = physical((1.0, 100.0, 6.0));
        for stagger in [Stagger::Together, Stagger::Ripple, Stagger::Every(0.05)] {
            let mode = ScrollMode {
                motion: Motion::Spring { frequency, damping },
                stagger,
            };
            let mut rig = Rig::new(mode, 1.0);
            let mut last = [f64::MAX; 8];
            for frame in 0..480 {
                rig.frame((frame / 24).min(3));
                for (item, last) in last.iter_mut().enumerate() {
                    let y = rig.y(item);
                    assert!(y <= *last + 1e-9, "{mode:?} line {item}: {last} -> {y} at frame {frame}");
                    assert!(y >= TOPS[item] - 300.0 - 1e-9, "{mode:?} line {item} passed its place: {y}");
                    *last = y;
                }
            }
        }
    }

    #[test]
    fn shifting_moves_every_line_at_once_and_keeps_the_scroll_going() {
        for mode in combos().into_iter().chain([ScrollMode::flow()]) {
            let mut rig = Rig::new(mode, 1.0);
            rig.run(1, 0.1);
            let before: Vec<f64> = (0..TOPS.len()).map(|i| rig.y(i)).collect();
            rig.scroller.shift(25.0);
            for (item, before) in before.iter().enumerate() {
                assert!((rig.y(item) - (before - 25.0)).abs() < 1e-9, "{mode:?}");
            }
        }
    }

    #[test]
    fn switching_the_toggles_during_a_scroll_does_not_jump() {
        for from in combos() {
            for to in combos() {
                let mut rig = Rig::new(from, 1.0);
                rig.run(1, 0.1);
                let before = rig.y(4);
                rig.mode = to;
                rig.frame(1);
                assert!((rig.y(4) - before).abs() < 20.0, "{from:?} to {to:?}");
                rig.run(1, 6.0);
                assert!((rig.y(4) - 300.0).abs() < 1e-2, "{from:?} to {to:?}");
            }
        }
    }

    #[test]
    fn far_targets_are_reached_at_once() {
        for mode in combos() {
            let mut rig = Rig::new(mode, 1.0);
            let mut input = |now: f64, desired: f64| {
                rig.scroller.update(ScrollInput {
                    now,
                    dt: STEP,
                    desired,
                    target: 7,
                    tops: &TOPS,
                    motion: ScrollMotion { mode, speed: 1.0 },
                    silence: 0.0,
                    viewport: 100.0,
                    unit_px: 1.0,
                    manual: false,
                    direct: false,
                })
            };
            input(1.0, 700.0);
            assert!(rig.scroller.jumped());
            assert_eq!(rig.scroller.base(), 700.0);
            assert_eq!(rig.scroller.item_offset(7, 1.0), 0.0);
        }
    }

    #[test]
    fn a_few_long_steps_finish_every_scroll() {
        for mode in combos().into_iter().chain([ScrollMode::flow()]) {
            for speed in [0.1, 1.0, 5.0] {
                let mut s = Scroller::default();
                let mut step = |now: f64, target: usize| {
                    s.update(ScrollInput {
                        now,
                        dt: 20.0,
                        desired: TOPS[target],
                        target,
                        tops: &TOPS,
                        motion: ScrollMotion { mode, speed },
                        silence: 0.5,
                        viewport: 600.0,
                        unit_px: 1.0,
                        manual: false,
                        direct: false,
                    });
                    (s.base() - s.item_offset(7, now), s.is_animating())
                };
                step(0.0, 1);
                step(20.0, 3);
                step(40.0, 3);
                assert_eq!(step(60.0, 3), (300.0, false), "{mode:?} at speed {speed}");
            }
        }
    }

    #[test]
    fn flow_cascades_by_its_line_delay() {
        let mut rig = Rig::new(ScrollMode::flow(), 1.0);
        rig.run(1, 0.09);
        assert!((rig.y(3) - 300.0).abs() < 1e-9);
        assert!(rig.y(1) < 100.0 && rig.y(2) < 200.0);
        assert!(100.0 - rig.y(1) > 200.0 - rig.y(2));
    }

    #[test]
    fn unsynced_lyrics_always_move_as_one_page() {
        for mode in combos().into_iter().chain([ScrollMode::flow()]) {
            let page = mode.as_one_page();
            assert_eq!(page.stagger, Stagger::Together);
            assert!(matches!(page.motion, Motion::Spring { .. }));
        }
    }

    const VIEWPORT: f64 = 900.0;

    fn every_mode() -> Vec<ScrollMode> {
        combos().into_iter().chain([ScrollMode::flow()]).collect()
    }

    fn staggered_modes() -> [ScrollMode; 3] {
        [ScrollMode::chosen(true, false), ScrollMode::chosen(true, true), ScrollMode::flow()]
    }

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
        mode: ScrollMode,
        speed: f64,
        now: f64,
        target: usize,
        wheel: Option<f64>,
        squeeze: f64,
        ys: Vec<f64>,
    }

    impl Page {
        fn new(heights: &[f64], mode: ScrollMode, speed: f64, target: usize) -> Self {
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
                mode,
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
            self.now += STEP;
            self.scroller.update(ScrollInput {
                now: self.now,
                dt: STEP,
                desired: self.desired(),
                target: self.target,
                tops: &self.tops,
                motion: ScrollMotion { mode: self.mode, speed: self.speed },
                silence: 0.5,
                viewport: VIEWPORT,
                unit_px: 1.0,
                manual: self.wheel.is_some(),
                direct: false,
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
            for _ in 0..(secs / STEP).ceil() as usize {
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
        assert!(moved.iter().any(|m| m.abs() > 3.0), "{:?} was not moving", before.mode);
        for (a, b) in moved.iter().zip(left_alone.moved_since(before)) {
            assert!((a - b).abs() < 2.0, "{:?} moved {a} instead of {b}", before.mode);
        }
    }

    #[test]
    fn one_click_back_keeps_the_gaps() {
        for mode in every_mode() {
            let mut page = Page::new(&[100.0; 40], mode, 1.0, 20);
            page.click(16, 3.0);
            assert!(page.squeeze < 1.0, "{mode:?} squeezed {}", page.squeeze);
        }
    }

    #[test]
    fn going_back_starts_at_the_lowest_visible_line() {
        for mode in staggered_modes() {
            let mut page = Page::new(&[100.0; 40], mode, 1.0, 20);
            let rest = page.clone();
            page.click(17, 0.15);
            let moved = page.moved_since(&rest);
            assert!(moved[25] > 1.0);
            assert!((moved[30] - moved[25]).abs() < 1e-9);
            for i in 21..25 {
                assert!(moved[i] < moved[i + 1], "{mode:?} {i} {moved:?}");
            }
            assert!(moved[17].abs() < 1e-9);
            page.run(0.12);
            assert!(page.moved_since(&rest)[17] > 1.0);
        }
    }

    #[test]
    fn a_new_click_carries_the_motion_on() {
        for mode in every_mode() {
            let wait = if mode.stagger == Stagger::Together { 0.1 } else { 0.25 };
            for (first, second) in [(17, 14), (17, 19), (23, 20), (23, 25)] {
                let mut page = Page::new(&[100.0; 40], mode, 1.0, 20);
                page.click(first, wait);
                assert_motion_carries_on(&page, |p| p.click(second, STEP));
            }
        }
    }

    #[test]
    fn a_click_carries_a_wheel_glide_on() {
        for mode in staggered_modes() {
            let mut page = Page::new(&[100.0; 40], mode, 1.0, 20);
            page.wheel = Some(page.desired() - 300.0);
            page.run(0.03);
            assert_motion_carries_on(&page, |p| p.click(18, STEP));
            page.click(18, 8.0);
            assert!(page.strays() < 0.01 && page.squeeze < 1.0);
            assert!(!page.scroller.is_animating());
        }
    }

    #[test]
    fn random_fast_clicks_never_overlap_and_always_settle() {
        for seed in 1..300u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let heights: Vec<f64> = (0..60).map(|_| [60.0, 90.0, 180.0, 420.0][dice.roll(4)]).collect();
            let modes = every_mode();
            let speed = [0.5, 1.0, 2.0][dice.roll(3)];
            let mut page = Page::new(&heights, modes[dice.roll(modes.len())], speed, 30);
            for _ in 0..25 {
                let step = 1 + dice.roll(3);
                let back = dice.roll(3) > 0;
                let target = if back { page.target.saturating_sub(step) } else { (page.target + step).min(59) };
                match dice.roll(10) {
                    0 | 1 => {
                        page.wheel = Some(page.desired() + [-240.0, 240.0][dice.roll(2)]);
                        page.run(0.05);
                    }
                    2 => page.mode = modes[dice.roll(modes.len())],
                    _ => {}
                }
                page.click(target, [0.01, 0.03, 0.08, 0.15, 0.3][dice.roll(5)]);
            }
            page.run(8.0);
            assert!(page.squeeze < 1e-6, "seed {seed} squeezed {}", page.squeeze);
            assert!(page.strays() < 0.01, "seed {seed} strays {}", page.strays());
            assert!(!page.scroller.is_animating(), "seed {seed}");
        }
    }

    #[test]
    fn fast_clicks_forward_never_pass_the_line_or_turn_around() {
        for seed in 1..100u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let heights: Vec<f64> = (0..60).map(|_| [60.0, 90.0, 180.0, 420.0][dice.roll(4)]).collect();
            let modes = every_mode();
            let mut page = Page::new(&heights, modes[dice.roll(modes.len())], [0.5, 1.0, 2.0][dice.roll(3)], 5);
            let mut wait = 0;
            for frame in 0..1_200 {
                if wait == 0 && frame < 400 {
                    page.target = (page.target + 1 + dice.roll(2)).min(59);
                    wait = 1 + dice.roll(40);
                }
                wait = wait.saturating_sub(1);
                let before = page.clone();
                page.frame();
                let desired = page.desired();
                for (i, moved) in page.moved_since(&before).into_iter().enumerate() {
                    assert!(moved <= 1e-6, "seed {seed} {:?}: line {i} came back by {moved}", page.mode);
                    assert!(page.ys[i] >= page.tops[i] - desired - 1e-6, "seed {seed} {:?}: line {i} went too far", page.mode);
                }
            }
        }
    }

    fn by_hand(desired: f64, direct: bool) -> ScrollInput<'static> {
        ScrollInput {
            now: 1.0,
            dt: 1.0 / 60.0,
            desired,
            target: 0,
            tops: &[0.0, 100.0],
            motion: ScrollMotion {
                mode: ScrollMode::chosen(true, false),
                speed: 0.6,
            },
            silence: 0.5,
            viewport: 1000.0,
            unit_px: 1.0,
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
}
