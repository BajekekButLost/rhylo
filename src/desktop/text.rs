use std::collections::HashMap;
use std::ops::Range;

use cosmic_text::{Align, Attrs, Buffer, CacheKey, CacheKeyFlags, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap};
use etagere::{AtlasAllocator, size2};

const SANS: [&str; 13] = [
    "Inter",
    "Inter Variable",
    "Adwaita Sans",
    "Cantarell",
    "Noto Sans",
    "Ubuntu",
    "Roboto",
    "Open Sans",
    "Source Sans 3",
    "Liberation Sans",
    "DejaVu Sans",
    "Segoe UI",
    "Arial",
];

pub const UI_FAMILY: &str = "Poppins";

const BUNDLED: [&[u8]; 4] = [
    include_bytes!("../../assets/fonts/poppins/Poppins-Regular.ttf"),
    include_bytes!("../../assets/fonts/poppins/Poppins-Medium.ttf"),
    include_bytes!("../../assets/fonts/poppins/Poppins-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/poppins/Poppins-Bold.ttf"),
];

pub fn prefer_sans(system: &mut FontSystem) {
    let installed: std::collections::HashSet<String> = system
        .db()
        .faces()
        .flat_map(|f| f.families.iter().map(|(name, _)| name.clone()))
        .collect();
    if let Some(found) = SANS.iter().find(|f| installed.contains(**f)) {
        system.db_mut().set_sans_serif_family(*found);
    }
}

pub fn ui_family(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() { UI_FAMILY.to_string() } else { name.to_string() }
}

pub const ATLAS_W: u32 = 4096;
pub const ATLAS_H: u32 = 2048;

#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    pub key: CacheKey,
    pub x: f32,
    pub baseline: f32,
    pub advance: f32,
    pub start: usize,
    pub run: usize,
}

