use std::collections::HashMap;

use super::paint::{Pen, Rect};
use super::ui::Ink;

pub const LINE: f32 = 52.0;
const RATE: f32 = 16.0;

#[derive(Default)]
struct Track {
    goal: f32,
    pos: f32,
    max: f32,
    seen: u64,
    moved: f32,
    glow: f32,
}

#[derive(Default)]
pub struct Scrolls {
    tracks: HashMap<u64, Track>,
    areas: Vec<(Rect, u64)>,
    frame: u64,
    dt: f32,
    pub busy: bool,
}

impl Scrolls {
    pub fn begin(&mut self, dt: f64) {
        self.frame += 1;
        self.dt = (dt as f32).clamp(0.0, 0.1);
        self.busy = false;
        self.areas.clear();
        let frame = self.frame;
        self.tracks.retain(|_, t| t.seen + 2 >= frame);
    }

    fn track(&mut self, key: u64) -> &mut Track {
        let frame = self.frame;
        let t = self.tracks.entry(key).or_default();
        t.seen = frame;
        t
    }

    pub fn view(&mut self, key: u64, view: Rect, content: f32) -> f32 {
        self.extent(key, view.h, content);
        self.offset(key, view)
    }

    pub fn extent(&mut self, key: u64, view_h: f32, content: f32) {
        let t = self.track(key);
        t.max = (content - view_h).max(0.0);
        t.goal = t.goal.clamp(0.0, t.max);
    }

    pub fn offset(&mut self, key: u64, view: Rect) -> f32 {
        self.areas.push((view, key));
        let dt = self.dt;
        let t = self.track(key);
        let k = 1.0 - (-dt * RATE).exp();
        t.pos += (t.goal - t.pos) * k;
        let settled = (t.goal - t.pos).abs() < 0.3;
        if settled {
            t.pos = t.goal;
        }
        t.moved = (t.moved - dt).max(0.0);
        let active = if !settled || t.moved > 0.0 { 1.0 } else { 0.0 };
        let rate = if active > t.glow { 18.0 } else { 4.0 };
        t.glow += (active - t.glow) * (1.0 - (-dt * rate).exp());
        if (t.glow - active).abs() < 0.01 {
            t.glow = active;
        }
        let busy = !settled || t.moved > 0.0 || t.glow != active;
        let pos = t.pos.max(0.0);
        self.busy |= busy;
        pos
    }

    pub fn edges(&self, key: u64, fade: f32) -> [f32; 2] {
        let Some(t) = self.tracks.get(&key) else { return [0.0; 2] };
        if t.max <= 0.5 {
            return [0.0; 2];
        }
        let pos = t.pos.clamp(0.0, t.max);
        [pos.min(fade), (t.max - pos).min(fade)]
    }

    pub fn reveal(&mut self, key: u64, top: f32, bottom: f32, view_h: f32) {
        let t = self.track(key);
        if top < t.goal {
            t.goal = top;
        }
        if bottom > t.goal + view_h {
            t.goal = bottom - view_h;
        }
        t.goal = t.goal.clamp(0.0, t.max);
    }

    pub fn wheel(&mut self, x: f32, y: f32, dy: f32, smooth: bool) -> Option<bool> {
        let mut inside = false;
        for (r, key) in self.areas.iter().rev() {
            if !r.contains(x, y) {
                continue;
            }
            inside = true;
            let Some(t) = self.tracks.get_mut(key) else { continue };
            if t.max <= 0.0 {
                continue;
            }
            let goal = (t.goal + dy).clamp(0.0, t.max);
            if smooth {
                t.goal = goal;
            } else {
                t.pos += goal - t.goal;
                t.goal = goal;
            }
            t.moved = 0.8;
            return Some(true);
        }
        inside.then_some(false)
    }

    pub fn indicator(&self, pen: &mut Pen, key: u64, view: Rect, x: f32, ink: &Ink, fade: f32) {
        let Some(t) = self.tracks.get(&key) else { return };
        if t.max <= 0.5 {
            return;
        }
        let s = pen.scale;
        let content = t.max + view.h;
        let track_h = view.h - 8.0 * s;
        let thumb = (track_h * view.h / content).max(28.0 * s).min(track_h);
        let at = (t.pos / t.max).clamp(0.0, 1.0) * (track_h - thumb);
        let alpha = 0.14 + 0.26 * t.glow;
        let w = (3.0 + 1.0 * t.glow) * s;
        pen.fill(Rect::new(x + 3.0 * s - w, view.y + 4.0 * s + at, w, thumb), ink.t(alpha * fade), w / 2.0);
    }
}
