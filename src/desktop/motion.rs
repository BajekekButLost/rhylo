use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::anim::{Spring, physical};

pub const HOVER_IN: f32 = 0.12;
pub const HOVER_OUT: f32 = 0.16;
pub const PRESS_IN: f32 = 0.06;
pub const PRESS_OUT: f32 = 0.18;
pub const FADE: f32 = 0.18;
pub const POP_IN: f32 = 0.15;
pub const POP_OUT: f32 = 0.1;
pub const OPEN: f32 = 0.22;
pub const CLOSE: f32 = 0.15;
pub const MORPH_IN: f32 = 0.46;
pub const MORPH_OUT: f32 = 0.34;
pub const POPOVER_IN: f32 = 0.38;
pub const POPOVER_OUT: f32 = 0.24;
pub const TINT_IN: f32 = 0.32;
pub const TINT_OUT: f32 = 0.42;
const GLIDE_HZ: f64 = 4.5;
const GLIDE_REST: f64 = 0.05;
const PRESS_SALT: u64 = 0x9e37_79b9_7f4a_7c15;
const SPRING_SALT: u64 = 0x5851_f42d_4c95_7f2d;
const SPRING_REST: f64 = 0.0005;

#[derive(Clone, Copy)]
pub struct Bezier {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

pub const EASE_OUT: Bezier = Bezier::new(0.23, 1.0, 0.32, 1.0);
pub const EASE: Bezier = Bezier::new(0.25, 0.1, 0.25, 1.0);
pub const MORPH: Bezier = Bezier::new(0.4, 0.0, 0.2, 1.0);
pub const SNAP: Bezier = Bezier::new(0.32, 0.72, 0.0, 1.0);

impl Bezier {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    fn axis(a: f32, b: f32, t: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    }

    fn slope(a: f32, b: f32, t: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b)
    }

    pub fn ease(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.0 || x >= 1.0 {
            return x;
        }
        let mut t = x;
        for _ in 0..8 {
            let d = Self::axis(self.x1, self.x2, t) - x;
            if d.abs() < 1e-5 {
                break;
            }
            let s = Self::slope(self.x1, self.x2, t);
            if s.abs() < 1e-6 {
                break;
            }
            t = (t - d / s).clamp(0.0, 1.0);
        }
        Self::axis(self.y1, self.y2, t)
    }
}

pub fn pace(speed: f32) -> f32 {
    speed.clamp(0.25, 4.0)
}

pub fn key(tag: &str, index: usize) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tag.hash(&mut h);
    index.hash(&mut h);
    h.finish()
}

struct Toggle {
    on: bool,
    from: f32,
    value: f32,
    t: f32,
    seen: u64,
}

struct Glide {
    spring: Spring,
    seen: u64,
}

struct Change {
    token: i64,
    t: f32,
    dir: f32,
    seen: u64,
}

#[derive(Default)]
pub struct Motion {
    toggles: HashMap<u64, Toggle>,
    glides: HashMap<u64, Glide>,
    changes: HashMap<u64, Change>,
    frame: u64,
    dt: f32,
    speed: f32,
    pub busy: bool,
}

impl Motion {
    pub fn begin(&mut self, dt: f64, speed: f32) {
        self.leap(dt.clamp(0.0, 0.1), speed);
    }

    pub fn leap(&mut self, dt: f64, speed: f32) {
        self.frame += 1;
        self.dt = dt as f32;
        self.speed = pace(speed);
        self.busy = false;
        let frame = self.frame;
        self.toggles.retain(|_, v| v.seen + 2 >= frame);
        self.glides.retain(|_, v| v.seen + 2 >= frame);
        self.changes.retain(|_, v| v.seen + 2 >= frame);
    }

    pub fn enter(&mut self, key: u64, token: i64, duration: f32) -> (f32, f32) {
        let step = self.dt * self.speed;
        let frame = self.frame;
        let item = self.changes.entry(key).or_insert(Change { token, t: 1.0, dir: 0.0, seen: frame });
        item.seen = frame;
        if item.token != token {
            item.dir = token.cmp(&item.token) as i32 as f32;
            item.token = token;
            item.t = 0.0;
        }
        if item.t < 1.0 {
            item.t = (item.t + step / duration.max(0.001)).min(1.0);
            self.busy |= item.t < 1.0;
        }
        (EASE_OUT.ease(item.t), item.dir)
    }

