use std::collections::HashMap;
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use cosmic_text::{CacheKey, SubpixelBin, SwashContent};
use etagere::{AtlasAllocator, size2};

use super::Fonts;
use super::raster::Mask;
use crate::anim::Rgb;

pub const ATLAS_SIDE: u32 = 4096;
const GUTTER: usize = 1;
const LEVELS: [f32; 7] = [0.0, 0.015, 0.03, 0.06, 0.09, 0.12, 0.15];
const SOFT: f32 = 1.2;
const HALVED: f32 = 2.4;
const BUDGET: Duration = Duration::from_micros(600);
const WARM_BUDGET: Duration = Duration::from_micros(300);
const BINS: [SubpixelBin; 4] = [SubpixelBin::Zero, SubpixelBin::One, SubpixelBin::Two, SubpixelBin::Three];

pub const GLYPH: f32 = 0.0;
pub const GLOW: f32 = 1.0;
pub const DISC: f32 = 2.0;
pub const HALO: f32 = 3.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Default)]
pub struct Inst {
    pub place: [f32; 4],
    pub near: [f32; 4],
    pub far: [f32; 4],
    pub offset: [f32; 4],
    pub tone: [f32; 4],
    pub fill: [f32; 4],
    pub scale: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    uv: [f32; 4],
    left: f32,
    top: f32,
    res: f32,
}

pub struct Upload {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ramp {
    pub at: f32,
    pub slope: f32,
}

impl Ramp {
    pub fn flat(value: f32) -> Self {
        Self { at: value, slope: 0.0 }
    }

    pub fn value(self, x: f32) -> f32 {
        (self.at + self.slope * x).clamp(0.0, 1.0)
    }

