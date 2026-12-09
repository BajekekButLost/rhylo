use image::RgbaImage;

use super::renderer::SceneryUniform;
use crate::anim::Rgb;
use crate::config::{DesktopConfig, Scenery as Mode};

const FADE_SECS: f64 = 1.4;
const MAX_STEP: f64 = 1.0 / 20.0;

pub const RHYLO: [Rgb; 6] = [
    Rgb::new(0.16, 0.09, 0.30),
    Rgb::new(0.42, 0.13, 0.42),
    Rgb::new(0.86, 0.33, 0.45),
    Rgb::new(0.10, 0.16, 0.38),
    Rgb::new(0.95, 0.55, 0.38),
    Rgb::new(0.05, 0.05, 0.12),
];

pub struct Scenery {
    now: [[f32; 4]; 6],
    before: [[f32; 4]; 6],
    blend: f64,
    time: f64,
    flow: f64,
    pulse: f64,
    pub url: Option<String>,
}

impl Default for Scenery {
    fn default() -> Self {
        let base = palette_of(&RHYLO.map(|c| (c, 1.0 / 6.0)));
        Self {
            now: base,
            before: base,
            blend: 1.0,
            time: 17.0,
            flow: 0.0,
            pulse: 0.0,
            url: None,
        }
    }
}

fn palette_of(colors: &[(Rgb, f32); 6]) -> [[f32; 4]; 6] {
    colors.map(|(c, w)| [c.r, c.g, c.b, w])
}

pub fn extract(img: &RgbaImage) -> [(Rgb, f32); 6] {
    let small = image::imageops::resize(img, 40, 40, image::imageops::FilterType::Triangle);
    let px: Vec<[f32; 3]> = small
        .pixels()
        .filter(|p| p[3] > 160)
        .map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0])
        .collect();
    if px.len() < 6 {
        return RHYLO.map(|c| (c, 1.0 / 6.0));
    }
    let mut centers: Vec<[f32; 3]> = (0..6).map(|i| px[(i * 7919 + 13) % px.len()]).collect();
    let mut counts = [0usize; 6];
    for _ in 0..12 {
        let mut sums = [[0f32; 3]; 6];
        counts = [0; 6];
        for p in &px {
            let mut best = 0;
            let mut bd = f32::MAX;
            for (i, c) in centers.iter().enumerate() {
                let d = (c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2) + (c[2] - p[2]).powi(2);
                if d < bd {
                    bd = d;
                    best = i;
                }
            }
            counts[best] += 1;
            for ch in 0..3 {
                sums[best][ch] += p[ch];
            }
        }
        for i in 0..6 {
            if counts[i] > 0 {
                for ch in 0..3 {
                    centers[i][ch] = sums[i][ch] / counts[i] as f32;
                }
            }
        }
    }
    let total = px.len() as f32;
    let mut out: Vec<(Rgb, f32)> = centers
        .iter()
        .zip(counts.iter())
        .map(|(c, n)| (Rgb::new(c[0], c[1], c[2]), *n as f32 / total))
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    let fallback = out[0];
    let mut arr = [fallback; 6];
    for (i, c) in out.into_iter().enumerate().take(6) {
        arr[i] = if c.1 > 0.0 { c } else { fallback };
    }
    for c in arr.iter_mut() {
        let (h, s, l) = c.0.to_hsl();
        c.0 = Rgb::from_hsl(h, (s * 1.08).min(0.92), l.clamp(0.08, 0.72));
    }
    arr
}

impl Scenery {
    pub fn set_palette(&mut self, url: Option<String>, colors: [(Rgb, f32); 6]) {
        self.before = self.mixed();
        self.now = palette_of(&colors);
        self.blend = 0.0;
        self.url = url;
    }

    fn mixed(&self) -> [[f32; 4]; 6] {
        let t = ease(self.blend) as f32;
        let mut out = self.now;
        for (o, (n, b)) in out.iter_mut().zip(self.now.iter().zip(self.before.iter())) {
            for k in 0..4 {
                o[k] = b[k] + (n[k] - b[k]) * t;
            }
        }
        out
    }

    pub fn kick(&mut self) {
        self.pulse = 1.0;
    }

    pub fn update(&mut self, dt: f64, playing: bool, cfg: &DesktopConfig) -> bool {
        let moving = cfg.scenery == Mode::Drift && cfg.scenery_motion > 0.0;
        let want = if playing && moving { 1.0 } else { 0.0 };
        let k = 1.0 - (-dt * 1.6).exp();
        self.flow += (want - self.flow) * k;
        if (self.flow - want).abs() < 0.002 {
            self.flow = want;
        }
        self.time += dt.min(MAX_STEP) * self.flow * cfg.scenery_motion.clamp(0.0, 3.0) as f64;
        self.blend = (self.blend + dt / FADE_SECS).min(1.0);
        self.pulse = (self.pulse - dt * 1.8).max(0.0);
        self.flow > 0.0 || self.blend < 1.0 || self.pulse > 0.0
    }

    pub fn uniform(&self, size: (u32, u32), cfg: &DesktopConfig, opacity: f32) -> SceneryUniform {
        let mode = match cfg.scenery {
            Mode::Drift => 0.0,
            Mode::Still => 1.0,
            Mode::Solid => 2.0,
        };
        SceneryUniform {
            frame: [size.0 as f32, size.1 as f32, 0.0, ease(self.blend) as f32],
            look: [cfg.scenery_vibrance.clamp(0.0, 1.0), cfg.scenery_dim.clamp(0.0, 0.9), opacity, (self.pulse * self.pulse) as f32],
            mode: [mode, 0.0, 0.0, 0.0],
            seeds: seeds(self.time),
            drift: drift(self.time),
            now: self.now,
            before: self.before,
        }
    }
}

const LATTICE: f64 = 256.0;

fn seeds(t: f64) -> [[f32; 4]; 3] {
    let at = |k: usize| {
        let fk = k as f64;
        let (a, b) = (0.071 + 0.023 * fk, 0.053 + 0.019 * fk);
        let home = ((fk * 0.618 + 0.13).fract(), (fk * 0.382 + 0.71).fract());
        [(home.0 + 0.34 * (t * a + fk * 1.9).sin()) as f32, (home.1 + 0.3 * (t * b + fk * 2.7 + 0.4).cos()) as f32]
    };
    std::array::from_fn(|i| {
        let (l, r) = (at(i * 2), at(i * 2 + 1));
        [l[0], l[1], r[0], r[1]]
    })
}

fn drift(t: f64) -> [[f32; 4]; 2] {
    let octaves = |x: f64, y: f64| {
        let (tx, ty) = (x * 1.71 - y * 0.53 + 3.1, x * 0.53 + y * 1.71 + 7.7);
        [x, y, tx, ty].map(|v| v.rem_euclid(LATTICE) as f32)
    };
    [
        octaves(t * 0.023, -t * 0.017),
        octaves(5.3 - t * 0.019, 1.9 + t * 0.014),
    ]
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
