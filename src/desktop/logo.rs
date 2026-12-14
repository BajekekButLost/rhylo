use std::sync::OnceLock;

use image::RgbaImage;

use super::scenery;
use crate::anim::Rgb;

const LIGHT_PNG: &[u8] = include_bytes!("../../assets/logo/png/light-256.png");
const DARK_PNG: &[u8] = include_bytes!("../../assets/logo/png/dark-256.png");

pub const DARK_BELOW: f32 = 0.40;
pub const LIGHT_ABOVE: f32 = 0.48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Variant {
    #[default]
    Light,
    Dark,
}

impl Variant {
    pub fn pick(self, lightness: Option<f32>) -> Self {
        match lightness {
            None => Variant::Light,
            Some(l) if l < DARK_BELOW => Variant::Dark,
            Some(l) if l > LIGHT_ABOVE => Variant::Light,
            Some(_) => self,
        }
    }

    pub fn image(self) -> &'static RgbaImage {
        static LIGHT: OnceLock<RgbaImage> = OnceLock::new();
        static DARK: OnceLock<RgbaImage> = OnceLock::new();
        let (cell, bytes) = match self {
            Variant::Light => (&LIGHT, LIGHT_PNG),
            Variant::Dark => (&DARK, DARK_PNG),
        };
        cell.get_or_init(|| {
            image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                .map(|i| i.to_rgba8())
                .unwrap_or_else(|_| RgbaImage::new(1, 1))
        })
    }

    pub fn window_icon(self) -> Option<winit::window::Icon> {
        let img = self.image();
        winit::window::Icon::from_rgba(img.as_raw().clone(), img.width(), img.height()).ok()
    }
}

fn linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn lightness(img: &RgbaImage) -> Option<f32> {
    let small = image::imageops::resize(img, 32, 32, image::imageops::FilterType::Triangle);
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for p in small.pixels() {
        let a = p[3] as f32 / 255.0;
        if a <= 0.0 {
            continue;
        }
        let y = 0.2126 * linear(p[0]) + 0.7152 * linear(p[1]) + 0.0722 * linear(p[2]);
        let l = if y > 216.0 / 24389.0 { 1.16 * y.cbrt() - 0.16 } else { y * 24389.0 / 2700.0 };
        sum += l * a;
        weight += a;
    }
    (weight > 0.0).then(|| (sum / weight).clamp(0.0, 1.0))
}

const fn hex(v: u32) -> Rgb {
    Rgb::new(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0)
}

const LIGHT_BASE: Rgb = hex(0x17131F);
const DARK_BASE: Rgb = hex(0x141119);
const SHADE: Rgb = hex(0x0E0C14);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    pub blobs: [Rgb; 4],
    pub accent: Rgb,
}

impl Tint {
    pub const BRAND: Tint = Tint {
        blobs: [hex(0xF77385), hex(0x8B5CF6), hex(0xFFB877), hex(0xE0508C)],
        accent: hex(0xF77385),
    };

    pub fn from_palette(colors: &[(Rgb, f32); 6]) -> Tint {
        let score = |(c, w): &(Rgb, f32)| {
            let (_, _, l) = c.to_hsl();
            let chroma = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
            w.max(0.0).sqrt() * (0.04 + chroma) * (1.0 - (l - 0.5).abs())
        };
        let mut ranked: Vec<&(Rgb, f32)> = colors.iter().collect();
        ranked.sort_by(|a, b| score(b).total_cmp(&score(a)));
        let blob = |c: Rgb| {
            let (h, s, l) = c.to_hsl();
            let s = (s * 1.15).min(0.9);
            let top = 0.56 + 0.16 * s;
            let l = 0.46 + ((l - 0.08) / 0.64).clamp(0.0, 1.0) * (top - 0.46);
            Rgb::from_hsl(h, s, l)
        };
        let lead = ranked[0].0;
        let (h, s, l) = lead.to_hsl();
        Tint {
            blobs: [blob(lead), blob(ranked[2].0), blob(ranked[1].0), blob(ranked[3].0)],
            accent: Rgb::from_hsl(h, (s * 1.2).min(0.95), l.clamp(0.58, 0.72)),
        }
    }