    pub fn toward(&mut self, key: u64, on: bool, enter: f32, exit: f32, curve: Bezier) -> f32 {
        self.tween(key, on, false, (enter, exit), curve)
    }

    pub fn latch(&mut self, key: u64, on: bool, enter: f32, exit: f32, curve: Bezier) -> f32 {
        self.tween(key, on, on, (enter, exit), curve)
    }

    fn tween(&mut self, key: u64, on: bool, start: bool, (enter, exit): (f32, f32), curve: Bezier) -> f32 {
        let step = self.dt * self.speed;
        let frame = self.frame;
        let first = if start { 1.0 } else { 0.0 };
        let item = self.toggles.entry(key).or_insert(Toggle {
            on: start,
            from: first,
            value: first,
            t: 1.0,
            seen: frame,
        });
        item.seen = frame;
        let goal = if on { 1.0 } else { 0.0 };
        if item.on != on {
            item.on = on;
            item.from = item.value;
            item.t = 0.0;
        }
        if item.t < 1.0 {
            let dur = if on { enter } else { exit } * (goal - item.from).abs().max(0.3);
            item.t = (item.t + step / dur.max(0.001)).min(1.0);
            item.value = item.from + (goal - item.from) * curve.ease(item.t);
            self.busy |= item.t < 1.0;
        }
        item.value
    }

    pub fn hover(&mut self, key: u64, on: bool) -> f32 {
        self.toward(key, on, HOVER_IN, HOVER_OUT, EASE)
    }

    pub fn press(&mut self, key: u64, on: bool) -> f32 {
        self.toward(key ^ PRESS_SALT, on, PRESS_IN, PRESS_OUT, EASE_OUT)
    }

    pub fn spring(&mut self, key: u64, on: bool, rise: (f64, f64, f64), fall: (f64, f64, f64)) -> f32 {
        let step = (self.dt * self.speed) as f64;
        let frame = self.frame;
        let (freq, damping) = physical(if on { rise } else { fall });
        let item = self.glides.entry(key ^ SPRING_SALT).or_insert(Glide {
            spring: Spring::new(0.0, freq, damping),
            seen: frame,
        });
        item.seen = frame;
        let s = &mut item.spring;
        s.frequency = freq;
        s.damping = damping;
        s.set_goal(if on { 1.0 } else { 0.0 });
        if s.position != s.goal || s.velocity != 0.0 {
            s.step(step);
            if (s.position - s.goal).abs() < SPRING_REST && s.velocity.abs() < SPRING_REST * 20.0 {
                s.snap(s.goal);
            } else {
                self.busy = true;
            }
        }
        s.position as f32
    }

    pub fn glide(&mut self, key: u64, target: f32, snap: bool) -> f32 {
        let step = (self.dt * self.speed) as f64;
        let frame = self.frame;
        let item = self.glides.entry(key).or_insert(Glide {
            spring: Spring::new(target as f64, GLIDE_HZ, 1.0),
            seen: frame,
        });
        item.seen = frame;
        let s = &mut item.spring;
        if snap {
            s.snap(target as f64);
            return target;
        }
        s.set_goal(target as f64);
        if s.position != s.goal || s.velocity != 0.0 {
            s.step(step);
            if (s.position - s.goal).abs() < GLIDE_REST && s.velocity.abs() < GLIDE_REST * 20.0 {
                s.snap(s.goal);
            } else {
                self.busy = true;
            }
        }
        s.position as f32
    }

    pub fn sequence<const N: usize>(&mut self, seq: &mut Sequence<N>) {
        if seq.t >= seq.total() {
            return;
        }
        seq.t = (seq.t + self.dt * self.speed).min(seq.total());
        seq.settle();
        self.busy |= seq.t < seq.total();
    }
}

pub const SEQUENCE_EXIT: f32 = 0.26;
pub const SEQUENCE_MOVE: f32 = MORPH_IN;
pub const SEQUENCE_ENTER: f32 = 0.42;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Presence,
    Position,
}

pub struct Sequence<const N: usize> {
    from: [f32; N],
    goal: [f32; N],
    value: [f32; N],
    kind: [Track; N],
    plan: [f32; 3],
    durations: [f32; 3],
    t: f32,
}

