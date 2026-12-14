use image::RgbaImage;

use super::renderer::SceneryUniform;
use crate::covers::player::Frame;
use crate::anim::Rgb;
use crate::config::{DesktopConfig, Scenery as Mode};

pub const FADE_SECS: f64 = 1.4;
const MAX_STEP: f64 = 1.0 / 20.0;
pub const FOLLOW_SECS: f64 = 0.9;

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
    target: Option<[[f32; 4]; 6]>,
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
            target: None,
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
    let seeds = std::array::from_fn(|i| px[(i * 7919 + 13) % px.len()]);
    let mut out = cluster(&px, seeds, 12).to_vec();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    let fallback = out[0];
    let mut arr = [fallback; 6];
    for (i, c) in out.into_iter().enumerate().take(6) {
        arr[i] = if c.1 > 0.0 { c } else { fallback };
    }
    grade(arr)
}

pub fn extract_frame(frame: &Frame, current: &[[f32; 4]; 6]) -> Option<[(Rgb, f32); 6]> {
    let px = frame_pixels(frame, 40)?;
    let seeds = current.map(|c| [c[0], c[1], c[2]]);
    let mut out = cluster(&px, seeds, 6);
    let fallback = out.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    for c in out.iter_mut().filter(|c| c.1 <= 0.0) {
        *c = (fallback.0, 0.0);
    }
    Some(grade(out))
}

fn frame_pixels(frame: &Frame, grid: u32) -> Option<Vec<[f32; 3]>> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let luma = w * h;
    let chroma = (w / 2) * (h / 2);
    if w < 2 || h < 2 || frame.data.len() < luma + 2 * chroma {
        return None;
    }
    let byte = |i: usize| frame.data[i] as f32 / 255.0;
    let mut px = Vec::with_capacity((grid * grid) as usize);
    for gy in 0..grid as usize {
        let y = ((gy * 2 + 1) * h / (grid as usize * 2)).min(h - 1);
        for gx in 0..grid as usize {
            let x = ((gx * 2 + 1) * w / (grid as usize * 2)).min(w - 1);
            let c = (y / 2).min(h / 2 - 1) * (w / 2) + (x / 2).min(w / 2 - 1);
            let l = (byte(y * w + x) - 0.0627451) * 1.1643836;
            let u = (byte(luma + c) - 0.5019608) * 1.1383929;
            let v = (byte(luma + chroma + c) - 0.5019608) * 1.1383929;
            px.push([l + 1.5748 * v, l - 0.1873 * u - 0.4681 * v, l + 1.8556 * u].map(|k| k.clamp(0.0, 1.0)));
        }
    }
    Some(px)
}

fn cluster(px: &[[f32; 3]],mut centers: [[f32; 3]; 6], rounds: usize) -> [(Rgb, f32); 6] {
    let mut counts = [0usize; 6];
    for _ in 0..rounds {
        let mut sums = [[0f32; 3]; 6];
        counts = [0; 6];
        for p in px {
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
    let total = px.len().max(1) as f32;
    std::array::from_fn(|i| (Rgb::new(centers[i][0], centers[i][1], centers[i][2]), counts[i] as f32 / total))
}

fn grade(mut arr: [(Rgb, f32); 6]) -> [(Rgb, f32); 6] {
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
        self.target = None;
        self.url = url;
    }

    pub fn follow(&mut self, colors: [(Rgb, f32); 6]) {
        self.target = Some(palette_of(&colors));
    }

    pub fn palette(&self) -> [[f32; 4]; 6] {
        self.target.unwrap_or(self.now)
    }

    fn glide(&mut self, dt: f64, cfg: &DesktopConfig) -> bool {
        let Some(target) = self.target else { return false };
        let k = (1.0 - (-dt * super::motion::pace(cfg.animation_speed) as f64 / FOLLOW_SECS).exp()) as f32;
        let mut settled = true;
        for (n, t) in self.now.iter_mut().zip(target.iter()) {
            for i in 0..4 {
                n[i] += (t[i] - n[i]) * k;
                settled &= (t[i] - n[i]).abs() < 0.002;
            }
        }
        if settled {
            self.now = target;
            self.target = None;
        }
        !settled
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

    pub fn update(&mut self, dt: f64, playing: bool, cfg: &DesktopConfig) -> bool {
        let moving = cfg.scenery == Mode::Drift && cfg.scenery_motion > 0.0;
        let want = if playing && moving { 1.0 } else { 0.0 };
        let k = 1.0 - (-dt * 1.6).exp();
        self.flow += (want - self.flow) * k;
        if (self.flow - want).abs() < 0.002 {
            self.flow = want;
        }
        self.time += dt.min(MAX_STEP) * self.flow * cfg.scenery_motion.clamp(0.0, 3.0) as f64;
        self.blend = (self.blend + dt * super::motion::pace(cfg.animation_speed) as f64 / FADE_SECS).min(1.0);
        let gliding = self.glide(dt, cfg);
        self.flow > 0.0 || self.blend < 1.0 || gliding
    }

    pub fn uniform(&self, size: (u32, u32), cfg: &DesktopConfig, opacity: f32) -> SceneryUniform {
        let mode = match cfg.scenery {
            Mode::Drift => 0.0,
            Mode::Still => 1.0,
            Mode::Solid => 2.0,
        };
        SceneryUniform {
            frame: [size.0 as f32, size.1 as f32, 0.0, ease(self.blend) as f32],
            look: [cfg.scenery_vibrance.clamp(0.0, 1.0), cfg.scenery_dim.clamp(0.0, 0.9), opacity, 0.0],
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

pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, (y, u, v): (u8, u8, u8)) -> Frame {
        let luma = (w * h) as usize;
        let chroma = luma / 4;
        let mut data = vec![y; luma];
        data.extend(std::iter::repeat_n(u, chroma));
        data.extend(std::iter::repeat_n(v, chroma));
        Frame { width: w, height: h, data }
    }

    #[test]
    fn video_frames_give_their_own_colours() {
        let start = palette_of(&RHYLO.map(|c| (c, 1.0 / 6.0)));
        let red = extract_frame(&solid(64, 48, (63, 102, 240)), &start).unwrap();
        let (main, share) = red.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert!(share > 0.99);
        assert!(main.r > 0.6 && main.g < 0.2 && main.b < 0.2, "{main:?}");
        assert!(red.iter().all(|c| (c.0.r - main.r).abs() < 0.01));
        assert!(extract_frame(&Frame { width: 64, height: 48, data: vec![0; 10] }, &start).is_none());
    }
}