impl Glyph {
    pub fn place(&self, x: f32, y: f32) -> (CacheKey, f32, f32) {
        let k = self.key;
        let (key, gx, gy) = CacheKey::new(
            k.font_id,
            k.glyph_id,
            f32::from_bits(k.font_size_bits),
            (x + self.x, (y + self.baseline).round()),
            k.font_weight,
            k.flags,
        );
        (key, gx as f32, gy as f32)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Shaped {
    pub glyphs: Vec<Glyph>,
    pub width: f32,
    pub height: f32,
    pub lines: usize,
    pub line_height: f32,
    pub cap: f32,
}

impl Shaped {
    pub fn top_for_middle(&self, cy: f32) -> f32 {
        match self.glyphs.first() {
            Some(g) => cy + self.cap / 2.0 - g.baseline,
            None => cy - self.line_height / 2.0,
        }
    }

    pub fn glyphs_in(&self, range: Range<usize>) -> impl Iterator<Item = &Glyph> {
        self.glyphs.iter().filter(move |g| g.start >= range.start && g.start < range.end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    pub uv: [f32; 4],
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub color: bool,
}

struct Live {
    id: etagere::AllocId,
    seq: u64,
    size: (u32, u32),
    tile: Tile,
}

pub struct Atlas {
    alloc: AtlasAllocator,
    tiles: HashMap<(CacheKey, bool), Option<Tile>>,
    images: HashMap<(u64, u32), Option<Tile>>,
    live: HashMap<u64, Live>,
    pending: Vec<(u32, u32, u32, u32, Vec<u8>)>,
    pub generation: u64,
}

impl Default for Atlas {
    fn default() -> Self {
        Self {
            alloc: AtlasAllocator::new(size2(ATLAS_W as i32, ATLAS_H as i32)),
            tiles: HashMap::new(),
            images: HashMap::new(),
            live: HashMap::new(),
            pending: Vec::new(),
            generation: 0,
        }
    }
}

impl Atlas {
    fn allocate(&mut self, w: u32, h: u32) -> Option<etagere::Allocation> {
        match self.alloc.allocate(size2(w as i32 + 1, h as i32 + 1)) {
            Some(a) => Some(a),
            None => {
                self.alloc.clear();
                self.tiles.clear();
                self.images.clear();
                self.live.clear();
                self.pending.clear();
                self.generation += 1;
                self.alloc.allocate(size2(w as i32 + 1, h as i32 + 1))
            }
        }
    }

    fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let alloc = self.allocate(w, h)?;
        Some((alloc.rectangle.min.x as u32, alloc.rectangle.min.y as u32))
    }

    pub fn live(&mut self, key: u64, seq: u64, (w, h): (u32, u32), rgba: &[u8]) -> Option<Tile> {
        if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
            return None;
        }
        if let Some(l) = self.live.get(&key)
            && l.size == (w, h)
            && l.seq == seq
        {
            return Some(l.tile);
        }
        let reuse = self.live.get(&key).filter(|l| l.size == (w, h)).map(|l| (l.id, l.tile));
        let (id, tile) = match reuse {
            Some(found) => found,
            None => {
                if let Some(old) = self.live.remove(&key) {
                    self.alloc.deallocate(old.id);
                }
                let a = self.allocate(w + 2, h + 2)?;
                let (x, y) = (a.rectangle.min.x as u32, a.rectangle.min.y as u32);
                let tile = Tile {
                    uv: [(x + 1) as f32, (y + 1) as f32, (x + 1 + w) as f32, (y + 1 + h) as f32],
                    left: 0.0,
                    top: 0.0,
                    width: w as f32,
                    height: h as f32,
                    color: true,
                };
                (a.id, tile)
            }
        };
        let side = (w + 2, h + 2);
        let mut out = vec![0u8; (side.0 * side.1 * 4) as usize];
        for ty in 0..side.1 {
            let sy = ty.saturating_sub(1).min(h - 1);
            for tx in 0..side.0 {
                let sx = tx.saturating_sub(1).min(w - 1);
                let s = ((sy * w + sx) * 4) as usize;
                let o = ((ty * side.0 + tx) * 4) as usize;
                let a = rgba[s + 3] as u32;
                out[o] = (rgba[s] as u32 * a / 255) as u8;
                out[o + 1] = (rgba[s + 1] as u32 * a / 255) as u8;
                out[o + 2] = (rgba[s + 2] as u32 * a / 255) as u8;
                out[o + 3] = a as u8;
            }
        }
        self.pending.push((tile.uv[0] as u32 - 1, tile.uv[1] as u32 - 1, side.0, side.1, out));
        self.live.insert(key, Live { id, seq, size: (w, h), tile });
        Some(tile)
    }

    pub fn drop_live(&mut self, key: u64) {
        if let Some(old) = self.live.remove(&key) {
            self.alloc.deallocate(old.id);
        }
    }
}

pub struct Text {
    pub system: FontSystem,
    swash: SwashCache,
    pub atlas: Atlas,
    cache: HashMap<ShapeKey, Shaped>,
    uses: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ShapeKey {
    text: String,
    size: u32,
    weight: u16,
    family: String,
    width: Option<u32>,
    align: u8,
    line_height: u32,
    runs: Vec<(usize, u16, bool)>,
}

#[derive(Debug, Clone, Copy)]
pub struct Run<'a> {
    pub text: &'a str,
    pub weight: u16,
    pub mono: bool,
}

pub struct Style<'a> {
    pub size: f32,
    pub weight: u16,
    pub family: &'a str,
    pub width: Option<f32>,
    pub align: Align,
    pub line_height: f32,
}

impl<'a> Style<'a> {
    pub fn new(size: f32, weight: u16, family: &'a str) -> Self {
        Self {
            size,
            weight,
            family,
            width: None,
            align: Align::Left,
            line_height: 1.25,
        }
    }

    pub fn wrap(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

}

impl Text {
    pub fn new() -> Self {
        let mut system = FontSystem::new();
        for data in BUNDLED {
            system.db_mut().load_font_data(data.to_vec());
        }
        system.db_mut().load_font_data(super::icons::FONT.to_vec());
        prefer_sans(&mut system);
        Self {
            system,
            swash: SwashCache::new(),
            atlas: Atlas::default(),
            cache: HashMap::new(),
            uses: 0,
        }
    }

    pub fn shape(&mut self, text: &str, style: &Style) -> Shaped {
        self.shape_runs(&[Run { text, weight: style.weight, mono: false }], style)
    }

