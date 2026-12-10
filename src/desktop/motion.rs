use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub const HOVER_IN: f32 = 0.15;
pub const HOVER_OUT: f32 = 0.12;
pub const PRESS_IN: f32 = 0.09;
pub const PRESS_OUT: f32 = 0.16;
pub const SLIDE: f32 = 0.2;
pub const OPEN: f32 = 0.26;
pub const CLOSE: f32 = 0.17;
const PRESS_SALT: u64 = 0x9e37_79b9_7f4a_7c15;

#[derive(Clone, Copy)]
pub struct Bezier {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

pub const EASE_OUT: Bezier = Bezier::new(0.23, 1.0, 0.32, 1.0);
pub const EASE: Bezier = Bezier::new(0.25, 0.1, 0.25, 1.0);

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

struct Slide {
    from: f32,
    to: f32,
    t: f32,
    seen: u64,
}

#[derive(Default)]
pub struct Motion {
    toggles: HashMap<u64, Toggle>,
    slides: HashMap<u64, Slide>,
    frame: u64,
    dt: f32,
    speed: f32,
    pub busy: bool,
}

impl Motion {
    pub fn begin(&mut self, dt: f64, speed: f32) {
        self.frame += 1;
        self.dt = (dt as f32).clamp(0.0, 0.1);
        self.speed = speed.clamp(0.25, 4.0);
        self.busy = false;
        let frame = self.frame;
        self.toggles.retain(|_, v| v.seen + 2 >= frame);
        self.slides.retain(|_, v| v.seen + 2 >= frame);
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

    pub fn slide(&mut self, key: u64, target: f32, duration: f32) -> f32 {
        let step = self.dt * self.speed;
        let frame = self.frame;
        let item = self.slides.entry(key).or_insert(Slide {
            from: target,
            to: target,
            t: 1.0,
            seen: frame,
        });
        item.seen = frame;
        if (item.to - target).abs() > 0.01 {
            let now = item.from + (item.to - item.from) * EASE_OUT.ease(item.t);
            item.from = now;
            item.to = target;
            item.t = 0.0;
        }
        if item.t < 1.0 {
            item.t = (item.t + step / duration.max(0.001)).min(1.0);
            self.busy |= item.t < 1.0;
        }
        item.from + (item.to - item.from) * EASE_OUT.ease(item.t)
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
    fn slides_retarget_from_where_they_are() {
        let mut m = Motion::default();
        let k = key("sel", 0);
        m.begin(1.0 / 60.0, 1.0);
        assert_eq!(m.slide(k, 10.0, SLIDE), 10.0);
        m.begin(1.0 / 60.0, 1.0);
        let mid = m.slide(k, 50.0, SLIDE);
        assert!(mid > 10.0 && mid < 50.0);
        m.begin(1.0 / 60.0, 1.0);
        let back = m.slide(k, 0.0, SLIDE);
        assert!(back < mid + 20.0);
        for _ in 0..30 {
            m.begin(1.0 / 60.0, 1.0);
            m.slide(k, 0.0, SLIDE);
        }
        assert_eq!(m.slide(k, 0.0, SLIDE), 0.0);
    }
}
