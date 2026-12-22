use std::time::{Duration, Instant};

use winit::window::CursorIcon;

use super::options::Input;
use super::shared::Core;
use crate::config::ClickSeek;
use crate::desktop::paint::Rect;
use crate::desktop::ui::Hit;
use crate::desktop::{input, lyrics};
use crate::ui::keys::Action;

const POINTER_IDLE: Duration = Duration::from_millis(2600);
const PIXELS_PER_STEP: f64 = 20.0;

fn along(bar: Rect, x: f32) -> f64 {
    ((x - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0) as f64
}

fn logical(r: &Rect, scale: f32) -> [i32; 4] {
    let (x, y) = ((r.x / scale).floor(), (r.y / scale).floor());
    let (right, bottom) = ((r.right() / scale).ceil(), (r.bottom() / scale).ceil());
    [x as i32, y as i32, (right - x) as i32, (bottom - y) as i32]
}

impl Core {
    pub fn touchable(&self, size: (u32, u32), scale: f32) -> Vec<[i32; 4]> {
        let whole = Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32);
        let clip = self.geo.clip.or(self.opts.clip).map_or(Some(whole), |[x, y, w, h]| Rect::new(x, y, w, h).intersect(&whole));
        let Some(clip) = clip.filter(|_| self.view.wanted(&self.app, &self.opts, &self.geo)) else { return Vec::new() };
        match self.opts.interactive {
            Input::Off => Vec::new(),
            Input::All => vec![logical(&clip, 1.0)],
            Input::Parts => {
                let seek = self.app.cfg.scroll.click_seek != ClickSeek::Off;
                let mut rects: Vec<[i32; 4]> = self
                    .view
                    .ui
                    .hits
                    .iter()
                    .filter(|(_, hit)| seek || !matches!(hit, Hit::Lyric(_)))
                    .filter_map(|(r, _)| Rect::new(r.x / scale, r.y / scale, r.w / scale, r.h / scale).intersect(&clip))
                    .map(|r| logical(&r, 1.0))
                    .collect();
                rects.dedup();
                rects
            }
        }
    }

    pub fn pointer_moved(&mut self, at: (f32, f32), now: Instant) {
        self.view.cursor = Some(at);
        self.pointer_at = Some(now);
        let ui = &mut self.view.ui;
        if let (Some(_), Some(bar)) = (ui.scrub, ui.bar) {
            ui.scrub = Some(along(bar, at.0));
        }
        if let (Some(_), Some(bar)) = (ui.volume_drag, ui.volume_bar) {
            self.slide_volume(along(bar, at.0));
        }
        self.app.dirty = true;
    }

    pub fn pointer_left(&mut self) {
        self.view.cursor = None;
        self.view.ui.pressed = None;
        self.pointer_at = None;
        self.app.dirty = true;
    }

    pub fn pointer_idle(&self, now: Instant) -> bool {
        self.opts.full
            && self.opts.interactive == Input::All
            && self.app.cfg.desktop.hide_cursor
            && self.pointer_at.is_some_and(|at| now.saturating_duration_since(at) > POINTER_IDLE)
    }

    pub fn rest_pointer(&mut self) {
        self.view.cursor = None;
        self.app.dirty = true;
    }

    pub fn pointer_icon(&self) -> CursorIcon {
        let Some((x, y)) = self.view.cursor else { return CursorIcon::Default };
        self.view.ui.cursor_icon(x, y, self.app.cfg.scroll.click_seek != ClickSeek::Off)
    }

    fn slide_volume(&mut self, level: f64) {
        self.view.ui.volume_drag = Some(level);
        self.app.drag_volume(level);
    }

    pub fn pointer_pressed(&mut self) {
        if self.opts.interactive == Input::Off {
            return;
        }
        let Some((x, y)) = self.view.cursor else { return };
        self.view.ui.pressed = Some((x, y));
        self.app.dirty = true;
        match self.view.ui.hit_at(x, y) {
            Some(Hit::Action(a)) if matches!(a, Action::PlayPause | Action::Previous | Action::Next | Action::Shuffle | Action::Repeat | Action::Mute) => self.app.on_action(a),
            Some(Hit::Seek) if self.app.can_control() => self.view.ui.scrub = self.view.ui.bar.map(|bar| along(bar, x)),
            Some(Hit::Seek) => self.app.seek_fraction(0.0),
            Some(Hit::Volume) => {
                if let Some(level) = self.view.ui.volume_bar.map(|bar| along(bar, x)) {
                    if self.app.can_control() {
                        self.slide_volume(level);
                    } else {
                        self.app.set_volume(level, false);
                    }
                }
            }
            Some(Hit::Lyric(time)) if self.app.cfg.scroll.click_seek != ClickSeek::Off => self.app.seek_lyric(time),
            Some(Hit::Link(url)) => input::open_url(&url),
            _ => {}
        }
    }

    pub fn pointer_released(&mut self) {
        self.view.ui.pressed = None;
        self.app.dirty = true;
        if let Some(f) = self.view.ui.scrub.take() {
            self.app.seek_fraction(f);
        }
        if let Some(level) = self.view.ui.volume_drag.take() {
            self.app.set_volume(level, false);
        }
    }

    pub fn pointer_scrolled(&mut self, steps: i32, pixels: f64, scale: f32) {
        let Some((x, y)) = self.view.cursor.filter(|_| self.opts.interactive != Input::Off) else { return };
        self.app.dirty = true;
        if matches!(self.view.ui.hit_at(x, y), Some(Hit::Volume | Hit::Action(Action::Mute))) {
            let by = if steps != 0 { steps as f64 } else { pixels / PIXELS_PER_STEP };
            self.app.nudge_volume(-by, false);
        } else if steps != 0 {
            self.app.scroll_by(steps as f64 * 3.0);
        } else {
            let row = lyrics::row_height(&self.app.cfg, scale) as f64;
            self.app.drag_by(pixels * scale as f64 / row);
        }
    }
}