    pub fn shape_runs(&mut self, runs: &[Run], style: &Style) -> Shaped {
        let plain = runs.len() == 1 && runs[0].weight == style.weight && !runs[0].mono;
        let key = ShapeKey {
            text: runs.iter().map(|r| r.text).collect(),
            runs: if plain { Vec::new() } else { runs.iter().map(|r| (r.text.len(), r.weight, r.mono)).collect() },
            size: (style.size * 8.0).round() as u32,
            weight: style.weight,
            family: style.family.to_string(),
            width: style.width.map(|w| w.max(1.0).round() as u32),
            align: match style.align {
                Align::Left => 0,
                Align::Center => 1,
                Align::Right => 2,
                _ => 3,
            },
            line_height: (style.line_height * 100.0).round() as u32,
        };
        if let Some(s) = self.cache.get(&key) {
            return s.clone();
        }
        self.uses += 1;
        if self.cache.len() > 4000 {
            self.cache.clear();
        }
        let shaped = shape(&mut self.system, runs, style);
        self.cache.insert(key, shaped.clone());
        shaped
    }

    pub fn tile(&mut self, key: CacheKey, effects: bool) -> Option<Tile> {
        if let Some(t) = self.atlas.tiles.get(&(key, effects)) {
            return *t;
        }
        let tile = self.raster(key, effects);
        self.atlas.tiles.insert((key, effects), tile);
        tile
    }

    fn raster(&mut self, key: CacheKey, effects: bool) -> Option<Tile> {
        let img = self.swash.get_image(&mut self.system, key).as_ref()?;
        let (w, h) = (img.placement.width as usize, img.placement.height as usize);
        if w == 0 || h == 0 {
            return None;
        }
        let size = f32::from_bits(key.font_size_bits);
        let color = matches!(img.content, SwashContent::Color);
        let pad = if effects && !color { ((size * 0.42).ceil() as usize).clamp(2, 28) } else { 1 };
        let (pw, ph) = (w + pad * 2, h + pad * 2);
        let mut cover = vec![0f32; pw * ph];
        let mut rgba = vec![0u8; pw * ph * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y + pad) * pw + x + pad;
                match img.content {
                    SwashContent::Mask => cover[i] = img.data[y * w + x] as f32 / 255.0,
                    SwashContent::SubpixelMask => cover[i] = img.data[(y * w + x) * 4 + 1] as f32 / 255.0,
                    SwashContent::Color => {
                        let p = &img.data[(y * w + x) * 4..(y * w + x) * 4 + 4];
                        let a = p[3] as f32 / 255.0;
                        rgba[i * 4] = (p[0] as f32 * a).round() as u8;
                        rgba[i * 4 + 1] = (p[1] as f32 * a).round() as u8;
                        rgba[i * 4 + 2] = (p[2] as f32 * a).round() as u8;
                        rgba[i * 4 + 3] = p[3];
                    }
                }
            }
        }
        if !color {
            let (soft, wide) = if effects {
                (blur(&cover, pw, ph, size * 0.05), blur(&cover, pw, ph, size * 0.14))
            } else {
                (cover.clone(), cover.clone())
            };
            for i in 0..pw * ph {
                rgba[i * 4] = (wide[i].min(1.0) * 255.0).round() as u8;
                rgba[i * 4 + 1] = (soft[i].min(1.0) * 255.0).round() as u8;
                rgba[i * 4 + 2] = 0;
                rgba[i * 4 + 3] = (cover[i] * 255.0).round() as u8;
            }
        }
        let (x, y) = self.atlas.place(pw as u32, ph as u32)?;
        self.atlas.pending.push((x, y, pw as u32, ph as u32, rgba));
        Some(Tile {
            uv: [x as f32, y as f32, (x + pw as u32) as f32, (y + ph as u32) as f32],
            left: img.placement.left as f32 - pad as f32,
            top: img.placement.top as f32 + pad as f32,
            width: pw as f32,
            height: ph as f32,
            color,
        })
    }

    pub fn picture(&mut self, id: u64, size: u32, source: &image::RgbaImage) -> Option<Tile> {
        let size = size.clamp(1, source.width().max(1) * 2);
        if let Some(t) = self.atlas.images.get(&(id, size)) {
            return *t;
        }
        let scaled = image::imageops::resize(source, size, size, image::imageops::FilterType::Lanczos3);
        let side = size + 2;
        let mut rgba = vec![0u8; (side * side * 4) as usize];
        for (x, y, p) in scaled.enumerate_pixels() {
            let i = (((y + 1) * side + x + 1) * 4) as usize;
            let a = p[3] as f32 / 255.0;
            rgba[i] = (p[0] as f32 * a).round() as u8;
            rgba[i + 1] = (p[1] as f32 * a).round() as u8;
            rgba[i + 2] = (p[2] as f32 * a).round() as u8;
            rgba[i + 3] = p[3];
        }
        let tile = self.atlas.place(side, side).map(|(x, y)| {
            self.atlas.pending.push((x, y, side, side, rgba));
            Tile {
                uv: [(x + 1) as f32, (y + 1) as f32, (x + 1 + size) as f32, (y + 1 + size) as f32],
                left: 0.0,
                top: 0.0,
                width: size as f32,
                height: size as f32,
                color: true,
            }
        });
        self.atlas.images.insert((id, size), tile);
        tile
    }