    pub fn mix(&self, other: &Tint, t: f32) -> Tint {
        Tint {
            blobs: std::array::from_fn(|i| self.blobs[i].mix(other.blobs[i], t)),
            accent: self.accent.mix(other.accent, t),
        }
    }

    fn gap(&self, other: &Tint) -> f32 {
        let d = |a: Rgb, b: Rgb| (a.r - b.r).abs().max((a.g - b.g).abs()).max((a.b - b.b).abs());
        (0..4).map(|i| d(self.blobs[i], other.blobs[i])).fold(d(self.accent, other.accent), f32::max)
    }
}

pub struct Fade {
    now: Tint,
    before: Tint,
    blend: f64,
    aimed: Tint,
    target: Option<Tint>,
}

impl Default for Fade {
    fn default() -> Self {
        Self {
            now: Tint::BRAND,
            before: Tint::BRAND,
            blend: 1.0,
            aimed: Tint::BRAND,
            target: None,
        }
    }
}

impl Fade {
    pub fn aim(&mut self, target: Tint) {
        if target != self.aimed {
            self.aimed = target;
            self.before = self.current();
            self.now = target;
            self.blend = 0.0;
            self.target = None;
        }
    }

    pub fn follow(&mut self, target: Tint) {
        self.target = Some(target);
    }

    pub fn update(&mut self, dt: f64, speed: f32) -> bool {
        let pace = super::motion::pace(speed) as f64;
        self.blend = (self.blend + dt * pace / scenery::FADE_SECS).min(1.0);
        let mut moving = self.blend < 1.0;
        if let Some(target) = self.target {
            let k = (1.0 - (-dt * pace / scenery::FOLLOW_SECS).exp()) as f32;
            self.now = self.now.mix(&target, k);
            if self.now.gap(&target) < 0.002 {
                self.now = target;
                self.target = None;
            } else {
                moving = true;
            }
        }
        moving
    }

