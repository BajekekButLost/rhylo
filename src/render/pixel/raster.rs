use crate::anim::Rgb;

const RUN: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub x: i32,
    pub y: i32,
    pub data: Vec<u8>,
}

impl Mask {
    pub fn new(x: i32, y: i32, w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            x,
            y,
            data: vec![0; w * h],
        }
    }

    pub fn stamp_pair(&mut self, tint: Option<&mut Mask>, src: &[u8], sw: usize, sh: usize, (left, top, k): (f32, f32, f32), mut shade: impl FnMut(i32) -> (f32, f32)) {
        if sw == 0 || sh == 0 || k <= 0.0 {
            return;
        }
        let x0 = (left.floor() as i32).max(self.x);
        let x1 = ((left + sw as f32 * k).ceil() as i32).min(self.x + self.w as i32);
        let y0 = (top.floor() as i32).max(self.y);
        let y1 = ((top + sh as f32 * k).ceil() as i32).min(self.y + self.h as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let inv = 1.0 / k;
        let n = (x1 - x0) as usize;
        let mut tint = tint.filter(|t| t.x == self.x && t.y == self.y && t.w == self.w && t.h == self.h);
        SCRATCH.with_borrow_mut(|s| {
            let Scratch { cols, line, rows, .. } = s;
            cols.clear();
            cols.extend((x0..x1).map(|tx| {
                let u = (tx as f32 + 0.5 - left) * inv - 0.5;
                let uf = u.floor();
                let (a, lit) = if uf < -1.0 || uf >= sw as f32 { (0.0, 0.0) } else { shade(tx) };
                ((uf as i32 + 1).clamp(0, sw as i32) as usize, u - uf, a.clamp(0.0, 1.0), lit.clamp(0.0, 1.0))
            }));
            line.clear();
            line.resize(sw + 2, 0.0);
            for r in rows.iter_mut() {
                r.resize(n.max(r.len()), 0.0);
            }
            let mut have = [i32::MIN; 2];
            for ty in y0..y1 {
                let v = (ty as f32 + 0.5 - top) * inv - 0.5;
                let vf = v.floor();
                let (r, fy) = (vf as i32, v - vf);
                if r < -1 || r >= sh as i32 {
                    continue;
                }
                for want in [r, r + 1] {
                    let slot = want.rem_euclid(2) as usize;
                    if have[slot] == want {
                        continue;
                    }
                    have[slot] = want;
                    let out = &mut rows[slot][..n];
                    if want < 0 || want >= sh as i32 {
                        out.fill(0.0);
                        continue;
                    }
                    for (d, v) in line[1..=sw].iter_mut().zip(&src[want as usize * sw..(want as usize + 1) * sw]) {
                        *d = *v as f32;
                    }
                    for (o, &(c, fx, a, _)) in out.iter_mut().zip(cols.iter()) {
                        let (p, q) = (line[c], line[c + 1]);
                        *o = (p + (q - p) * fx) * a;
                    }
                }
                let (above, below) = (&rows[r.rem_euclid(2) as usize][..n], &rows[(r + 1).rem_euclid(2) as usize][..n]);
                let at = (ty - self.y) as usize * self.w + (x0 - self.x) as usize;
                for ((d, &p), &q) in self.data[at..at + n].iter_mut().zip(above).zip(below) {
                    let v = p + (q - p) * fy;
                    *d = (v + *d as f32 * (1.0 - v * (1.0 / 255.0)) + 0.5) as i32 as u8;
                }
                if let Some(t) = tint.as_deref_mut() {
                    for (((d, &p), &q), &(_, _, _, lit)) in t.data[at..at + n].iter_mut().zip(above).zip(below).zip(cols.iter()) {
                        let v = p + (q - p) * fy;
                        *d = (v * lit + *d as f32 * (1.0 - v * (1.0 / 255.0)) + 0.5) as i32 as u8;
                    }
                }
            }
        });
    }

    pub fn blurred(&self, sigma: f32) -> Mask {
        self.blurred_within(sigma, self.ink())
    }

    pub fn blurred_like(&self, sigma: f32, shape: &Mask) -> Mask {
        if (shape.w, shape.h) != (self.w, self.h) {
            return self.blurred(sigma);
        }
        self.blurred_within(sigma, shape.ink())
    }

    fn blurred_within(&self, sigma: f32, ink: Option<(usize, usize, usize, usize)>) -> Mask {
        if sigma < 0.05 {
            return self.clone();
        }
        let r = box_radius(sigma);
        let pad = (sigma * 3.0).ceil() as usize + 1;
        let Some((x0, y0, x1, y1)) = ink else {
            return Mask::new(self.x, self.y, 0, 0);
        };
        let reach = 3 * (r.floor() as usize + 1);
        let (bx0, by0) = ((x0 + pad).saturating_sub(reach), (y0 + pad).saturating_sub(reach));
        let bx1 = (x1 + pad + reach).min(self.w + pad * 2);
        let by1 = (y1 + pad + reach).min(self.h + pad * 2);
        let (w, h) = (bx1 - bx0, by1 - by0);
        let data = SCRATCH.with_borrow_mut(|s| {
            let Scratch { a, b, acc, zero, .. } = s;
            let (need, long) = (w * h, w.max(h));
            a.resize(need.max(a.len()), 0.0);
            b.resize(need.max(b.len()), 0.0);
            acc.resize(long.max(acc.len()), 0.0);
            zero.resize(long.max(zero.len()), 0.0);
            let (a, b) = (&mut a[..need], &mut b[..need]);
            a.fill(0.0);
            for y in y0..y1 {
                let src = &self.data[y * self.w + x0..y * self.w + x1];
                let at = (y + pad - by0) * w + x0 + pad - bx0;
                for (d, s) in a[at..at + src.len()].iter_mut().zip(src) {
                    *d = *s as f32;
                }
            }
            box_columns(a, b, h, r, &mut acc[..w], &zero[..w]);
            box_columns(b, a, h, r, &mut acc[..w], &zero[..w]);
            box_columns(a, b, h, r, &mut acc[..w], &zero[..w]);
            transpose(b, a, w, h);
            box_columns(a, b, w, r, &mut acc[..h], &zero[..h]);
            box_columns(b, a, w, r, &mut acc[..h], &zero[..h]);
            box_columns(a, b, w, r, &mut acc[..h], &zero[..h]);
            transpose(b, a, h, w);
            a.iter().map(|v| (v + 0.5) as i32 as u8).collect()
        });
        Mask {
            w,
            h,
            x: self.x - pad as i32 + bx0 as i32,
            y: self.y - pad as i32 + by0 as i32,
            data,
        }
    }

    fn each(&self, w: usize, h: usize, dy: i32, mut f: impl FnMut(usize, f32)) {
        for my in 0..self.h {
            let y = self.y + my as i32 + dy;
            if y < 0 || y >= h as i32 {
                continue;
            }
            for mx in 0..self.w {
                let x = self.x + mx as i32;
                let v = self.data[my * self.w + mx];
                if v != 0 && x >= 0 && x < w as i32 {
                    f(y as usize * w + x as usize, v as f32 / 255.0);
                }
            }
        }
    }

    fn ink(&self) -> Option<(usize, usize, usize, usize)> {
        if self.w == 0 {
            return None;
        }
        let rows: Vec<usize> = (0..self.h).filter(|y| self.data[y * self.w..(y + 1) * self.w].iter().any(|v| *v != 0)).collect();
        let (&y0, &y1) = (rows.first()?, rows.last()?);
        let (mut x0, mut x1) = (self.w, 0);
        for &y in &rows {
            let row = &self.data[y * self.w..(y + 1) * self.w];
            if let Some(a) = row.iter().position(|v| *v != 0) {
                x0 = x0.min(a);
            }
            if let Some(b) = row.iter().rposition(|v| *v != 0) {
                x1 = x1.max(b + 1);
            }
        }
        Some((x0, y0, x1, y1 + 1))
    }
}