    pub fn take_uploads(&mut self) -> Vec<(u32, u32, u32, u32, Vec<u8>)> {
        std::mem::take(&mut self.atlas.pending)
    }
}

pub fn family(name: &str) -> Family<'_> {
    if name.trim().is_empty() {
        Family::SansSerif
    } else {
        Family::Name(name.trim())
    }
}

fn shape(system: &mut FontSystem, runs: &[Run], style: &Style) -> Shaped {
    let line_height = style.size * style.line_height;
    let mut buffer = Buffer::new(system, Metrics::new(style.size, line_height));
    buffer.set_size(style.width.map(|w| w.max(style.size)), None);
    buffer.set_wrap(if style.width.is_some() { Wrap::WordOrGlyph } else { Wrap::None });
    let attrs = Attrs::new().family(family(style.family)).weight(Weight(style.weight));
    if let [run] = runs
        && run.weight == style.weight
        && !run.mono
    {
        buffer.set_text(run.text, &attrs, Shaping::Advanced, Some(style.align));
    } else {
        let spans = runs.iter().enumerate().map(|(i, r)| {
            let face = if r.mono { Family::Monospace } else { family(style.family) };
            (r.text, attrs.clone().family(face).weight(Weight(r.weight)).metadata(i))
        });
        buffer.set_rich_text(spans, &attrs, Shaping::Advanced, Some(style.align));
    }
    buffer.shape_until_scroll(system, false);
    let mut out = Shaped {
        line_height,
        ..Default::default()
    };
    let mut first = None;
    for (line, run) in buffer.layout_runs().enumerate() {
        out.height = out.height.max(run.line_top + run.line_height);
        out.width = out.width.max(run.line_w);
        out.lines = line + 1;
        for g in run.glyphs {
            first.get_or_insert((g.font_id, g.font_weight, g.font_size));
            let (key, _, _) = CacheKey::new(
                g.font_id,
                g.glyph_id,
                g.font_size,
                (0.0, 0.0),
                g.font_weight,
                g.cache_key_flags | CacheKeyFlags::DISABLE_HINTING,
            );
            out.glyphs.push(Glyph {
                key,
                x: g.x + g.font_size * g.x_offset,
                baseline: run.line_y - g.font_size * g.y_offset,
                advance: g.w,
                start: g.start,
                run: g.metadata,
            });
        }
    }
    if out.lines == 0 {
        out.height = line_height;
    }
    out.cap = first
        .and_then(|(id, weight, size)| system.get_font(id, weight).map(|f| f.as_swash().metrics(&[]).scale(size).cap_height))
        .filter(|c| *c > 0.0)
        .unwrap_or(style.size * 0.7);
    if style.width.is_some() && style.align != Align::Left {
        out.width = style.width.unwrap_or(out.width);
    }
    out
}

fn blur(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    if sigma < 0.5 {
        return src.to_vec();
    }
    let r = ((sigma * 3.0_f32.sqrt()).round() as usize).max(1);
    let mut a = src.to_vec();
    let mut b = vec![0f32; src.len()];
    for _ in 0..3 {
        box_pass(&a, &mut b, w, h, r, true);
        box_pass(&b, &mut a, w, h, r, false);
    }
    a
}

fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| if horizontal { line * w + i } else { i * w + line };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let mut sum = 0.0;
        for i in 0..=r.min(len - 1) {
            sum += src[at(line, i)];
        }
        for i in 0..len {
            dst[at(line, i)] = sum * norm;
            let add = i + r + 1;
            if add < len {
                sum += src[at(line, add)];
            }
            if i >= r {
                sum -= src[at(line, i - r)];
            }
        }
    }
}