    pub fn current(&self) -> Tint {
        if self.blend >= 1.0 {
            return self.now;
        }
        self.before.mix(&self.now, scenery::ease(self.blend) as f32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Tile,
    Blob(usize),
    Glow,
    Halo,
    Sweep,
    Lead,
    Overlay(Variant),
}

const LAYERS: usize = 11;
const SIZE: u32 = 256;
const UNIT: f32 = 512.0 / SIZE as f32;
const BLOBS: [(f32, f32, f32); 4] = [(140.0, 132.0, 190.0), (420.0, 150.0, 170.0), (360.0, 430.0, 190.0), (96.0, 420.0, 150.0)];
const BARS: [(f32, f32, f32, f32, f32); 4] = [
    (112.0, 128.0, 228.0, 34.0, 17.0),
    (112.0, 204.0, 296.0, 48.0, 24.0),
    (112.0, 294.0, 188.0, 34.0, 17.0),
    (112.0, 362.0, 112.0, 28.0, 14.0),
];

impl Layer {
    fn index(self) -> usize {
        match self {
            Layer::Tile => 0,
            Layer::Blob(i) => 1 + i.min(3),
            Layer::Glow => 5,
            Layer::Halo => 6,
            Layer::Sweep => 7,
            Layer::Lead => 8,
            Layer::Overlay(Variant::Light) => 9,
            Layer::Overlay(Variant::Dark) => 10,
        }
    }

    pub fn id(self) -> u64 {
        0x6c6f_676f_0000 + self.index() as u64
    }

    pub fn image(self) -> &'static RgbaImage {
        static CACHE: [OnceLock<RgbaImage>; LAYERS] = [const { OnceLock::new() }; LAYERS];
        CACHE[self.index()].get_or_init(|| self.render())
    }

    fn render(self) -> RgbaImage {
        match self {
            Layer::Tile => mask(tile),
            Layer::Blob(i) => {
                let (x, y, r) = BLOBS[i.min(3)];
                mask(|p| soft_disc(p, (x, y), r, 58.0) * soft_tile(p, 58.0) * tile(p))
            }
            Layer::Glow => mask(|p| 0.75 * soft_bar(p, 14.0) * light_sweep(p.0) * tile(p)),
            Layer::Halo => mask(|p| 0.38 * (1.0 - (p.0 - 230.0).hypot(p.1 - 228.0) / 230.0).max(0.0) * tile(p)),
            Layer::Sweep => mask(|p| {
                let source = dark_sweep(p.0) * bar(p, 1);
                (source + soft_bar(p, 12.0) * dark_sweep(p.0) * (1.0 - source)) * tile(p)
            }),
            Layer::Lead => mask(|p| dark_sweep(p.0) * bar(p, 1) * (1.0 - sweep_x(p.0) / 0.58).max(0.0) * tile(p)),
            Layer::Overlay(variant) => pixels(|p| overlay(variant, p)),
        }
    }
}

pub fn layers(variant: Variant, tint: &Tint) -> Vec<(Layer, Option<Rgb>)> {
    match variant {
        Variant::Light => {
            let mut out = vec![(Layer::Tile, Some(LIGHT_BASE))];
            out.extend((0..4).map(|i| (Layer::Blob(i), Some(tint.blobs[i]))));
            out.push((Layer::Glow, Some(tint.accent.mix(Rgb::WHITE, 0.55))));
            out.push((Layer::Overlay(Variant::Light), None));
            out
        }
        Variant::Dark => vec![
            (Layer::Tile, Some(DARK_BASE)),
            (Layer::Halo, Some(tint.accent)),
            (Layer::Overlay(Variant::Dark), None),
            (Layer::Sweep, Some(tint.accent)),
            (Layer::Lead, Some(tint.accent.mix(Rgb::WHITE, 0.3))),
        ],
    }
}

fn pixels(f: impl Fn((f32, f32)) -> [f32; 4]) -> RgbaImage {
    RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let c = f(((x as f32 + 0.5) * UNIT, (y as f32 + 0.5) * UNIT));
        let a = c[3].clamp(0.0, 1.0);
        let straight = |v: f32| if a > 0.0 { (v / a).clamp(0.0, 1.0) } else { 0.0 };
        let byte = |v: f32| (v * 255.0).round() as u8;
        image::Rgba([byte(straight(c[0])), byte(straight(c[1])), byte(straight(c[2])), byte(a)])
    })
}

fn mask(f: impl Fn((f32, f32)) -> f32) -> RgbaImage {
    pixels(|p| {
        let a = f(p).clamp(0.0, 1.0);
        [a, a, a, a]
    })
}

fn over(dst: [f32; 4], c: Rgb, a: f32) -> [f32; 4] {
    let a = a.clamp(0.0, 1.0);
    let k = 1.0 - a;
    [c.r * a + dst[0] * k, c.g * a + dst[1] * k, c.b * a + dst[2] * k, a + dst[3] * k]
}