impl<const N: usize> Sequence<N> {
    pub fn new(start: [f32; N], kind: [Track; N]) -> Self {
        Self {
            from: start,
            goal: start,
            value: start,
            kind,
            plan: [0.0; 3],
            durations: [SEQUENCE_EXIT, SEQUENCE_MOVE, SEQUENCE_ENTER],
            t: 0.0,
        }
    }

    pub fn paced(mut self, durations: [f32; 3]) -> Self {
        self.durations = durations;
        self
    }

    fn phase(&self, i: usize) -> usize {
        match self.kind[i] {
            Track::Position => 1,
            Track::Presence if self.goal[i] < self.from[i] => 0,
            Track::Presence => 2,
        }
    }

    fn total(&self) -> f32 {
        self.plan.iter().sum()
    }

    pub fn aim(&mut self, goal: [f32; N]) {
        if self.goal.iter().zip(goal.iter()).all(|(a, b)| (a - b).abs() < 1e-4) {
            return;
        }
        self.from = self.value;
        self.goal = goal;
        self.t = 0.0;
        let mut plan = [0.0; 3];
        for i in 0..N {
            let span = (self.goal[i] - self.from[i]).abs();
            if span > 1e-4 {
                let p = self.phase(i);
                plan[p] = self.durations[p];
            }
        }
        self.plan = plan;
        self.settle();
    }

    pub fn snap(&mut self, goal: [f32; N]) {
        self.from = goal;
        self.goal = goal;
        self.value = goal;
        self.plan = [0.0; 3];
        self.t = 0.0;
    }

    fn settle(&mut self) {
        let starts = [0.0, self.plan[0], self.plan[0] + self.plan[1]];
        for i in 0..N {
            let p = self.phase(i);
            let dur = self.plan[p];
            let local = if dur <= 0.0 { 1.0 } else { ((self.t - starts[p]) / dur).clamp(0.0, 1.0) };
            let curve = if p == 1 { MORPH } else { EASE_OUT };
            self.value[i] = self.from[i] + (self.goal[i] - self.from[i]) * curve.ease(local);
        }
    }

    pub fn get(&self, i: usize) -> f32 {
        self.value[i]
    }

    pub fn goal(&self, i: usize) -> f32 {
        self.goal[i]
    }

    pub fn from(&self, i: usize) -> f32 {
        self.from[i]
    }

    pub fn goals(&self) -> [f32; N] {
        self.goal
    }

    pub fn jump(&mut self, i: usize, v: f32) {
        self.from[i] = v;
        self.goal[i] = v;
        self.value[i] = v;
    }