    pub fn moved(self, dx: f32) -> Self {
        Self { at: self.at - self.slope * dx, slope: self.slope }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Pen {
    pub key: CacheKey,
    pub at: (f32, f32),
    pub k: f32,
}

impl Pen {
    fn anchor(&self, key: CacheKey) -> [f32; 2] {
        [self.at.0 - key.x_bin.as_float() * self.k, self.at.1 + key.y_bin.as_float() * self.k]
    }
}

type TileKey = (CacheKey, u16);

pub struct Ink {
    pub insts: Vec<Inst>,
    pub uploads: Vec<Upload>,
    pub glow_color: Rgb,
    pub rough: bool,
    tiles: HashMap<TileKey, Option<Tile>>,
    space: AtlasAllocator,
    size: f32,
    spent: Duration,
    queue: Vec<(CacheKey, f32)>,
    full: bool,
}

fn whole(sigma: f32) -> u16 {
    (sigma * 100.0).round() as u16
}

fn halved(m: &Mask) -> Mask {
    let (x, y) = (m.x.div_euclid(2), m.y.div_euclid(2));
    let (w, h) = (((m.x + m.w as i32 + 1).div_euclid(2) - x) as usize, ((m.y + m.h as i32 + 1).div_euclid(2) - y) as usize);
    let mut sums = vec![0u16; w * h];
    for row in 0..m.h {
        let to = (m.y + row as i32).div_euclid(2) - y;
        for col in 0..m.w {
            let at = (m.x + col as i32).div_euclid(2) - x;
            sums[to as usize * w + at as usize] += m.data[row * m.w + col] as u16;
        }
    }
    Mask { w, h, x, y, data: sums.iter().map(|v| ((v + 2) / 4) as u8).collect() }
}

impl Ink {
    pub fn new() -> Self {
        Self {
            insts: Vec::new(),
            uploads: Vec::new(),
            glow_color: Rgb::WHITE,
            rough: false,
            tiles: HashMap::new(),
            space: AtlasAllocator::new(size2(ATLAS_SIDE as i32, ATLAS_SIDE as i32)),
            size: 0.0,
            spent: Duration::ZERO,
            queue: Vec::new(),
            full: false,
        }
    }

    pub fn begin(&mut self, size: f32) {
        self.insts.clear();
        self.size = size;
        self.spent = Duration::ZERO;
        self.rough = false;
    }

    pub fn overflowed(&mut self) -> bool {
        if !std::mem::take(&mut self.full) {
            return false;
        }
        self.tiles.clear();
        self.uploads.clear();
        self.queue.clear();
        self.space.clear();
        true
    }

    fn build(&mut self, fonts: &mut Fonts, key: CacheKey, sigma: f32) -> Option<Tile> {
        let img = fonts.swash.get_image_uncached(&mut fonts.system, key)?;
        let (w, h) = (img.placement.width as usize, img.placement.height as usize);
        if w == 0 || h == 0 {
            return None;
        }
        let data = match img.content {
            SwashContent::Mask => img.data,
            SwashContent::SubpixelMask => img.data.as_chunks::<4>().0.iter().map(|p| p[1]).collect(),
            SwashContent::Color => img.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
        };
        let sharp = Mask { w, h, x: img.placement.left, y: -img.placement.top, data };
        let (mask, res) = if sigma >= HALVED {
            (halved(&sharp).blurred((sigma * sigma - 0.25).sqrt() / 2.0), 2.0)
        } else {
            (sharp.blurred(sigma), 1.0)
        };
        if mask.w == 0 || mask.h == 0 {
            return None;
        }
        let (pw, ph) = (mask.w + GUTTER * 2, mask.h + GUTTER * 2);
        let Some(room) = self.space.allocate(size2(pw as i32, ph as i32)) else {
            self.full = true;
            return None;
        };
        let mut data = vec![0u8; pw * ph];
        for (row, src) in mask.data.chunks_exact(mask.w).enumerate() {
            let at = (row + GUTTER) * pw + GUTTER;
            data[at..at + mask.w].copy_from_slice(src);
        }
        let (x, y) = (room.rectangle.min.x as u32, room.rectangle.min.y as u32);
        self.uploads.push(Upload { x, y, w: pw as u32, h: ph as u32, data });
        Some(Tile {
            uv: [(x + GUTTER as u32) as f32, (y + GUTTER as u32) as f32, mask.w as f32, mask.h as f32],
            left: mask.x as f32 * res,
            top: mask.y as f32 * res,
            res,
        })
    }

    fn tile(&mut self, fonts: &mut Fonts, key: CacheKey, sigma: f32) -> Option<(Tile, CacheKey)> {
        let mut key = key;
        if sigma >= SOFT {
            key.x_bin = SubpixelBin::Zero;
            key.y_bin = SubpixelBin::Zero;
        }
        let level = whole(sigma);
        if let Some(t) = self.tiles.get(&(key, level)) {
            return t.map(|t| (t, key));
        }
        if self.full {
            return None;
        }
        if self.spent > BUDGET && sigma < SOFT {
            for y_bin in BINS {
                for x_bin in BINS {
                    let other = CacheKey { x_bin, y_bin, ..key };
                    if let Some(Some(t)) = self.tiles.get(&(other, level)) {
                        self.rough = true;
                        return Some((*t, other));
                    }
                }
            }
        }
        let started = Instant::now();
        let tile = self.build(fonts, key, sigma);
        self.spent += started.elapsed();
        if !self.full {
            self.tiles.insert((key, level), tile);
        }
        tile.map(|t| (t, key))
    }

    pub fn glyph(&mut self, fonts: &mut Fonts, pen: Pen, sigma: f32, tone: [f32; 3], lit: [f32; 2], ramp: Ramp) {
        let levels = LEVELS.map(|l| l * self.size);
        let sigma = sigma.clamp(0.0, levels[LEVELS.len() - 1]);
        let i = levels.iter().rposition(|l| *l <= sigma + 0.005).unwrap_or(0);
        let mix = match levels.get(i + 1) {
            Some(next) => ((sigma - levels[i]) / (next - levels[i])).clamp(0.0, 1.0),
            None => 0.0,
        };
        let Some(near) = self.tile(fonts, pen.key, levels[i]) else { return };
        let far = if mix > 0.004 { self.tile(fonts, pen.key, levels[i + 1]) } else { None };
        let (a, b) = (near, far.unwrap_or(near));
        let mix = if far.is_some() { mix } else { 0.0 };
        self.push(pen, GLYPH, (a, b), [tone[0], tone[1], tone[2], mix], [lit[0], lit[1], ramp.at, ramp.slope]);
    }

    pub fn glow(&mut self, fonts: &mut Fonts, pen: Pen, radius: f32, amount: f32) {
        let Some(tile) = self.tile(fonts, pen.key, (radius * 10.0).round() / 10.0) else { return };
        self.push(pen, GLOW, (tile, tile), [amount, 0.0, 0.0, 0.0], [0.0; 4]);
    }

    fn push(&mut self, pen: Pen, mode: f32, ((a, akey), (b, bkey)): ((Tile, CacheKey), (Tile, CacheKey)), tone: [f32; 4], fill: [f32; 4]) {
        let (pa, pb) = (pen.anchor(akey), pen.anchor(bkey));
        self.insts.push(Inst {
            place: [pa[0], pa[1], 0.0, mode],
            near: a.uv,
            far: b.uv,
            offset: [a.left * pen.k, a.top * pen.k, pb[0] - pa[0] + b.left * pen.k, pb[1] - pa[1] + b.top * pen.k],
            tone,
            fill,
            scale: [a.res * pen.k, b.res * pen.k, 0.0, 0.0],
        });
    }

    pub fn disc(&mut self, (cx, cy): (f32, f32), radius: f32, softness: f32, alpha: f32, mode: f32) {
        if radius <= 0.0 || alpha <= 0.0 {
            return;
        }
        let reach = radius + softness + 1.0;
        self.insts.push(Inst {
            place: [cx, cy, radius, mode],
            near: [0.0, 0.0, reach * 2.0, reach * 2.0],
            far: [0.0, 0.0, reach * 2.0, reach * 2.0],
            offset: [-reach, -reach, -reach, -reach],
            tone: [alpha, softness, 0.0, 0.0],
            fill: [0.0; 4],
            scale: [1.0, 1.0, 0.0, 0.0],
        });
    }

    pub fn queue(&mut self, key: CacheKey) {
        for level in LEVELS {
            let sigma = level * self.size;
            if sigma >= SOFT {
                let plain = CacheKey { x_bin: SubpixelBin::Zero, y_bin: SubpixelBin::Zero, ..key };
                if !self.tiles.contains_key(&(plain, whole(sigma))) {
                    self.queue.push((plain, sigma));
                }
                continue;
            }
            for y_bin in BINS {
                let turned = CacheKey { y_bin, ..key };
                if !self.tiles.contains_key(&(turned, whole(sigma))) {
                    self.queue.push((turned, sigma));
                }
            }
        }
    }

    pub fn warm(&mut self, fonts: &mut Fonts) -> bool {
        let started = Instant::now();
        while started.elapsed() + self.spent < WARM_BUDGET && !self.full {
            let Some((key, sigma)) = self.queue.pop() else { return false };
            if let std::collections::hash_map::Entry::Vacant(_) = self.tiles.entry((key, whole(sigma))) {
                let tile = self.build(fonts, key, sigma);
                if !self.full {
                    self.tiles.insert((key, whole(sigma)), tile);
                }
            }
        }
        !self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_keeps_the_ink_in_place() {
        let mut m = Mask::new(-3, 5, 7, 6);
        m.data[2 * 7 + 4] = 200;
        let h = halved(&m);
        assert_eq!((h.x, h.y), (-2, 2));
        let at = h.data.iter().position(|v| *v > 0).unwrap();
        assert_eq!((h.x + (at % h.w) as i32, h.y + (at / h.w) as i32), (0, 3));
        assert_eq!(h.data[at], 50);
    }

    #[test]
    fn ramps_follow_their_block() {
        let r = Ramp { at: 0.25, slope: 0.5 };
        assert!((r.moved(10.0).value(10.4) - r.value(0.4)).abs() < 1e-5);
        assert_eq!(Ramp::flat(0.7).value(900.0), 0.7);
    }
}