fn rounded(p: (f32, f32), (x, y, w, h, r): (f32, f32, f32, f32, f32)) -> f32 {
    let qx = (p.0 - x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (p.1 - y - h / 2.0).abs() - (h / 2.0 - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn coverage(d: f32) -> f32 {
    (0.5 - d / UNIT).clamp(0.0, 1.0)
}

fn tile(p: (f32, f32)) -> f32 {
    coverage(rounded(p, (16.0, 16.0, 480.0, 480.0, 116.0)))
}

fn bar(p: (f32, f32), i: usize) -> f32 {
    coverage(rounded(p, BARS[i]))
}

fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0 - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t + 0.254_829_6) * t * (-x * x).exp();
    y.copysign(x)
}

fn soft_disc(p: (f32, f32), (cx, cy): (f32, f32), r: f32, sigma: f32) -> f32 {
    let d = (p.0 - cx).hypot(p.1 - cy) - r;
    0.5 * (1.0 - erf(d / (sigma * std::f32::consts::SQRT_2)))
}

fn soft_tile(p: (f32, f32), sigma: f32) -> f32 {
    let d = rounded(p, (16.0, 16.0, 480.0, 480.0, 116.0));
    0.5 * (1.0 - erf(d / (sigma * std::f32::consts::SQRT_2)))
}

fn soft_bar(p: (f32, f32), sigma: f32) -> f32 {
    let (x, y, w, h, _) = BARS[1];
    let s = sigma * std::f32::consts::SQRT_2;
    0.25 * (erf((p.0 - x) / s) - erf((p.0 - x - w) / s)) * (erf((p.1 - y) / s) - erf((p.1 - y - h) / s))
}

fn sweep_x(x: f32) -> f32 {
    let (left, _, w, _, _) = BARS[1];
    ((x - left) / w).clamp(0.0, 1.0)
}

fn ramp(f: f32, stops: &[(f32, f32)]) -> f32 {
    let mut prev = stops[0];
    if f <= prev.0 {
        return prev.1;
    }
    for &s in &stops[1..] {
        if f <= s.0 {
            return prev.1 + (s.1 - prev.1) * (f - prev.0) / (s.0 - prev.0).max(1.0e-6);
        }
        prev = s;
    }
    prev.1
}

fn light_sweep(x: f32) -> f32 {
    ramp(sweep_x(x), &[(0.58, 1.0), (0.74, 0.34), (1.0, 0.3)])
}

fn dark_sweep(x: f32) -> f32 {
    ramp(sweep_x(x), &[(0.58, 1.0), (0.7, 0.3), (1.0, 0.26)])
}

fn overlay(variant: Variant, p: (f32, f32)) -> [f32; 4] {
    let t = tile(p);
    let v = ((p.1 - 16.0) / 480.0).clamp(0.0, 1.0);
    let mut c = [0.0; 4];
    if t > 0.0 {
        match variant {
            Variant::Light => {
                c = over(c, SHADE, 0.3 * v * t);
                c = over(c, Rgb::WHITE, 0.16 * (1.0 - v / 0.45).max(0.0) * t);
                c = over(c, Rgb::WHITE, 0.3 * bar(p, 0) * t);
                c = over(c, Rgb::WHITE, light_sweep(p.0) * bar(p, 1) * t);
                c = over(c, Rgb::WHITE, 0.24 * bar(p, 2) * t);
                c = over(c, Rgb::WHITE, 0.13 * bar(p, 3) * t);
            }
            Variant::Dark => {
                c = over(c, Rgb::WHITE, 0.2 * bar(p, 0) * t);
                c = over(c, Rgb::WHITE, 0.15 * bar(p, 2) * t);
                c = over(c, Rgb::WHITE, 0.08 * bar(p, 3) * t);
            }
        }
    }
    let r = ((p.1 - 17.5) / 477.0).clamp(0.0, 1.0);
    let rim = match variant {
        Variant::Light => ramp(r, &[(0.0, 0.42), (0.5, 0.08), (1.0, 0.2)]),
        Variant::Dark => ramp(r, &[(0.0, 0.18), (1.0, 0.04)]),
    };
    let edge = coverage(rounded(p, (17.5, 17.5, 477.0, 477.0, 114.5)).abs() - 1.5);
    over(c, Rgb::WHITE, rim * edge)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(v: u8) -> RgbaImage {
        RgbaImage::from_pixel(8, 8, image::Rgba([v, v, v, 255]))
    }

    #[test]
    fn lightness_spans_black_to_white() {
        assert!(lightness(&solid(0)).unwrap() < 0.01);
        assert!(lightness(&solid(255)).unwrap() > 0.99);
        let grey = lightness(&solid(119)).unwrap();
        assert!((grey - 0.5).abs() < 0.02);
    }

    #[test]
    fn no_art_is_light() {
        assert_eq!(Variant::Dark.pick(None), Variant::Light);
    }

    #[test]
    fn borderline_keeps_the_current_variant() {
        let mid = (DARK_BELOW + LIGHT_ABOVE) / 2.0;
        assert_eq!(Variant::Light.pick(Some(mid)), Variant::Light);
        assert_eq!(Variant::Dark.pick(Some(mid)), Variant::Dark);
        assert_eq!(Variant::Light.pick(Some(DARK_BELOW - 0.01)), Variant::Dark);
        assert_eq!(Variant::Dark.pick(Some(LIGHT_ABOVE + 0.01)), Variant::Light);
    }

    fn composite(variant: Variant, tint: &Tint) -> Vec<[f32; 4]> {
        let mut out = vec![[0.0f32; 4]; (SIZE * SIZE) as usize];
        for (layer, color) in layers(variant, tint) {
            for (i, p) in layer.image().pixels().enumerate() {
                let a = p[3] as f32 / 255.0;
                let c = color.unwrap_or(Rgb::new(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0));
                out[i] = over(out[i], c, a);
            }
        }
        out
    }

    fn distance(variant: Variant, tint: &Tint) -> f32 {
        let png = variant.image();
        let ours = composite(variant, tint);
        let total: f32 = png
            .pixels()
            .zip(ours.iter())
            .map(|(p, o)| (0..4).map(|k| (p[k] as f32 / 255.0 * if k < 3 { p[3] as f32 / 255.0 } else { 1.0 } - o[k]).abs()).sum::<f32>())
            .sum();
        total / (SIZE * SIZE * 4) as f32
    }

    #[test]
    fn brand_layers_rebuild_the_logo() {
        for v in [Variant::Light, Variant::Dark] {
            let d = distance(v, &Tint::BRAND);
            assert!(d < 0.03, "{v:?} differs by {d}");
        }
    }

    #[test]
    fn tint_follows_the_palette_hue() {
        let mut colors = [(Rgb::new(0.05, 0.05, 0.06), 0.1); 6];
        colors[0] = (Rgb::new(0.1, 0.35, 0.8), 0.5);
        colors[1] = (Rgb::new(0.2, 0.6, 0.9), 0.2);
        let tint = Tint::from_palette(&colors);
        let (h, s, l) = tint.accent.to_hsl();
        assert!((h - Rgb::new(0.1, 0.35, 0.8).to_hsl().0).abs() < 0.02);
        assert!(s > 0.5 && (0.58..=0.72).contains(&l));
        for b in tint.blobs {
            assert!(b.to_hsl().2 >= 0.45 && b.to_hsl().2 <= 0.73);
        }
    }

    #[test]
    fn grey_covers_stay_grey() {
        let colors = [(Rgb::new(0.4, 0.4, 0.4), 1.0 / 6.0); 6];
        let tint = Tint::from_palette(&colors);
        for b in tint.blobs.iter().chain([&tint.accent]) {
            assert!(b.to_hsl().1 < 0.05);
        }
    }

    #[test]
    fn fade_blends_toward_the_new_tint() {
        let target = Tint::from_palette(&[(Rgb::new(0.1, 0.7, 0.3), 1.0 / 6.0); 6]);
        let mut fade = Fade::default();
        fade.aim(target);
        assert_eq!(fade.current(), Tint::BRAND);
        assert!(fade.update(scenery::FADE_SECS / 2.0, 1.0));
        let mid = fade.current();
        assert!(mid != Tint::BRAND && mid != target);
        assert!(!fade.update(scenery::FADE_SECS, 1.0));
        assert_eq!(fade.current(), target);
        fade.aim(target);
        assert!(!fade.update(0.016, 1.0));
    }

    #[test]
    fn embedded_logos_decode() {
        for v in [Variant::Light, Variant::Dark] {
            assert_eq!(v.image().dimensions(), (256, 256));
            assert!(v.window_icon().is_some());
        }
    }
}