fn box_radius(sigma: f32) -> f32 {
    let target = sigma * sigma / 3.0;
    let mut p = 0.0f32;
    loop {
        let a = p * (p + 1.0) * (2.0 * p + 1.0) / 3.0;
        let b = (p + 1.0) * (p + 1.0);
        let c = 2.0 * p + 1.0;
        let f = (target * c - a) / (2.0 * (b - target));
        if (0.0..1.0).contains(&f) || p > 64.0 {
            return p + f.clamp(0.0, 1.0);
        }
        p += 1.0;
    }
}

#[derive(Default)]
struct Scratch {
    a: Vec<f32>,
    b: Vec<f32>,
    acc: Vec<f32>,
    zero: Vec<f32>,
    cols: Vec<(usize, f32, f32, f32)>,
    line: Vec<f32>,
    rows: [Vec<f32>; 2],
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::new(Scratch::default());
}

fn transpose(src: &[f32], dst: &mut [f32], w: usize, h: usize) {
    const BLOCK: usize = 16;
    for by in (0..h).step_by(BLOCK) {
        for bx in (0..w).step_by(BLOCK) {
            for y in by..(by + BLOCK).min(h) {
                for x in bx..(bx + BLOCK).min(w) {
                    dst[x * h + y] = src[y * w + x];
                }
            }
        }
    }
}

