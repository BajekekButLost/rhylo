use std::collections::HashMap;
use std::f64::consts::TAU;

use super::effects::{QUICK_SCROLL_CURVE, SCROLL_CURVE, bloom, quick_scroll_duration, ripple_delay, scroll_duration, spring_step};
use crate::anim::{Spring, physical};

const MANUAL_FREQ: f64 = 5.0;
const SPRING_REST: f64 = 0.0005;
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
                spring_step(share * settle_time(frequency, damping), (1.0, w * w, 2.0 * damping * w)).min(1.0)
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

fn step_without_bouncing(spring: &mut Spring, dt: f64) {
    let ahead = spring.goal - spring.position;
    spring.step(dt);
    if (spring.goal - spring.position) * ahead < 0.0 {
        spring.snap(spring.goal);
    }
}

#[derive(Debug, Clone, Copy)]
enum Row {
    Timed {
        from: f64,
        start: f64,
        duration: f64,
        motion: ScrollMotion,
    },
    Sprung {
        spring: Spring,
        release: f64,
    },
}

impl Row {
    fn offset(&self, now: f64) -> f64 {
        match self {
            Row::Timed { from, start, .. } if now <= *start => *from,
            Row::Timed { from, start, duration, motion } => from * (1.0 - motion.progress((now - start) / duration)),
            Row::Sprung { spring, .. } => spring.position,
        }
    }

    fn done(&self, now: f64) -> bool {
        match self {
            Row::Timed { start, duration, .. } => now >= start + duration,
            Row::Sprung { spring, release } => now >= *release && spring.goal == 0.0 && spring.is_settled(),
        }
    }

    fn advance(&mut self, now: f64, dt: f64) {
        let Row::Sprung { spring, release } = self else { return };
        if now < *release || spring.goal == 0.0 {
            step_without_bouncing(spring, dt);
            return;
        }
        let released_for = (now - *release).clamp(0.0, dt);
        step_without_bouncing(spring, dt - released_for);
        spring.set_goal(0.0);
        step_without_bouncing(spring, released_for);
    }

    fn sprung(previous: Option<&Row>, now: f64, shift: f64, delay: f64, (frequency, damping): (f64, f64)) -> Self {
        let (mut spring, waiting) = match previous {
            Some(Row::Sprung { spring, release }) => (*spring, (*release > now).then_some(*release)),
            other => {
                let mut spring = Spring::new(other.map_or(0.0, |r| r.offset(now)), frequency, damping);
                spring.set_goal(0.0);
                (spring, None)
            }
        };
        (spring.frequency, spring.damping) = (frequency, damping);
        spring.position += shift;
        spring.goal += shift;
        let release = now + delay;
        Row::Sprung {
            spring,
            release: waiting.map_or(release, |w| w.min(release)),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Scroller {
    page: Spring,
    base: f64,
    rows: HashMap<usize, Row>,
    last_target: Option<usize>,
    initialized: bool,
    jumped: bool,
}

impl Default for Scroller {
    fn default() -> Self {
        Self {
            page: Spring::new(0.0, 1.0, 1.0),
            base: 0.0,
            rows: HashMap::new(),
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
        self.rows.get(&item).map(|r| r.offset(now)).unwrap_or(0.0)
    }

    pub fn jumped(&self) -> bool {
        self.jumped
    }

    pub fn is_animating(&self) -> bool {
        !self.rows.is_empty() || !self.page.is_settled()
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
            tops,
            motion,
            silence,
            viewport,
            unit_px,
            manual,
            direct,
        } = input;
        let (mode, speed) = (motion.mode, motion.rate());
        for row in self.rows.values_mut() {
            row.advance(now, dt);
        }
        self.rows.retain(|_, r| !r.done(now));
        self.jumped = !self.initialized || (desired - self.base).abs() > viewport * 1.5;
        let target_changed = self.last_target.replace(target) != Some(target);
        if !self.initialized {
            self.initialized = true;
            self.land(desired);
            return;
        }
        if self.jumped {
            self.rows.clear();
            self.land(desired);
            return;
        }
        let page = match mode {
            _ if manual => Some((MANUAL_FREQ, 1.0)),
            ScrollMode {
                motion: Motion::Spring { frequency, damping },
                stagger: Stagger::Together,
            } => Some((frequency * speed, damping)),
            _ => None,
        };
        if let Some((frequency, damping)) = page {
            (self.page.frequency, self.page.damping) = (frequency, damping);
            if manual && direct {
                self.page.position += desired - self.page.goal;
            }
            self.page.set_goal(desired);
            if manual {
                self.page.step(dt);
            } else {
                step_without_bouncing(&mut self.page, dt);
            }
            self.base = self.page.position;
            return;
        }
        let shift = desired - self.base;
        if shift.abs() >= 1e-6 {
            self.move_rows(tops, shift, viewport, |rows, item| {
                let previous = rows.get(&item);
                let current = previous.map_or(0.0, |r| r.offset(now));
                let delay = if target_changed { mode.stagger.delay(item.saturating_sub(target)) / speed } else { 0.0 };
                if let Motion::Spring { frequency, damping } = mode.motion {
                    return Row::sprung(previous, now, shift, delay, (frequency * speed, damping));
                }
                let from = shift + current;
                Row::Timed {
                    from,
                    start: now + delay,
                    duration: motion.duration(from * unit_px, silence),
                    motion,
                }
            });
        }
        self.land(desired);
    }

    fn move_rows(&mut self, tops: &[f64], shift: f64, viewport: f64, next: impl Fn(&HashMap<usize, Row>, usize) -> Row) {
        let desired = self.base + shift;
        let lo = tops.partition_point(|&y| y < self.base.min(desired) - viewport);
        let hi = tops.partition_point(|&y| y < self.base.max(desired) + viewport * 2.0);
        for item in lo..hi {
            let row = next(&self.rows, item);
            self.rows.insert(item, row);
        }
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
