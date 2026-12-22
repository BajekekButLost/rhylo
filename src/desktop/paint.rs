use cosmic_text::Align;

use super::icons::{self, Icon};
use super::logo;
use super::renderer::{GlyphInst, Layer, Quad};
pub use super::text::Run;
use super::text::{Shaped, Style, Text};
pub use cosmic_text::Align as TextAlign;
use crate::anim::Rgb;

pub type Color = [f32; 4];

pub const NO_CLIP: [f32; 4] = [-1.0e9, -1.0e9, 1.0e9, 1.0e9];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cover {
    Picture(u32),
    Video(u32, f32),
}

const CROP_BIAS: f32 = 0.35;

fn fit(relative: f32) -> (f32, f32) {
    if relative > 1.0 { (1.0, 1.0 / relative) } else { (relative, 1.0) }
}

pub fn rgba(c: Rgb, a: f32) -> Color {
    [c.r, c.g, c.b, a]
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

pub fn mix_color(a: Color, b: Color, t: f32) -> Color {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, (self.w - d * 2.0).max(0.0), (self.h - d * 2.0).max(0.0))
    }

    pub fn centered(&self, w: f32, h: f32) -> Rect {
        Rect::new(self.x + (self.w - w) / 2.0, self.y + (self.h - h) / 2.0, w, h)
    }

    pub fn scale_about_center(&self, s: f32) -> Rect {
        let (w, h) = (self.w * s, self.h * s);
        Rect::new(self.x + (self.w - w) / 2.0, self.y + (self.h - h) / 2.0, w, h)
    }

    pub fn lerp(&self, o: &Rect, t: f32) -> Rect {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Rect::new(m(self.x, o.x), m(self.y, o.y), m(self.w, o.w), m(self.h, o.h))
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }

    pub fn clip(&self) -> [f32; 4] {
        [self.x, self.y, self.right(), self.bottom()]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub fill: Color,
    pub radius: f32,
    pub border: f32,
    pub stroke: Color,
    pub shadow: f32,
    pub shadow_alpha: f32,
    pub glass: f32,
    pub rim: f32,
    pub sheen: f32,
    pub cap: f32,
    pub inset: f32,
}

impl Panel {
    pub fn flat(fill: Color, radius: f32) -> Self {
        Self {
            fill,
            radius,
            border: 0.0,
            stroke: [0.0; 4],
            shadow: 0.0,
            shadow_alpha: 0.0,
            glass: 0.0,
            rim: 0.0,
            sheen: 0.0,
            cap: 0.0,
            inset: 0.0,
        }
    }

    pub fn faded(self, k: f32) -> Self {
        Self {
            stroke: with_alpha(self.stroke, k),
            shadow_alpha: self.shadow_alpha * k,
            glass: self.glass * k,
            sheen: self.sheen * k,
            fill: if self.glass > 0.0 { self.fill } else { with_alpha(self.fill, k) },
            ..self
        }
    }
}

pub struct Pen<'a> {
    pub text: &'a mut Text,
    pub layer: &'a mut Layer,
    pub clip: [f32; 4],
    pub edge: [f32; 2],
    pub family: &'a str,
    pub scale: f32,
}