fn box_columns(src: &[f32], dst: &mut [f32], h: usize, r: f32, acc: &mut [f32], zero: &[f32]) {
    let w = acc.len();
    let p = r.floor() as usize;
    let f = r - p as f32;
    let k = 1.0 / (2.0 * r + 1.0);
    let row = |y: isize| if y < 0 || y >= h as isize { zero } else { &src[y as usize * w..(y as usize + 1) * w] };
    acc.fill(0.0);
    for y in 0..=p.min(h - 1) {
        for (a, v) in acc.iter_mut().zip(row(y as isize)) {
            *a += v;
        }
    }
    let p = p as isize;
    for (y, out) in dst.chunks_exact_mut(w).take(h).enumerate() {
        let y = y as isize;
        let (before, after, leaving) = (row(y - p - 1), row(y + p + 1), row(y - p));
        for ((((o, a), b), t), l) in out.iter_mut().zip(acc.iter_mut()).zip(before).zip(after).zip(leaving) {
            *o = (*a + f * (b + t)) * k;
            *a += t - l;
        }
    }
}

#[inline]
fn blend_px(p: &mut [u8; 4], rgb: [f32; 3], a: f32) {
    if a <= 0.0 {
        return;
    }
    let a = a.min(1.0);
    let inv = 1.0 - a;
    p[0] = (rgb[0] * 255.0 * a + p[0] as f32 * inv).round() as u8;
    p[1] = (rgb[1] * 255.0 * a + p[1] as f32 * inv).round() as u8;
    p[2] = (rgb[2] * 255.0 * a + p[2] as f32 * inv).round() as u8;
    p[3] = (255.0 * a + p[3] as f32 * inv).round() as u8;
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![0; w * h * 4],
        }
    }

    pub fn outline_only(&mut self, w: usize, h: usize) {
        self.w = w;
        self.h = h;
        self.px = Vec::new();
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        if self.w != w || self.h != h || self.px.len() != w * h * 4 {
            self.w = w;
            self.h = h;
            self.px = vec![0; w * h * 4];
        }
    }

    pub fn clear(&mut self) {
        self.px.fill(0);
    }

    pub fn fill_gradient(&mut self, top: Rgb, bottom: Rgb) {
        for y in 0..self.h {
            let t = if self.h > 1 { y as f32 / (self.h - 1) as f32 } else { 0.0 };
            let [r, g, b] = top.mix(bottom, t).to_u8();
            let row = &mut self.px[y * self.w * 4..(y + 1) * self.w * 4];
            for p in row.as_chunks_mut::<4>().0 {
                p[0] = r;
                p[1] = g;
                p[2] = b;
                p[3] = 255;
            }
        }
    }

    #[inline]
    fn blend(&mut self, x: usize, y: usize, rgb: [f32; 3], a: f32) {
        let i = (y * self.w + x) * 4;
        if let Some(p) = self.px.get_mut(i..i + 4).and_then(|p| p.as_mut_array::<4>()) {
            blend_px(p, rgb, a);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_alpha(
        &mut self,
        data: &[u8],
        w: usize,
        h: usize,
        x0: i32,
        y0: i32,
        clip: (i32, i32, i32, i32),
        (color, alpha): (Rgb, f32),
    ) {
        let (cx0, cy0, cx1, cy1) = clip;
        let c0 = (cx0.max(0) - x0).clamp(0, w as i32) as usize;
        let c1 = (cx1.min(self.w as i32) - x0).clamp(0, w as i32) as usize;
        let r0 = (cy0.max(0) - y0).clamp(0, h as i32) as usize;
        let r1 = (cy1.min(self.h as i32) - y0).clamp(0, h as i32) as usize;
        if c0 >= c1 {
            return;
        }
        let left = (x0 + c0 as i32) as usize;
        let a = (alpha.clamp(0.0, 1.0) * 256.0).round() as u32;
        let ink = [color.r, color.g, color.b, 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u32);
        for row in r0..r1 {
            let start = ((y0 + row as i32) as usize * self.w + left) * 4;
            let dst = &mut self.px[start..start + (c1 - c0) * 4];
            let src = &data[row * w + c0..row * w + c1];
            for (pixels, cover) in dst.chunks_mut(RUN * 4).zip(src.chunks(RUN)) {
                if cover.iter().fold(0, |any, m| any | m) == 0 {
                    continue;
                }
                for (p, &m) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(cover) {
                    let k = (m as u32 * a + 128) >> 8;
                    let keep = 255 - k;
                    *p = std::array::from_fn(|i| (((ink[i] * k + p[i] as u32 * keep + 128) * 257) >> 16) as u8);
                }
            }
        }
    }

    pub fn draw_tinted(&mut self, layer: &Mask, tint: &[u8], at: (i32, i32), clip: (i32, i32, i32, i32), (base, lit): (Rgb, Rgb)) {
        if tint.len() != layer.data.len() {
            return;
        }
        let (cx0, cy0, cx1, cy1) = clip;
        let (w, h, x0, y0) = (layer.w, layer.h, at.0 + layer.x, at.1 + layer.y);
        let c0 = (cx0.max(0) - x0).clamp(0, w as i32) as usize;
        let c1 = (cx1.min(self.w as i32) - x0).clamp(0, w as i32) as usize;
        let r0 = (cy0.max(0) - y0).clamp(0, h as i32) as usize;
        let r1 = (cy1.min(self.h as i32) - y0).clamp(0, h as i32) as usize;
        if c0 >= c1 {
            return;
        }
        let left = (x0 + c0 as i32) as usize;
        for row in r0..r1 {
            let start = ((y0 + row as i32) as usize * self.w + left) * 4;
            let dst = &mut self.px[start..start + (c1 - c0) * 4];
            let src = &layer.data[row * w + c0..row * w + c1];
            let lit_row = &tint[row * w + c0..row * w + c1];
            for ((p, &m), &t) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src).zip(lit_row) {
                if m != 0 {
                    let c = base.mix(lit, (t as f32 / m as f32).min(1.0));
                    blend_px(p, [c.r, c.g, c.b], m as f32 / 255.0);
                }
            }
        }
    }

    pub fn underlay(&mut self, shadow: f32, size: f32, outline: f32) {
        if (shadow <= 0.0 && outline <= 0.0) || self.w == 0 || self.h == 0 {
            return;
        }
        let (w, h) = (self.w, self.h);
        let alpha: Vec<u8> = self.px.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        let mut under = vec![0f32; w * h];
        if outline > 0.0 {
            let r = outline.ceil() as usize;
            let mut wide = vec![0u8; w * h];
            for y in 0..h {
                let row = &alpha[y * w..(y + 1) * w];
                for x in 0..w {
                    wide[y * w + x] = row[x.saturating_sub(r)..(x + r + 1).min(w)].iter().copied().max().unwrap_or(0);
                }
            }
            let mut tall = vec![0u8; w * h];
            for x in 0..w {
                for y in 0..h {
                    tall[y * w + x] = (y.saturating_sub(r)..(y + r + 1).min(h)).map(|yy| wide[yy * w + x]).max().unwrap_or(0);
                }
            }
            let soft = Mask { w, h, x: 0, y: 0, data: tall }.blurred(0.6);
            let k = outline.min(1.0);
            soft.each(w, h, 0, |i, v| under[i] = under[i].max(v * k));
        }
        if shadow > 0.0 {
            let blurred = Mask { w, h, x: 0, y: 0, data: alpha }.blurred((size * 0.12).max(1.0));
            let dy = (size * 0.06).round() as i32;
            let k = shadow.min(1.0) * 0.85;
            blurred.each(w, h, dy, |i, v| under[i] = 1.0 - (1.0 - under[i]) * (1.0 - v * k));
        }
        for (p, u) in self.px.as_chunks_mut::<4>().0.iter_mut().zip(&under) {
            if *u > 0.0 {
                let a = p[3] as f32 / 255.0;
                p[3] = ((a + u * (1.0 - a)) * 255.0).round().min(255.0) as u8;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn disc(&mut self, cx: f32, cy: f32, radius: f32, softness: f32, color: Rgb, alpha: f32, clip: (i32, i32, i32, i32)) {
        if radius <= 0.0 || alpha <= 0.0 {
            return;
        }
        let reach = radius + softness + 1.0;
        let (x0, x1) = ((cx - reach).floor() as i32, (cx + reach).ceil() as i32);
        let (y0, y1) = ((cy - reach).floor() as i32, (cy + reach).ceil() as i32);
        let rgb = [color.r, color.g, color.b];
        for y in y0.max(clip.1).max(0)..y1.min(clip.3).min(self.h as i32) {
            for x in x0.max(clip.0).max(0)..x1.min(clip.2).min(self.w as i32) {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let cover = if softness <= 0.5 {
                    (radius + 0.5 - d).clamp(0.0, 1.0)
                } else {
                    let t = ((d - radius) / softness).clamp(0.0, 1.0);
                    if d < radius { 1.0 } else { (1.0 - t) * (1.0 - t) }
                };
                self.blend(x as usize, y as usize, rgb, alpha * cover);
            }
        }
    }

    pub fn is_opaque(&self) -> bool {
        self.px.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
    }

    pub fn straight_rgba(&self) -> Vec<u8> {
        let mut out = self.px.clone();
        for p in out.as_chunks_mut::<4>().0 {
            let a = p[3];
            if a != 0 && a != 255 {
                let k = 255.0 / a as f32;
                p[0] = (p[0] as f32 * k).min(255.0) as u8;
                p[1] = (p[1] as f32 * k).min(255.0) as u8;
                p[2] = (p[2] as f32 * k).min(255.0) as u8;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strided_pass(src: &[f32], dst: &mut [f32], lines: usize, len: usize, line_step: usize, step: usize, r: f32) {
        let p = r.floor() as usize;
        let f = r - p as f32;
        let div = 2.0 * r + 1.0;
        for l in 0..lines {
            let base = l * line_step;
            let at = |i: usize| src[base + i * step];
            let mut acc = 0.0;
            for i in 0..=p.min(len - 1) {
                acc += at(i);
            }
            for x in 0..len {
                let mut edge = 0.0;
                if x > p {
                    edge += at(x - p - 1);
                }
                if x + p + 1 < len {
                    edge += at(x + p + 1);
                }
                dst[base + x * step] = (acc + f * edge) / div;
                if x + p + 1 < len {
                    acc += at(x + p + 1);
                }
                if x >= p {
                    acc -= at(x - p);
                }
            }
        }
    }

    #[test]
    fn column_passes_match_the_strided_blur() {
        let (w, h) = (37, 23);
        let src: Vec<f32> = (0..w * h).map(|i| ((i * 7919) % 256) as f32).collect();
        for r in [0.4f32, 1.0, 2.6, 5.3, 30.0] {
            let mut want = vec![0f32; w * h];
            let mut got = vec![0f32; w * h];
            strided_pass(&src, &mut want, w, h, 1, w, r);
            box_columns(&src, &mut got, h, r, &mut vec![0f32; w], &vec![0f32; w]);
            assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.01), "radius {r}");
        }
    }

    #[test]
    fn transposing_twice_restores_the_layer() {
        let (w, h) = (37, 23);
        let src: Vec<f32> = (0..w * h).map(|i| i as f32).collect();
        let (mut turned, mut back) = (vec![0f32; w * h], vec![0f32; w * h]);
        transpose(&src, &mut turned, w, h);
        assert_eq!(turned[1], src[w]);
        transpose(&turned, &mut back, h, w);
        assert_eq!(back, src);
    }

    #[test]
    fn cropped_blur_matches_blurring_the_whole_layer() {
        let mut m = Mask::new(-12, -9, 160, 70);
        for y in 20..44 {
            for x in 40..105 {
                m.data[y * 160 + x] = ((x * 31 + y * 17) % 256) as u8;
            }
        }
        for sigma in [0.3f32, 1.7, 4.2, 9.0] {
            let r = box_radius(sigma);
            let pad = (sigma * 3.0).ceil() as usize + 1;
            let (w, h) = (m.w + pad * 2, m.h + pad * 2);
            let mut buf = vec![0f32; w * h];
            for y in 0..m.h {
                for x in 0..m.w {
                    buf[(y + pad) * w + x + pad] = m.data[y * m.w + x] as f32;
                }
            }
            let mut tmp = vec![0f32; w * h];
            for _ in 0..3 {
                strided_pass(&buf, &mut tmp, h, w, w, 1, r);
                strided_pass(&tmp, &mut buf, w, h, 1, w, r);
            }
            let want: Vec<u8> = buf.iter().map(|v| v.round().clamp(0.0, 255.0) as u8).collect();
            let got = m.blurred(sigma);
            for y in 0..h {
                for x in 0..w {
                    let (gx, gy) = (x as i32 + m.x - pad as i32 - got.x, y as i32 + m.y - pad as i32 - got.y);
                    let inside = gx >= 0 && gy >= 0 && (gx as usize) < got.w && (gy as usize) < got.h;
                    let v = if inside { got.data[gy as usize * got.w + gx as usize] } else { 0 };
                    assert!(v.abs_diff(want[y * w + x]) <= 1, "sigma {sigma} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn blur_spreads_and_preserves_mass() {
        let mut m = Mask::new(0, 0, 9, 9);
        m.data[4 * 9 + 4] = 255;
        let b = m.blurred(3.0);
        let total: u32 = b.data.iter().map(|v| *v as u32).sum();
        assert!(total > 150 && total < 400);
        assert!(b.data.iter().filter(|v| **v > 0).count() > 9);
    }

    #[test]
    fn blur_widens_continuously() {
        let mut src = Mask::new(0, 0, 81, 81);
        for row in 0..81 {
            src.data[row * 81 + 40] = 255;
        }
        let mut last = 0.0;
        for step in 1..=40 {
            let sigma = step as f32 * 0.1;
            let b = src.blurred(sigma);
            let centre = 40.0 - b.x as f64;
            let (mut var, mut mass) = (0.0, 0.0);
            for (i, v) in b.data.iter().enumerate() {
                let x = (i % b.w) as f64 - centre;
                var += *v as f64 * x * x;
                mass += *v as f64;
            }
            let measured = (var / mass).sqrt();
            assert!(measured > last, "blur stopped growing at sigma {sigma}");
            if sigma >= 1.0 {
                assert!((measured - sigma as f64).abs() < 0.15 * sigma as f64, "sigma {sigma} measured {measured}");
            }
            last = measured;
        }
    }

    #[test]
    fn blends_over_transparent() {
        let mut c = Canvas::new(2, 1);
        c.draw_alpha(&[255, 128], 2, 1, 0, 0, (0, 0, 2, 1), (Rgb::WHITE, 1.0));
        assert_eq!(&c.px[0..4], &[255, 255, 255, 255]);
        let s = c.straight_rgba();
        assert_eq!(s[4], 255);
        assert!(s[7] > 120 && s[7] < 136);
    }
}