    pub fn moving(&self) -> bool {
        self.t < self.total()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_fast_and_ends_at_one() {
        assert_eq!(EASE_OUT.ease(0.0), 0.0);
        assert_eq!(EASE_OUT.ease(1.0), 1.0);
        assert!(EASE_OUT.ease(0.25) > 0.6);
        assert!(EASE.ease(0.5) > 0.7);
    }

    #[test]
    fn toggles_reach_their_goal_and_reverse() {
        let mut m = Motion::default();
        let k = key("row", 1);
        let mut v = 0.0;
        for _ in 0..30 {
            m.begin(1.0 / 60.0, 1.0);
            v = m.hover(k, true);
        }
        assert_eq!(v, 1.0);
        assert!(!m.busy);
        m.begin(1.0 / 60.0, 1.0);
        assert!(m.hover(k, false) < 1.0);
        assert!(m.busy);
    }

    #[test]
    fn reversing_midway_continues_from_the_current_value() {
        let mut m = Motion::default();
        let k = key("row", 2);
        let mut last = 0.0;
        for _ in 0..4 {
            m.begin(1.0 / 60.0, 1.0);
            last = m.hover(k, true);
        }
        assert!(last > 0.2 && last < 1.0);
        m.begin(1.0 / 60.0, 1.0);
        let back = m.hover(k, false);
        assert!(back < last && back > last - 0.2, "{last} jumped to {back}");
        let mut prev = back;
        for _ in 0..30 {
            m.begin(1.0 / 60.0, 1.0);
            let v = m.hover(k, false);
            assert!(v <= prev);
            prev = v;
        }
        assert_eq!(prev, 0.0);
    }

    #[test]
    fn latches_start_where_they_are_and_animate_changes() {
        let mut m = Motion::default();
        let k = key("switch", 1);
        m.begin(1.0 / 60.0, 1.0);
        assert_eq!(m.latch(k, true, 0.2, 0.2, EASE_OUT), 1.0);
        assert!(!m.busy);
        m.begin(1.0 / 60.0, 1.0);
        let v = m.latch(k, false, 0.2, 0.2, EASE_OUT);
        assert!(v > 0.0 && v < 1.0);
    }

    #[test]
    fn hover_and_press_on_the_same_key_move_independently() {
        let mut m = Motion::default();
        let k = key("button", 3);
        let (mut hot, mut down) = (0.0, 0.0);
        for _ in 0..20 {
            m.begin(1.0 / 60.0, 1.0);
            hot = m.hover(k, true);
            down = m.press(k, false);
        }
        assert_eq!(hot, 1.0);
        assert_eq!(down, 0.0);
    }

    #[test]
    fn glides_retarget_smoothly_and_settle_without_overshoot() {
        let mut m = Motion::default();
        let k = key("sel", 0);
        m.begin(1.0 / 60.0, 1.0);
        assert_eq!(m.glide(k, 10.0, false), 10.0);
        assert!(!m.busy);
        m.begin(1.0 / 60.0, 1.0);
        let mid = m.glide(k, 50.0, false);
        assert!(mid > 10.0 && mid < 50.0);
        m.begin(1.0 / 60.0, 1.0);
        let next = m.glide(k, 0.0, false);
        assert!(next > 0.0 && next < mid + 10.0);
        let mut low = next;
        for _ in 0..40 {
            m.begin(1.0 / 60.0, 1.0);
            low = low.min(m.glide(k, 0.0, false));
        }
        assert!(low >= 0.0);
        assert_eq!(m.glide(k, 0.0, false), 0.0);
        assert!(!m.busy);
        m.begin(1.0 / 60.0, 1.0);
        assert_eq!(m.glide(k, 80.0, true), 80.0);
    }

    #[test]
    fn a_leap_finishes_what_a_long_frame_only_continues() {
        let run = |leap: bool| {
            let mut m = Motion::default();
            let mut seq = Sequence::new([1.0, 0.0], [Track::Presence, Track::Position]);
            m.begin(1.0 / 60.0, 1.0);
            m.toward(1, false, OPEN, CLOSE, EASE_OUT);
            m.glide(2, 0.0, false);
            seq.aim([0.0, 1.0]);
            if leap {
                m.leap(2.0, 1.0);
            } else {
                m.begin(2.0, 1.0);
            }
            m.sequence(&mut seq);
            let end = (m.toward(1, true, OPEN, CLOSE, EASE_OUT), m.glide(2, 50.0, false), seq.get(0), seq.get(1));
            (end, m.busy)
        };
        assert_eq!(run(true), ((1.0, 50.0, 0.0, 1.0), false));
        let (long, busy) = run(false);
        assert!(busy && long.0 < 1.0 && long.1 < 50.0 && long.3 < 1.0);
    }

    #[test]
    fn sequences_leave_then_move_then_arrive() {
        let mut m = Motion::default();
        let mut seq = Sequence::new([1.0, 0.0, 0.0], [Track::Presence, Track::Presence, Track::Position]);
        seq.aim([0.0, 1.0, 1.0]);
        let mut order = Vec::new();
        for _ in 0..200 {
            m.begin(1.0 / 60.0, 1.0);
            m.sequence(&mut seq);
            let (out, arrive, moved) = (seq.get(0), seq.get(1), seq.get(2));
            if moved > 0.0 {
                assert_eq!(out, 0.0);
            }
            if arrive > 0.0 {
                assert_eq!(moved, 1.0);
            }
            order.push((out, arrive, moved));
        }
        assert_eq!(order.last().copied(), Some((0.0, 1.0, 1.0)));
        assert!(!seq.moving());
        let mut slow = Sequence::new([0.0], [Track::Presence]);
        slow.aim([1.0]);
        m.begin(SEQUENCE_ENTER as f64 / 2.0, 0.5);
        m.sequence(&mut slow);
        assert!(slow.get(0) < 0.95);
    }
}