impl Pen<'_> {
    pub fn chunk(&mut self) {
        self.layer.chunk();
    }

    pub fn panel(&mut self, r: Rect, p: &Panel) {
        self.layer.quads.push(Quad {
            rect: [r.x, r.y, r.w, r.h],
            shape: [p.radius, p.border, p.shadow, p.glass],
            fill: p.fill,
            stroke: p.stroke,
            shade: [0.0, 0.0, p.shadow * 0.3, p.shadow_alpha],
            clip: self.clip,
            extra: [0.0; 4],
            mat: [p.rim, p.sheen, p.cap, p.inset],
            edge: [self.edge[0], self.edge[1], 0.0, 0.0],
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, turn: f32, half_span: f32, color: Color) {
        let e = radius + thickness;
        self.layer.quads.push(Quad {
            rect: [cx - e, cy - e, e * 2.0, e * 2.0],
            shape: [radius, thickness / 2.0, 0.0, 0.0],
            fill: color,
            stroke: [0.0; 4],
            shade: [half_span, 0.0, 0.0, 0.0],
            clip: self.clip,
            extra: [0.0, 0.0, turn, 3.0],
            mat: [0.0; 4],
            edge: [self.edge[0], self.edge[1], 0.0, 0.0],
        });
    }

    pub fn triangle(&mut self, r: Rect, color: Color, radius: f32, left: bool) {
        let r = r.inset(radius);
        self.layer.quads.push(Quad {
            rect: [r.x, r.y, r.w, r.h],
            shape: [radius, 0.0, radius, 0.0],
            fill: color,
            stroke: [0.0; 4],
            shade: [0.0; 4],
            clip: self.clip,
            extra: [0.0, 0.0, 0.0, if left { 2.0 } else { 1.0 }],
            mat: [0.0; 4],
            edge: [self.edge[0], self.edge[1], 0.0, 0.0],
        });
    }

    pub fn fill(&mut self, r: Rect, color: Color, radius: f32) {
        self.panel(r, &Panel::flat(color, radius));
    }

    pub fn picture(&mut self, r: Rect, radius: f32, alpha: f32, shadow: f32, slot: u32) {
        self.layer.quads.push(Quad {
            rect: [r.x, r.y, r.w, r.h],
            shape: [radius, 0.0, shadow, 0.0],
            fill: [0.0; 4],
            stroke: [0.0; 4],
            shade: [0.0, 0.0, shadow * 0.18, 0.24 * alpha],
            clip: self.clip,
            extra: [1.0, alpha, slot.min(1) as f32 * 0.5, 0.0],
            mat: [0.0; 4],
            edge: [self.edge[0], self.edge[1], 0.0, 0.0],
        });
    }

    pub fn floating_picture(&mut self, r: Rect, radius: f32, alpha: f32, slot: u32, lift: f32, float: f32) {
        let m = |a: f32, b: f32| a + (b - a) * float.clamp(0.0, 1.0);
        let flat = 34.0 * self.scale * lift;
        let soft = m(flat, r.w * 0.15 * lift);
        self.layer.quads.push(Quad {
            rect: [r.x, r.y, r.w, r.h],
            shape: [radius, 0.0, soft, 0.0],
            fill: [0.0; 4],
            stroke: [0.0; 4],
            shade: [m(0.0, 1.0), m(0.0, -r.w * 0.045), m(flat * 0.18, r.w * 0.055 * lift), m(0.24, 0.66) * alpha],
            clip: self.clip,
            extra: [1.0, alpha, slot.min(1) as f32 * 0.5, 0.0],
            mat: [0.0; 4],
            edge: [self.edge[0], self.edge[1], 0.0, 0.0],
        });
    }

    pub fn shadow_only(&mut self) {
        if let Some(q) = self.layer.quads.last_mut() {
            q.extra[0] = 0.0;
        }
    }

    pub fn video(&mut self, r: Rect, radius: f32, alpha: f32, tex: u32, aspect: f32) {
        if alpha <= 0.001 {
            return;
        }
        let (cw, ch) = fit(r.w / r.h.max(1.0) / aspect.max(0.01));
        self.layer.quads.push(Quad {
            rect: [r.x, r.y, r.w, r.h],
            shape: [radius, 0.0, 0.0, 0.0],
            fill: [(1.0 - cw) / 2.0, (1.0 - ch) * CROP_BIAS, cw, ch],
            stroke: [0.0; 4],
            shade: [0.0; 4],
            clip: self.clip,
            extra: [1.0, alpha, 2.0 + tex.min(5) as f32, 0.0],
            mat: [0.0; 4],
            edge: [self.edge[0], self.edge[1], 0.0, 0.0],
        });
    }

    pub fn poster(&mut self, r: Rect, radius: f32, alpha: f32, tile: u32) {
        if alpha <= 0.001 {
            return;
        }
        self.layer.quads.push(Quad {
            rect: [r.x, r.y, r.w, r.h],
            shape: [radius, 0.0, 0.0, 0.0],
            fill: super::posters::uv(tile),
            stroke: [0.0; 4],
            shade: [0.0; 4],
            clip: self.clip,
            extra: [1.0, alpha, 10.0, 0.0],
            mat: [0.0; 4],
            edge: [self.edge[0], self.edge[1], 0.0, 0.0],
        });
    }

    pub fn immersive_picture(&mut self, r: Rect, radius: f32, alpha: f32, cover: Cover, fades: [f32; 4], (vignette, blur): (f32, f32)) {
        if alpha <= 0.001 {
            return;
        }
        let (source, aspect) = match cover {
            Cover::Picture(slot) => (slot.min(1) as f32 * 0.5, 1.0),
            Cover::Video(tex, aspect) => (2.0 + tex.min(3) as f32, aspect.max(0.01)),
        };
        let (cw, ch) = fit(r.w / r.h.max(1.0) / aspect);
        let crop = [(1.0 - cw) / 2.0, (1.0 - ch) * CROP_BIAS, cw, ch];
        self.layer.quads.push(Quad {
            rect: [r.x, r.y, r.w, r.h],
            shape: [radius, 0.0, 0.0, 0.0],
            fill: [0.0; 4],
            stroke: [0.0; 4],
            shade: crop,
            clip: self.clip,
            extra: [1.0, alpha, source, 5.0],
            mat: fades,
            edge: [self.edge[0], self.edge[1], vignette, blur],
        });
    }

    pub fn logo(&mut self, layer: logo::Layer, r: Rect, tint: Option<Rgb>, alpha: f32) {
        if alpha <= 0.001 {
            return;
        }
        let Some(tile) = self.text.picture(layer.id(), r.w.round() as u32, layer.image()) else { return };
        let (color, colored) = match tint {
            Some(c) => (rgba(c, alpha), 0.0),
            None => ([1.0, 1.0, 1.0, alpha], 1.0),
        };
        self.layer.glyphs.push(GlyphInst {
            rect: [r.x.round(), r.y.round(), tile.width, tile.height],
            uv: tile.uv,
            lit: color,
            dim: color,
            params: [1.0e6, 1.0, 0.0, 0.0],
            clip: self.clip,
            flags: [colored, self.edge[0], self.edge[1], 0.0],
        });
    }

    pub fn live_image(&mut self, key: u64, seq: u64, size: (u32, u32), rgba: &[u8], r: Rect, alpha: f32) {
        let Some(tile) = self.text.atlas.live(key, seq, size, rgba) else { return };
        if alpha <= 0.001 {
            return;
        }
        self.layer.glyphs.push(GlyphInst {
            rect: [r.x.round(), r.y.round(), r.w.round(), r.h.round()],
            uv: tile.uv,
            lit: [1.0, 1.0, 1.0, alpha],
            dim: [1.0, 1.0, 1.0, alpha],
            params: [1.0e6, 1.0, 0.0, 0.0],
            clip: self.clip,
            flags: [1.0, self.edge[0], self.edge[1], 0.0],
        });
    }

    pub fn shape(&mut self, s: &str, size: f32, weight: u16, wrap: Option<f32>, align: Align) -> Shaped {
        let mut style = Style::new(size * self.scale, weight, self.family).align(align);
        if let Some(w) = wrap {
            style = style.wrap(w);
        }
        self.text.shape(s, &style)
    }

    pub fn measure(&mut self, s: &str, size: f32, weight: u16) -> f32 {
        self.shape(s, size, weight, None, Align::Left).width
    }

    pub fn fit(&mut self, s: &str, size: f32, weight: u16, max: f32) -> String {
        if self.measure(s, size, weight) <= max {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let candidate: String = chars[..mid].iter().collect::<String>().trim_end().to_string() + "…";
            if self.measure(&candidate, size, weight) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
    }

    pub fn clamp_lines(&mut self, s: &str, size: f32, weight: u16, width: f32, max_lines: usize) -> Shaped {
        let full = self.shape(s, size, weight, Some(width), Align::Left);
        if full.lines <= max_lines {
            return full;
        }
        let chars: Vec<char> = s.chars().collect();
        let cut = |n: usize| chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.shape(&cut(mid), size, weight, Some(width), Align::Left).lines <= max_lines {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        self.shape(&cut(lo), size, weight, Some(width), Align::Left)
    }

    pub fn rich(&mut self, runs: &[Run], size: f32, weight: u16, wrap: f32) -> Shaped {
        let style = Style::new(size * self.scale, weight, self.family).wrap(wrap);
        self.text.shape_runs(runs, &style)
    }

    pub fn shaped(&mut self, shaped: &Shaped, x: f32, y: f32, color: Color) {
        self.shaped_runs(shaped, x, y, &[color]);
    }

    pub fn shaped_runs(&mut self, shaped: &Shaped, x: f32, y: f32, colors: &[Color]) {
        for g in &shaped.glyphs {
            let color = colors.get(g.run).or(colors.first()).copied().unwrap_or([0.0; 4]);
            let (key, px, py) = g.place(x, y);
            let Some(tile) = self.text.tile(key, false) else { continue };
            let gx = px + tile.left;
            let gy = py - tile.top;
            self.layer.glyphs.push(GlyphInst {
                rect: [gx, gy, tile.width, tile.height],
                uv: tile.uv,
                lit: color,
                dim: color,
                params: [1.0e6, 1.0, 0.0, 0.0],
                clip: self.clip,
                flags: [if tile.color { 1.0 } else { 0.0 }, self.edge[0], self.edge[1], 0.0],
            });
        }
    }

    pub fn label(&mut self, s: &str, x: f32, y: f32, size: f32, weight: u16, color: Color) -> f32 {
        let shaped = self.shape(s, size, weight, None, Align::Left);
        self.shaped(&shaped, x, y, color);
        shaped.width
    }

    pub fn label_mid(&mut self, s: &str, x: f32, cy: f32, size: f32, weight: u16, color: Color) -> f32 {
        let shaped = self.shape(s, size, weight, None, Align::Left);
        self.shaped(&shaped, x, shaped.top_for_middle(cy), color);
        shaped.width
    }

    pub fn label_mid_right(&mut self, s: &str, right: f32, cy: f32, size: f32, weight: u16, color: Color) -> f32 {
        let shaped = self.shape(s, size, weight, None, Align::Left);
        self.shaped(&shaped, right - shaped.width, shaped.top_for_middle(cy), color);
        shaped.width
    }

    pub fn label_mid_center(&mut self, s: &str, cx: f32, cy: f32, size: f32, weight: u16, color: Color) -> f32 {
        let shaped = self.shape(s, size, weight, None, Align::Left);
        self.shaped(&shaped, cx - shaped.width / 2.0, shaped.top_for_middle(cy), color);
        shaped.width
    }

    pub fn middle_of(&mut self, top: f32, size: f32, weight: u16) -> f32 {
        let shaped = self.shape("0", size, weight, None, Align::Left);
        top - shaped.top_for_middle(0.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn figures(&mut self, s: &str, anchor: f32, cy: f32, size: f32, weight: u16, color: Color, right: bool) -> f32 {
        let slot = "0123456789".chars().map(|d| self.measure(&d.to_string(), size, weight)).fold(0.0f32, f32::max);
        let widths: Vec<f32> = s.chars().map(|c| if c.is_ascii_digit() { slot } else { self.measure(&c.to_string(), size, weight) }).collect();
        let total: f32 = widths.iter().sum();
        let mut x = if right { anchor - total } else { anchor };
        for (c, w) in s.chars().zip(widths) {
            self.label_mid_center(&c.to_string(), x + w / 2.0, cy, size, weight, color);
            x += w;
        }
        total
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fitted_mid(&mut self, s: &str, x: f32, cy: f32, max: f32, size: f32, weight: u16, color: Color) -> f32 {
        let s = self.fit(s, size, weight, max);
        self.label_mid(&s, x, cy, size, weight, color)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fitted(&mut self, s: &str, x: f32, y: f32, max: f32, size: f32, weight: u16, color: Color) -> f32 {
        let s = self.fit(s, size, weight, max);
        self.label(&s, x, y, size, weight, color)
    }

    pub fn icon(&mut self, icon: Icon, cx: f32, cy: f32, size: f32, color: Color) {
        let style = Style::new(size * self.scale, 400, icons::FAMILY);
        let shaped = self.text.shape(&icon.text(), &style);
        let Some(g) = shaped.glyphs.first().copied() else { return };
        let Some(tile) = self.text.tile(g.key, false) else { return };
        let gx = (cx - tile.width / 2.0).round();
        let gy = (cy - tile.height / 2.0).round();
        self.layer.glyphs.push(GlyphInst {
            rect: [gx, gy, tile.width, tile.height],
            uv: tile.uv,
            lit: color,
            dim: color,
            params: [1.0e6, 1.0, 0.0, 0.0],
            clip: self.clip,
            flags: [0.0, self.edge[0], self.edge[1], 0.0],
        });
    }

    pub fn paragraph(&mut self, s: &str, r: Rect, size: f32, weight: u16, color: Color, align: Align) -> f32 {
        let shaped = self.shape(s, size, weight, Some(r.w), align);
        self.shaped(&shaped, r.x, r.y, color);
        shaped.height
    }
}
