#[cfg(test)]
pub mod bench;
pub mod ink;
pub mod raster;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use cosmic_text::{Align, Attrs, Buffer, CacheKey, CacheKeyFlags, Family, FontSystem, LayoutGlyph, Metrics, Shaping, SubpixelBin, SwashCache, SwashContent, Weight, Wrap};
use ratatui::layout::Rect;

use self::ink::{Ink, Pen, Ramp};
use self::raster::{Canvas, Mask};
use super::effects::{self, EdgeWord, bloom, spring};
use super::interlude::{InterludeSpace, travel};
use super::lineanim::LineAnims;
use super::scroll::{ScrollInput, Scroller};
use super::{FrameInfo, FrameInput, Mark, TextAlign, push_px_hit};
use crate::config::ClickSeek;
use crate::anim::{Rgb, Spring, lerp, physical};
use crate::config::{Alignment, Background, SyllableSpacing, VisualStyle};
use crate::lyrics::process::{self, ItemKind, Prepared, State, WordSpan};
use crate::lyrics::{LyricLine, SyncKind, VocalGroup};

const RASTER_STEP: f32 = 0.05;
const BLUR_KEY_SCALE: f32 = 100.0;
const SUBPIXEL_STEPS: f32 = 4.0;
const MASK_TTL_SECS: f64 = 2.0;
const BLUR_STEPS: f32 = 4.0;
const MIN_GLOW: f32 = 0.02;
const WARM_LINES: usize = 8;
pub const BLEED_CELLS: u16 = 1;
const MARK_ASCENT: f32 = 0.86;
const MARK_DESCENT: f32 = 0.14;
const HOVER_SHARE: f64 = 0.4;

pub struct Fonts {
    pub system: FontSystem,
    pub swash: SwashCache,
}

pub fn load_fonts() -> Fonts {
    Fonts {
        system: FontSystem::new(),
        swash: SwashCache::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PartKind {
    Lead,
    Bg(usize),
    Roman { bg: Option<usize>, timed: bool },
    Translation,
}

#[derive(Debug, Clone)]
struct PGlyph {
    glyph: LayoutGlyph,
    baseline: f32,
    syl: usize,
    word: usize,
    letter: usize,
    letter_in_syl: usize,
    blank: bool,
}

#[derive(Debug, Clone)]
struct Part {
    kind: PartKind,
    background: bool,
    size: f32,
    top: f32,
    height: f32,
    x: f32,
    anchor_x: f32,
    glyphs: Vec<PGlyph>,
    syl_boxes: Vec<(f32, f32)>,
    syl_letters: Vec<usize>,
    syl_words: Vec<usize>,
    syl_rows: Vec<f32>,
    word_letters: Vec<usize>,
}

impl Part {
    fn syllable_chain(&self, spacing: SyllableSpacing, scale: impl Fn(usize) -> f32) -> Vec<(f32, f32)> {
        let n = self.syl_boxes.len();
        let mut out: Vec<(f32, f32)> = (0..n).map(|i| (0.0, scale(i))).collect();
        if spacing == SyllableSpacing::Separate {
            for (k, o) in out.iter_mut().enumerate() {
                let (x0, x1) = self.syl_boxes[k];
                if x0 <= x1 {
                    o.0 = (x0 + x1) / 2.0 * (1.0 - o.1);
                }
            }
            return out;
        }
        let mut i = 0;
        while i < n {
            let mut j = i + 1;
            while j < n && self.syl_words.get(j) == self.syl_words.get(i) && self.syl_rows[j] == self.syl_rows[i] {
                j += 1;
            }
            let mut seg: Vec<usize> = (i..j).filter(|&k| self.syl_boxes[k].0 <= self.syl_boxes[k].1).collect();
            seg.sort_by(|a, b| self.syl_boxes[*a].0.total_cmp(&self.syl_boxes[*b].0));
            if let Some(&first) = seg.first() {
                let lo = self.syl_boxes[first].0;
                let hi = seg.iter().map(|&k| self.syl_boxes[k].1).fold(f32::MIN, f32::max);
                let extent = |pos: usize| {
                    let k = seg[pos];
                    let end = seg.get(pos + 1).map(|&nk| self.syl_boxes[nk].0).unwrap_or(hi);
                    (end - self.syl_boxes[k].0).max(0.0)
                };
                let total: f32 = (0..seg.len()).map(|pos| extent(pos) * out[seg[pos]].1).sum();
                let mut cursor = (lo + hi) / 2.0 - total / 2.0;
                for (pos, &k) in seg.iter().enumerate() {
                    let s = out[k].1;
                    out[k].0 = cursor - self.syl_boxes[k].0 * s;
                    cursor += extent(pos) * s;
                }
            }
            i = j;
        }
        out
    }
}

#[derive(Debug, Clone)]
struct PBlock {
    item: usize,
    top: f32,
    height: f32,
    parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq)]
struct LayoutKey {
    prepared: usize,
    width: u32,
    size: u32,
    family: String,
    weight: u16,
    romanization: bool,
    translation: bool,
    background: bool,
    align: TextAlign,
    bloom: bool,
    spacing: SyllableSpacing,
    leading: Option<u32>,
    tracking: u32,
    italic: bool,
}

struct PLayout {
    key: LayoutKey,
    blocks: Vec<PBlock>,
    item_tops: Vec<f64>,
    items_end: f64,
    total: f32,
    credits_top: f32,
    content_w: f32,
}

#[derive(Clone, Copy)]
struct SylAnim {
    scale: Spring,
    lift: Spring,
    glow: Spring,
}

impl SylAnim {
    fn new() -> Self {
        Self::at(effects::SPLINES.word_scale.at(0.0), effects::SPLINES.word_lift.at(0.0), 0.0)
    }

    fn letter() -> Self {
        Self::at(effects::SPLINES.letter_scale.at(0.0), effects::SPLINES.letter_lift.at(0.0), 0.0)
    }

    fn at(scale: f64, lift: f64, glow: f64) -> Self {
        Self {
            scale: Spring::new(scale, 0.88, 0.64),
            lift: Spring::new(lift, 1.45, 0.4),
            glow: Spring::new(glow, 1.18, 0.56),
        }
    }

    fn drive(&mut self, scale: f64, lift: f64, glow: f64, dt: f64) -> bool {
        self.scale.set_goal(scale);
        self.lift.set_goal(lift);
        self.glow.set_goal(glow);
        self.scale.step(dt);
        self.lift.step(dt);
        self.glow.step(dt);
        self.scale.is_settled() && self.lift.is_settled() && self.glow.is_settled()
    }
}

type AnimKey = (usize, PartKind, usize);
type HitBox = (f32, f32, f32, f64);
type LetterKey = (usize, PartKind, usize, usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MaskKey {
    block: usize,
    part: usize,
    blur: u16,
    idle: bool,
    sub_x: u8,
    sub_y: u8,
}

fn line_metrics(bloom: bool, size: f32, leading: Option<f32>) -> (f32, f32) {
    let base = if bloom { bloom::LEADING as f32 } else { 1.22 };
    let lead = leading.unwrap_or(base);
    let gap = if bloom { size * bloom::LINE_SPACING as f32 } else { size * 0.6 };
    (gap * lead / base, lead)
}

pub fn line_pitch(style: VisualStyle, size: f32, leading: Option<f32>) -> (f32, f32) {
    let (gap, lead) = line_metrics(style == VisualStyle::Flow, size, leading);
    (size * lead + gap, gap)
}

fn split_subpixel(v: f32) -> (i32, u8) {
    let steps = (v * SUBPIXEL_STEPS).round();
    let whole = (steps / SUBPIXEL_STEPS).floor();
    (whole as i32, (steps - whole * SUBPIXEL_STEPS) as u8)
}

pub struct PixelFrame {
    pub info: FrameInfo,
    pub credits_y: Option<f32>,
    pub content_x: f32,
}

pub struct PixelRenderer {
    pub fonts: Fonts,
    pub canvas: Canvas,
    layout: Option<PLayout>,
    scroller: Scroller,
    height: Option<f32>,
    space: InterludeSpace,
    masks: HashMap<MaskKey, (Mask, f64)>,
    glows: HashMap<CacheKey, Mask>,
    anims: HashMap<AnimKey, SylAnim>,
    letters: HashMap<LetterKey, SylAnim>,
    lines: LineAnims,
    springs_settled: HashMap<usize, bool>,
    unsung: HashMap<usize, u64>,
    prepared_id: usize,
    frame: u64,
    face: (f32, bool),
    ink: Option<Ink>,
    rests: HashMap<(usize, usize, bool), Arc<[RestGlyph]>>,
    warmed: Option<usize>,
}

fn push_glued(text: &mut String, syllable: &str) {
    let edge = |c: char| c.is_whitespace() || c == '\u{200b}';
    let core = syllable.trim_matches(edge);
    let lead = &syllable[..syllable.len() - syllable.trim_start_matches(edge).len()];
    let tail = &syllable[lead.len() + core.len()..];
    text.push_str(lead);
    let mut joined = String::new();
    let mut words = core.split_whitespace();
    if let Some(first) = words.next() {
        joined.push_str(first);
    }
    for w in words {
        joined.push('\u{a0}');
        joined.push_str(w);
    }
    let joined = joined.replace('\u{200b}', &WORD_JOINER.to_string());
    let mut last = 0;
    for (at, _) in unicode_linebreak::linebreaks(&joined) {
        if at == 0 || at >= joined.len() {
            continue;
        }
        text.push_str(&joined[last..at]);
        text.push(WORD_JOINER);
        last = at;
    }
    text.push_str(&joined[last..]);
    text.push_str(tail);
}

pub const WORD_JOINER: char = '\u{2060}';

pub fn group_text(group: &VocalGroup, roman: bool, glue: bool) -> (String, Vec<Range<usize>>) {
    let mut text = String::new();
    let mut ranges = Vec::new();
    let n = group.syllables.len();
    for (i, s) in group.syllables.iter().enumerate() {
        let (t, part) = if roman {
            match &s.roman {
                Some(r) => (r.as_str(), s.roman_part_of_word),
                None => (s.text.as_str(), s.part_of_word),
            }
        } else {
            (s.text.as_str(), s.part_of_word)
        };
        let start = text.len();
        if glue {
            push_glued(&mut text, t);
        } else {
            text.push_str(t);
        }
        ranges.push(start..text.len());
        if !part && i + 1 < n {
            text.push(' ');
        }
    }
    (text, ranges)
}

type RestGlyph = (LayoutGlyph, (f32, f32), f32);
type Glow = (CacheKey, i32, i32, f32, f32);

enum Paper<'a> {
    Mask {
        layer: &'a mut Mask,
        tint: Option<&'a mut Mask>,
        glows: &'a mut Vec<Glow>,
    },
    Ink {
        at: (f32, f32),
        sigma: f32,
        glow_radius: f32,
        glow_seen: f32,
    },
}

fn pen_for(glyph: &LayoutGlyph, origin: (f32, f32), scale: f32) -> Pen {
    let raster = ((scale / RASTER_STEP).round() * RASTER_STEP).max(RASTER_STEP);
    let x = origin.0 + glyph.font_size * glyph.x_offset * scale;
    let y = origin.1 + (glyph.y - glyph.font_size * glyph.y_offset) * scale;
    let (mut key, _, _) = CacheKey::new(glyph.font_id, glyph.glyph_id, glyph.font_size * raster, (0.0, 0.0), glyph.font_weight, glyph.cache_key_flags | CacheKeyFlags::DISABLE_HINTING);
    key.x_bin = SubpixelBin::new(x).1;
    key.y_bin = SubpixelBin::new(-y).1;
    Pen { key, at: (x, y), k: scale / raster }
}

fn part_group(kind: PartKind, line: &LyricLine) -> Option<&VocalGroup> {
    match kind {
        PartKind::Lead | PartKind::Roman { timed: true, .. } => Some(&line.lead),
        PartKind::Bg(i) => line.background.get(i),
        _ => None,
    }
}

fn glyph_times(part: &Part, group: Option<&VocalGroup>, seek: ClickSeek, kind: SyncKind, start: f64) -> Vec<f64> {
    let Some(group) = group.filter(|_| seek == ClickSeek::Words && kind == SyncKind::Syllable) else {
        return vec![start; part.glyphs.len()];
    };
    let mut first: HashMap<(i32, usize), f64> = HashMap::new();
    for g in part.glyphs.iter().filter(|g| !g.blank) {
        let t = group.syllables.get(g.syl).map(|s| s.start).unwrap_or(start);
        let e = first.entry((g.baseline as i32, g.word)).or_insert(t);
        *e = e.min(t);
    }
    part.glyphs.iter().map(|g| first.get(&(g.baseline as i32, g.word)).copied().unwrap_or(start)).collect()
}

fn edge_rows(part: &Part, group: &VocalGroup, words: &[WordSpan]) -> HashMap<i32, Vec<EdgeWord>> {
    let mut rows: HashMap<i32, Vec<EdgeWord>> = HashMap::new();
    for w in words {
        let mut s = w.syllables.start;
        while s < w.syllables.end {
            let row = part.syl_rows[s];
            let mut e = s + 1;
            while e < w.syllables.end && part.syl_rows[e] == row {
                e += 1;
            }
            let (x_lo, x_hi) = part.syl_boxes[s..e]
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), b| (lo.min(b.0), hi.max(b.1)));
            if x_lo <= x_hi {
                let syl = &group.syllables[s..e];
                rows.entry(row as i32).or_default().push(EdgeWord {
                    x: x_lo as f64,
                    w: (x_hi - x_lo) as f64,
                    start: syl[0].start,
                    end: syl[syl.len() - 1].end,
                    letters: syl.iter().map(|s| process::letter_count(&s.text)).sum(),
                });
            }
            s = e;
        }
    }
    for ws in rows.values_mut() {
        ws.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    }
    rows
}

fn scale_about(p: (f32, f32), pivot: (f32, f32), s: f32) -> (f32, f32) {
    (pivot.0 + (p.0 - pivot.0) * s, pivot.1 + (p.1 - pivot.1) * s)
}

#[derive(Debug, Clone, Copy)]
struct Zoom {
    k: f32,
    tx: f32,
    ty: f32,
}

impl Zoom {
    const NONE: Zoom = Zoom { k: 1.0, tx: 0.0, ty: 0.0 };

    fn about(pivot: (f32, f32), k: f32) -> Zoom {
        Zoom { k, tx: pivot.0 * (1.0 - k), ty: pivot.1 * (1.0 - k) }
    }

    fn then(self, outer: Zoom) -> Zoom {
        Zoom {
            k: self.k * outer.k,
            tx: outer.k * self.tx + outer.tx,
            ty: outer.k * self.ty + outer.ty,
        }
    }

    fn apply(self, p: (f32, f32)) -> (f32, f32) {
        (self.k * p.0 + self.tx, self.k * p.1 + self.ty)
    }
}

fn flow_zoom(part: &Part, block_height: f32, active: f32, offset: (f32, f32)) -> Zoom {
    let k = lerp(bloom::DESELECTED_SCALE, 1.0, active as f64) as f32;
    let line = Zoom::about((part.anchor_x + offset.0, block_height / 2.0 + offset.1), k);
    if matches!(part.kind, PartKind::Bg(_)) {
        let k = lerp(bloom::BG_DESELECTED_SCALE, 1.0, active as f64) as f32;
        Zoom::about((part.anchor_x + offset.0, part.top + part.height / 2.0 + offset.1), k).then(line)
    } else {
        line
    }
}

fn bloom_lift(tau: f64) -> f64 {
    effects::spring_step(tau, bloom::LIFT_SPRING)
}

struct ShapeSpec<'a> {
    text: &'a str,
    ranges: &'a [Range<usize>],
    words_of_syl: &'a [usize],
    size: f32,
    width: f32,
    align: Align,
    family: &'a str,
    weight: u16,
    leading: f32,
    tracking: f32,
    italic: bool,
}

fn shape(fonts: &mut Fonts, spec: ShapeSpec) -> (Vec<PGlyph>, f32) {
    let mut buffer = Buffer::new(&mut fonts.system, Metrics::new(spec.size, spec.size * spec.leading));
    buffer.set_size(Some(spec.width.max(spec.size * 2.0)), None);
    buffer.set_wrap(Wrap::WordOrGlyph);
    let family = if spec.family.trim().is_empty() {
        Family::SansSerif
    } else {
        Family::Name(spec.family.trim())
    };
    let mut attrs = Attrs::new().family(family).weight(Weight(spec.weight));
    if spec.tracking != 0.0 {
        attrs = attrs.letter_spacing(spec.tracking);
    }
    if spec.italic {
        attrs = attrs.style(cosmic_text::Style::Italic);
    }
    buffer.set_text(spec.text, &attrs, Shaping::Advanced, Some(spec.align));
    buffer.shape_until_scroll(&mut fonts.system, false);
    let mut glyphs = Vec::new();
    let mut height: f32 = 0.0;
    for run in buffer.layout_runs() {
        height = height.max(run.line_top + run.line_height);
        for g in run.glyphs {
            let syl = spec
                .ranges
                .iter()
                .position(|r| g.start >= r.start && g.start < r.end)
                .or_else(|| spec.ranges.iter().rposition(|r| r.start <= g.start))
                .unwrap_or(0);
            let blank = spec.text[g.start..g.end.min(spec.text.len())]
                .chars()
                .all(|c| c.is_whitespace() || c == WORD_JOINER || c == '\u{200b}');
            glyphs.push(PGlyph {
                glyph: g.clone(),
                baseline: run.line_y,
                syl,
                word: spec.words_of_syl.get(syl).copied().unwrap_or(0),
                letter: 0,
                letter_in_syl: 0,
                blank,
            });
        }
    }
    (glyphs, height.max(spec.size * spec.leading))
}

impl PixelRenderer {
    pub fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            canvas: Canvas::new(1, 1),
            layout: None,
            scroller: Scroller::default(),
            height: None,
            space: InterludeSpace::default(),
            masks: HashMap::new(),
            glows: HashMap::new(),
            anims: HashMap::new(),
            letters: HashMap::new(),
            lines: LineAnims::default(),
            springs_settled: HashMap::new(),
            unsung: HashMap::new(),
            prepared_id: 0,
            frame: 0,
            face: (0.0, false),
            ink: None,
            rests: HashMap::new(),
            warmed: None,
        }
    }

    pub fn use_ink(&mut self, on: bool) {
        if on == self.ink.is_some() {
            return;
        }
        self.ink = on.then(Ink::new);
        self.warmed = None;
        self.masks.clear();
        self.glows.clear();
    }

    pub fn ink(&mut self) -> Option<&mut Ink> {
        self.ink.as_mut()
    }

    pub fn reset(&mut self) {
        self.layout = None;
        self.masks.clear();
        self.rests.clear();
        self.warmed = None;
        self.clear_springs();
        self.lines.reset();
        self.scroller.reset();
        self.space.reset();
    }

    fn clear_springs(&mut self) {
        self.anims.clear();
        self.letters.clear();
        self.springs_settled.clear();
        self.unsung.clear();
    }

    fn forget_block(&mut self, bi: usize) {
        if self.springs_settled.remove(&bi).is_some() {
            self.anims.retain(|k, _| k.0 != bi);
            self.letters.retain(|k, _| k.0 != bi);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_part(
        &mut self,
        kind: PartKind,
        group: &VocalGroup,
        sync: SyncKind,
        roman: bool,
        size: f32,
        width: f32,
        x: f32,
        align: Align,
        family: &str,
        weight: u16,
        leading: f32,
    ) -> Part {
        let (text, ranges) = group_text(group, roman, group.keeps_syllables_whole(sync));
        let words = process::words(group);
        let mut words_of_syl = vec![0usize; group.syllables.len()];
        for (wi, w) in words.iter().enumerate() {
            for s in w.syllables.clone() {
                words_of_syl[s] = wi;
            }
        }
        let (mut glyphs, height) = shape(
            &mut self.fonts,
            ShapeSpec {
                text: &text,
                ranges: &ranges,
                words_of_syl: &words_of_syl,
                size,
                width,
                align,
                family,
                weight,
                leading,
                tracking: self.face.0,
                italic: self.face.1,
            },
        );
        let mut syl_boxes = vec![(f32::MAX, f32::MIN); group.syllables.len().max(1)];
        let mut syl_letters = vec![0usize; group.syllables.len().max(1)];
        let mut syl_rows = vec![f32::NAN; group.syllables.len().max(1)];
        let mut word_letters = vec![0usize; words.len().max(1)];
        for g in glyphs.iter_mut() {
            if g.blank {
                continue;
            }
            let si = g.syl.min(syl_boxes.len() - 1);
            if syl_rows[si].is_nan() {
                syl_rows[si] = g.baseline;
            }
            let b = &mut syl_boxes[si];
            b.0 = b.0.min(g.glyph.x);
            b.1 = b.1.max(g.glyph.x + g.glyph.w);
            g.letter_in_syl = syl_letters[si];
            syl_letters[si] += 1;
            let wl = g.word.min(word_letters.len() - 1);
            g.letter = word_letters[wl];
            word_letters[wl] += 1;
        }
        let mut known = syl_rows.iter().copied().find(|r| !r.is_nan()).unwrap_or(0.0);
        for r in syl_rows.iter_mut() {
            if r.is_nan() {
                *r = known;
            } else {
                known = *r;
            }
        }
        Part {
            kind,
            background: matches!(kind, PartKind::Bg(_)),
            size,
            top: 0.0,
            height,
            x,
            anchor_x: match align {
                Align::Center => x + width / 2.0,
                Align::Right | Align::End => x + width,
                _ => x,
            },
            glyphs,
            syl_boxes,
            syl_letters,
            syl_words: words_of_syl,
            syl_rows,
            word_letters,
        }
    }

    fn build_layout(&mut self, prepared: &Prepared, key: LayoutKey, content_w: f32, input: &FrameInput) {
        let size = key.size as f32;
        let has_duets = prepared.lyrics.lines.iter().any(|l| l.opposite);
        let inset = if key.bloom {
            content_w * (1.0 - bloom::GROUP_WIDTH as f32)
        } else if has_duets && key.align != TextAlign::Center {
            content_w * 0.15
        } else {
            0.0
        };
        let width = content_w - inset;
        let (gap, leading) = line_metrics(key.bloom, size, key.leading.map(f32::from_bits));
        let bg_size = if key.bloom { bloom::BG_FONT as f32 } else { 0.72 };
        let family = key.family.clone();
        let weight = key.weight;
        self.face = (f32::from_bits(key.tracking), key.italic);
        let mut blocks = Vec::new();
        let mut item_tops = Vec::new();
        let mut top = 0.0f32;
        for (idx, item) in prepared.items.iter().enumerate() {
            let (align, x) = match (key.align, item.opposite) {
                (TextAlign::Center, _) => (Align::Center, inset / 2.0),
                (TextAlign::Left, true) | (TextAlign::Right, false) => (Align::Right, inset),
                (TextAlign::Left, false) | (TextAlign::Right, true) => (Align::Left, 0.0),
            };
            let mut parts = Vec::new();
            let mut height;
            match item.kind {
                ItemKind::Interlude { .. } => {
                    height = if key.bloom { size * bloom::BREAK_HEIGHT as f32 } else { size * 0.9 };
                }
                ItemKind::Line(li) => {
                    let line = prepared.lyrics.lines[li].clone();
                    let mut y = 0.0;
                    let mut last_gap = 0.0;
                    let mut push = |p: Part, parts: &mut Vec<Part>, gap_after: f32| {
                        let mut p = p;
                        p.top = y;
                        y += p.height + gap_after;
                        last_gap = gap_after;
                        parts.push(p);
                    };
                    let lead_size = if line.background_only { size * bg_size } else { size };
                    let mut lead = self.build_part(PartKind::Lead, &line.lead, prepared.lyrics.kind, false, lead_size, width, x, align, &family, weight, leading);
                    lead.background = line.background_only;
                    let has_roman = key.romanization && (line.lead.syllables.iter().any(|s| s.roman.is_some()) || line.lead.roman.is_some());
                    let bg_gap = if key.bloom && key.background && !line.background.is_empty() { size * bloom::BG_TOP_SPACING as f32 } else { size * 0.08 };
                    push(lead, &mut parts, if has_roman { size * 0.08 } else { bg_gap });
                    if has_roman {
                        let timed = line.lead.syllables.iter().any(|s| s.roman.is_some()) && prepared.lyrics.kind == SyncKind::Syllable;
                        let group = if timed {
                            line.lead.clone()
                        } else {
                            VocalGroup::single(line.lead.roman_text().unwrap_or_default(), line.start, line.end)
                        };
                        let p = self.build_part(PartKind::Roman { bg: None, timed }, &group, prepared.lyrics.kind, timed, size * 0.62, width, x, align, &family, weight, leading);
                        push(p, &mut parts, bg_gap);
                    }
                    if key.background {
                        for (bi, bg) in line.background.iter().enumerate() {
                            let p = self.build_part(PartKind::Bg(bi), bg, prepared.lyrics.kind, false, size * bg_size, width, x, align, &family, weight, leading);
                            push(p, &mut parts, size * 0.06);
                        }
                    }
                    if key.translation
                        && let Some(tr) = &line.lead.translation
                    {
                        let g = VocalGroup::single(tr.clone(), line.start, line.end);
                        let p = self.build_part(PartKind::Translation, &g, prepared.lyrics.kind, false, size * 0.58, width, x, align, &family, 400, leading);
                        push(p, &mut parts, 0.0);
                    }
                    height = if key.bloom { y - last_gap } else { y };
                }
            }
            if height <= 0.0 {
                height = size;
            }
            item_tops.push(top as f64);
            blocks.push(PBlock {
                item: idx,
                top,
                height,
                parts,
            });
            top += height + gap;
        }
        let _ = input;
        self.layout = Some(PLayout {
            key,
            blocks,
            item_tops,
            items_end: top as f64,
            credits_top: top + size * 0.4,
            total: top + size * 3.0,
            content_w,
        });
        self.masks.clear();
        self.glows.clear();
        self.rests.clear();
        self.warmed = None;
        self.clear_springs();
        self.lines.reset();
    }

    fn layer_for(&self, bi: usize) -> Option<Mask> {
        let layout = self.layout.as_ref()?;
        let block = layout.blocks.get(bi)?;
        let size = block.parts.first().map(|p| p.size).unwrap_or(16.0);
        let pad = (size * 0.6) as i32;
        Some(Mask::new(
            -pad,
            -pad,
            (layout.content_w as i32 + pad * 2) as usize,
            (block.height as i32 + pad * 2) as usize,
        ))
    }

    fn part_mask(&mut self, key: MaskKey, input: &FrameInput) -> Option<&mut Mask> {
        let MaskKey { block: bi, part: pi, blur, idle, sub_x, sub_y } = key;
        let (fx, fy) = (sub_x as f32 / SUBPIXEL_STEPS, sub_y as f32 / SUBPIXEL_STEPS);
        if !self.masks.contains_key(&key) && blur > 0 {
            let blurred = self.part_mask(MaskKey { blur: 0, ..key }, input)?.blurred(blur as f32 / BLUR_KEY_SCALE);
            self.masks.insert(key, (blurred, input.wall));
        }
        if !self.masks.contains_key(&key) {
            let mut mask = self.layer_for(bi)?;
            for (glyph, origin, scale) in self.rest_glyphs((bi, pi), idle, input, (fx, fy))? {
                self.stamp_glyph(&mut mask, &glyph, origin, scale, |_| 1.0);
            }
            self.masks.insert(key, (mask, input.wall));
        }
        self.masks.get_mut(&key).map(|(m, used)| {
            *used = input.wall;
            m
        })
    }

    fn rest_glyphs(&self, (bi, pi): (usize, usize), idle: bool, input: &FrameInput, (fx, fy): (f32, f32)) -> Option<Vec<RestGlyph>> {
        let block = self.layout.as_ref()?.blocks.get(bi)?;
        let part = block.parts.get(pi)?;
        let line = match input.prepared.items.get(block.item)?.kind {
            ItemKind::Line(li) => input.prepared.lyrics.lines.get(li),
            _ => None,
        };
        let group = line.and_then(|line| part_group(part.kind, line));
        let springs = group.filter(|_| idle && input.style() == VisualStyle::Rise && input.prepared.lyrics.kind == SyncKind::Syllable);
        let rest_scale = effects::SPLINES.word_scale.at(0.0) as f32;
        let chain = part.syllable_chain(input.appearance.syllable_spacing, |_| rest_scale);
        let zoom = if input.style() == VisualStyle::Flow && input.prepared.lyrics.kind != SyncKind::Static {
            flow_zoom(part, block.height, 0.0, (fx, fy))
        } else {
            Zoom::NONE
        };
        let place = |g: &PGlyph| {
            let baseline = part.top + g.baseline;
            let (origin, scale) = if let Some(group) = springs {
                let si = g.syl.min(group.syllables.len() - 1);
                let mut origin = (part.x + g.glyph.x, baseline);
                let mut scale = rest_scale;
                let mut lift = effects::SPLINES.word_lift.at(0.0) as f32;
                if input.appearance.emphasis
                    && !matches!(part.kind, PartKind::Roman { .. })
                    && process::spring_emphasis(&group.syllables[si])
                {
                    let ls = effects::SPLINES.letter_scale.at(0.0) as f32;
                    let letter_pivot = (origin.0 + g.glyph.w / 2.0, baseline);
                    origin = scale_about(origin, letter_pivot, ls);
                    scale *= ls;
                    lift += 2.0 * effects::SPLINES.letter_lift.at(0.0) as f32;
                }
                let (a, s) = chain[si.min(chain.len() - 1)];
                ((part.x + a + (origin.0 - part.x) * s, origin.1 + lift * part.size), scale)
            } else {
                ((part.x + g.glyph.x, baseline), 1.0)
            };
            (g.glyph.clone(), zoom.apply((origin.0 + fx, origin.1 + fy)), scale * zoom.k)
        };
        Some(part.glyphs.iter().filter(|g| !g.blank).map(place).collect())
    }

    fn ink_rest(&mut self, (bi, pi): (usize, usize), idle: bool, input: &FrameInput, (at, sigma, alpha): ((f32, f32), f32, f32)) {
        let glyphs = match self.rests.get(&(bi, pi, idle)) {
            Some(g) => g.clone(),
            None => {
                let Some(g) = self.rest_glyphs((bi, pi), idle, input, (0.0, 0.0)) else { return };
                let g: Arc<[RestGlyph]> = g.into();
                self.rests.insert((bi, pi, idle), g.clone());
                g
            }
        };
        let Some(ink) = self.ink.as_mut() else { return };
        for (glyph, origin, scale) in glyphs.iter() {
            let pen = pen_for(glyph, (origin.0 + at.0, origin.1 + at.1), *scale);
            ink.glyph(&mut self.fonts, pen, sigma, [alpha; 3], [0.0; 2], Ramp::flat(0.0));
        }
    }

    fn warm_ahead(&mut self, input: &FrameInput, target: usize) {
        if self.warmed == Some(target) {
            return;
        }
        self.warmed = Some(target);
        let Some(layout) = self.layout.as_ref() else { return };
        let ahead: Vec<(usize, usize)> = layout
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| (target..target + WARM_LINES).contains(&b.item))
            .flat_map(|(bi, b)| (0..b.parts.len()).map(move |pi| (bi, pi)))
            .collect();
        for at in ahead {
            let Some(glyphs) = self.rest_glyphs(at, true, input, (0.0, 0.0)) else { continue };
            let Some(ink) = self.ink.as_mut() else { return };
            for (glyph, origin, scale) in &glyphs {
                ink.queue(pen_for(glyph, *origin, *scale).key);
            }
        }
    }

    fn stamp_glyph(&mut self, layer: &mut Mask, glyph: &LayoutGlyph, origin: (f32, f32), scale: f32, mut shade: impl FnMut(i32) -> f32) -> Option<(CacheKey, i32, i32)> {
        self.stamp_lit(layer, None, glyph, origin, scale, move |x| (shade(x), 0.0))
    }

    #[allow(clippy::too_many_arguments)]
    fn lay(&mut self, paper: &mut Paper, glyph: &LayoutGlyph, origin: (f32, f32), scale: f32, ramp: Ramp, tone: impl Fn(f32) -> (f32, f32), (glow, glow_size): (f32, f32)) {
        match paper {
            Paper::Mask { layer, tint, glows } => {
                let placed = self.stamp_lit(layer, tint.as_deref_mut(), glyph, origin, scale, |x| tone(ramp.value(x as f32)));
                if glow > MIN_GLOW
                    && let Some((key, gx, gy)) = placed
                {
                    glows.push((key, gx, gy, glow, glow_size));
                }
            }
            Paper::Ink { at, sigma, glow_radius, glow_seen } => {
                let Some(ink) = self.ink.as_mut() else { return };
                let pen = pen_for(glyph, (origin.0 + at.0, origin.1 + at.1), scale);
                let (start, middle, end) = (tone(0.0), tone(0.5), tone(1.0));
                ink.glyph(&mut self.fonts, pen, *sigma, [start.0, middle.0, end.0], [start.1, end.1], ramp.moved(at.0));
                let amount = (glow * 0.45 * *glow_seen).min(1.0);
                if glow > MIN_GLOW && amount > 0.0 {
                    ink.glow(&mut self.fonts, pen, (glow_size * *glow_radius).max(2.4), amount);
                }
            }
        }
    }

    fn stamp_lit(&mut self, layer: &mut Mask, tint: Option<&mut Mask>, glyph: &LayoutGlyph, origin: (f32, f32), scale: f32, shade: impl FnMut(i32) -> (f32, f32)) -> Option<(CacheKey, i32, i32)> {
        let Pen { key: cache_key, at: (pen_x, pen_y), k } = pen_for(glyph, origin, scale);
        let img = self.fonts.swash.get_image(&mut self.fonts.system, cache_key).as_ref()?;
        let (w, h) = (img.placement.width as usize, img.placement.height as usize);
        let anchor_x = pen_x - cache_key.x_bin.as_float() * k;
        let anchor_y = pen_y + cache_key.y_bin.as_float() * k;
        let left = anchor_x + img.placement.left as f32 * k;
        let top = anchor_y - img.placement.top as f32 * k;
        match img.content {
            SwashContent::Mask => layer.stamp_pair(tint, &img.data, w, h, (left, top, k), shade),
            SwashContent::SubpixelMask => {
                let a: Vec<u8> = img.data.as_chunks::<4>().0.iter().map(|p| p[1]).collect();
                layer.stamp_pair(tint, &a, w, h, (left, top, k), shade)
            }
            SwashContent::Color => {
                let a: Vec<u8> = img.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
                layer.stamp_pair(tint, &a, w, h, (left, top, k), shade)
            }
        }
        Some((cache_key, anchor_x.round() as i32, anchor_y.round() as i32))
    }

    fn glow_mask(&mut self, key: CacheKey, radius: f32) -> Option<Mask> {
        if let Some(m) = self.glows.get(&key) {
            return Some(m.clone());
        }
        let img = self.fonts.swash.get_image(&mut self.fonts.system, key).as_ref()?;
        let (w, h) = (img.placement.width as usize, img.placement.height as usize);
        let alpha: Vec<u8> = match img.content {
            SwashContent::Mask => img.data.clone(),
            _ => img.data.as_chunks::<4>().0.iter().map(|p| p[3].max(p[1])).collect(),
        };
        let m = Mask {
            w,
            h,
            x: img.placement.left,
            y: -img.placement.top,
            data: alpha,
        }
        .blurred(radius);
        if self.glows.len() > 4096 {
            self.glows.clear();
        }
        self.glows.insert(key, m.clone());
        Some(m)
    }

    fn content_extent(&self, input: &FrameInput, lyrics: Rect, x0: f32, cw: f32, ch: f32) -> f32 {
        let Some(l) = self.layout.as_ref() else { return 0.0 };
        let col = (x0 / cw).round() as u16;
        let width = (lyrics.x + lyrics.width).saturating_sub(col + 2);
        let rows = crate::render::cell::layout::credit_rows(
            &input.prepared.lyrics.credits,
            width,
            crate::render::cell::layout::Align::Left,
            input.appearance.show_header,
            input.credit_source,
        )
        .len();
        if rows > 0 {
            (l.credits_top / ch).ceil() * ch + rows as f32 * ch
        } else {
            l.blocks.last().map(|b| b.top + b.height).unwrap_or(0.0)
        }
    }

    pub fn render(&mut self, input: &FrameInput, prepared_id: usize, screen: Rect, lyrics: Rect, cell: (f32, f32)) -> PixelFrame {
        let frame = self.draw(input, prepared_id, screen, lyrics, cell);
        if self.ink.as_mut().is_some_and(Ink::overflowed) {
            self.warmed = None;
            return self.draw(&FrameInput { dt: 0.0, ..*input }, prepared_id, screen, lyrics, cell);
        }
        frame
    }

    fn draw(&mut self, input: &FrameInput, prepared_id: usize, screen: Rect, lyrics: Rect, cell: (f32, f32)) -> PixelFrame {
        let (cw, ch) = cell;
        let w = ((screen.width + BLEED_CELLS) as f32 * cw).round().max(1.0) as usize;
        let h = ((screen.height + BLEED_CELLS) as f32 * ch).round().max(1.0) as usize;
        let inked = self.ink.is_some();
        if inked {
            self.canvas.outline_only(w, h);
        } else {
            self.canvas.resize(w, h);
            if input.theme.paint != Background::None {
                self.canvas.fill_gradient(input.theme.bg_top, input.theme.bg_bottom);
            } else {
                self.canvas.clear();
            }
        }
        let mut info = FrameInfo::default();
        self.frame += 1;
        if prepared_id != self.prepared_id {
            self.prepared_id = prepared_id;
            self.reset();
        }
        let lx = lyrics.x as f32 * cw;
        let ly = lyrics.y as f32 * ch;
        let lw = lyrics.width as f32 * cw;
        let lh = lyrics.height as f32 * ch;
        let look = input.look;
        let (x0, content_w) = match look.padding {
            Some(pad) => {
                let pad = pad.clamp(0.0, lw * 0.45);
                (lx + pad, (lw - pad * 2.0).max(cw))
            }
            None => {
                let margin_cells = (lyrics.width / 12).clamp(2, 8);
                let content_cells = lyrics.width.saturating_sub(margin_cells * 2).min(100);
                (lx + ((lyrics.width - content_cells) / 2) as f32 * cw, content_cells as f32 * cw)
            }
        };
        let clip = (lx as i32, ly as i32, (lx + lw) as i32, (ly + lh) as i32);
        let style = input.style();
        let size = (input.appearance.font_scale * ch).round().max(8.0);
        let align = look.align.unwrap_or(if input.appearance.alignment == Alignment::Center { TextAlign::Center } else { TextAlign::Left });
        let key = LayoutKey {
            prepared: prepared_id,
            width: content_w as u32,
            size: size as u32,
            family: input.appearance.font_family.clone(),
            weight: input.appearance.font_weight,
            romanization: input.lyrics.romanization,
            translation: input.lyrics.translation,
            background: input.lyrics.background_vocals,
            align,
            bloom: style == VisualStyle::Flow,
            spacing: input.appearance.syllable_spacing,
            leading: look.line_height.map(f32::to_bits),
            tracking: look.letter_spacing.to_bits(),
            italic: look.italic,
        };
        if self.layout.as_ref().is_none_or(|l| l.key != key) {
            self.build_layout(input.prepared, key, content_w, input);
            self.scroller.reset();
            self.space.reset();
        }
        if let Some(ink) = self.ink.as_mut() {
            ink.begin(size);
        }
        let prepared = input.prepared;
        let kind = prepared.lyrics.kind;
        let t = if style == VisualStyle::Flow { input.t - bloom::CLOCK_LAG } else { input.t };
        let anchor_in = |height: f32, item: usize| match look.focus {
            Some(f) => {
                let tall = |item: usize| self.layout.as_ref().and_then(|l| l.blocks.get(item)).map_or(size, |b| b.height);
                let bh = match item.checked_sub(1).filter(|i| matches!(prepared.items[*i].kind, ItemKind::Interlude { .. })) {
                    Some(opening) => tall(item).max(tall(opening)),
                    None => tall(item),
                };
                ((height - bh).max(0.0) * f.clamp(0.0, 1.0)) as f64
            }
            None => (height * 0.4) as f64,
        };
        let motion = input.scroll_motion();
        let (target, silence) = input.scroll_target(t, &motion, |from, to| {
            let moved = self.layout.as_ref().map_or(0.0, |l| travel(prepared, &l.item_tops, input.lyrics.reserve_interlude_space, from, to));
            moved + anchor_in(lh, from) - anchor_in(lh, to)
        });
        let anchor = anchor_in(lh, target);
        let resized = self.height.replace(lh).filter(|old| *old != lh).map(|old| anchor_in(old, target) - anchor);
        if let Some(by) = resized
            && !input.follow.manual
            && kind != SyncKind::Static
        {
            self.scroller.shift(by);
        }
        let (total, credits_top) = {
            let l = self.layout.as_ref().unwrap();
            (l.total, l.credits_top)
        };
        let mut spacing = {
            let l = self.layout.as_ref().unwrap();
            self.space.settle(prepared, &l.item_tops, l.items_end, t, target, input.wall, input.lyrics.reserve_interlude_space)
        };
        let item_tops = spacing.tops.clone();
        let auto_desired = if kind == SyncKind::Static {
            let extent = self.content_extent(input, lyrics, x0, cw, ch);
            input.unsynced_offset(extent as f64, total.max(extent) as f64, lh as f64, ch as f64)
        } else {
            item_tops.get(target).copied().unwrap_or(0.0) - anchor
        };
        let manual = input.follow.manual;
        let desired = if manual { input.follow.offset * ch as f64 } else { auto_desired };
        self.scroller.update(ScrollInput {
            now: input.wall,
            dt: input.dt,
            desired,
            target,
            tops: &item_tops,
            motion,
            silence,
            viewport: lh as f64,
            unit_px: 1.0,
            manual,
            direct: input.follow.direct,
        });
        if self.scroller.jumped() {
            self.space.snap();
        }
        self.space.show(&mut spacing, input.wall);
        let base = self.scroller.base();
        info.base = if manual { input.follow.offset } else { auto_desired / ch as f64 };
        info.total = (total as f64 - spacing.hidden_total()) / ch as f64;
        info.viewport = lh as f64 / ch as f64;
        info.target = (kind != SyncKind::Static).then_some(target);
        if input.follow.manual {
            let probe = base + anchor;
            info.cursor_item = item_tops
                .iter()
                .enumerate()
                .filter(|(i, _)| spacing.is_open(*i))
                .min_by(|a, b| (a.1 - probe).abs().partial_cmp(&(b.1 - probe).abs()).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i);
        }

        let contrast = input.appearance.contrast;
        let text = input.theme.text;
        let glow_color = input.look.glow.unwrap_or(if style == VisualStyle::Flow { text } else { input.theme.accent.mix(Rgb::WHITE, 0.45) });
        let mut animating = self.scroller.is_animating() || self.space.is_animating();
        let block_count = self.layout.as_ref().map(|l| l.blocks.len()).unwrap_or(0);
        self.lines.tune((style == VisualStyle::Flow).then(|| physical(bloom::LINE_CHANGE_SPRING)));
        self.lines.begin_frame();
        for bi in 0..block_count {
            let (item_idx, btop, bheight) = {
                let b = &self.layout.as_ref().unwrap().blocks[bi];
                (b.item, b.top, b.height)
            };
            let y = ly + (btop as f64 - spacing.shift(item_idx) - base + self.scroller.item_offset(item_idx, input.wall)) as f32;
            if y > ly + lh + size || y + bheight < ly - size {
                continue;
            }
            let it = prepared.items[item_idx];
            let state = if kind == SyncKind::Static { State::Active } else { process::state(t, it.start, it.end) };
            let distance = item_idx.abs_diff(target);
            if let ItemKind::Interlude { start, end } = it.kind {
                if state == State::Active && spacing.has_room(item_idx) {
                    let dots = if style == VisualStyle::Flow { effects::bloom_dots(t, start, end) } else { effects::spring_dots(t, start, end) };
                    let spacing = size * 0.62;
                    let r0 = size * 0.17;
                    let total_w = spacing * 2.0;
                    let bx = match (align, it.opposite) {
                        (TextAlign::Center, _) => x0 + content_w / 2.0 - total_w / 2.0,
                        (TextAlign::Left, true) | (TextAlign::Right, false) => x0 + content_w - total_w - r0 * 2.0,
                        _ => x0 + r0,
                    };
                    let cy = y + size * 0.45;
                    for (i, d) in dots.iter().enumerate() {
                        let cx = bx + spacing + (i as f32 - 1.0) * spacing * d.spread as f32;
                        let r = r0 * d.scale as f32;
                        let dy = d.lift as f32 * size;
                        let alpha = if style == VisualStyle::Flow { d.opacity as f32 } else { (d.opacity * (0.55 + 0.4 * d.fill)) as f32 };
                        let halo = if input.appearance.glow && d.glow > 0.01 { (d.glow * 0.35) as f32 * alpha } else { 0.0 };
                        if let Some(ink) = self.ink.as_mut() {
                            ink.disc((cx, cy + dy), r, r * 1.6, halo, ink::HALO);
                            ink.disc((cx, cy + dy), r, 0.0, alpha * 0.9, ink::DISC);
                            continue;
                        }
                        if halo > 0.0 {
                            self.canvas.disc(cx, cy + dy, r, r * 1.6, glow_color, halo, clip);
                        }
                        self.canvas.disc(cx, cy + dy, r, 0.0, text, alpha * 0.9, clip);
                    }
                }
                continue;
            }
            let ItemKind::Line(li) = it.kind else { continue };
            let part_count = self.layout.as_ref().unwrap().blocks[bi].parts.len();
            let mut hovered = false;
            if input.scroll.click_seek != ClickSeek::Off && kind != SyncKind::Static {
                let line = &prepared.lyrics.lines[li];
                let parts = &self.layout.as_ref().unwrap().blocks[bi].parts;
                let clip_rows = (lyrics.y, lyrics.y + lyrics.height);
                let rest_scale = effects::SPLINES.word_scale.at(0.0) as f32;
                for part in parts {
                    let group = part_group(part.kind, line);
                    let times = glyph_times(part, group, input.scroll.click_seek, kind, it.start);
                    hovered |= input.hover.iter().any(|(h, k)| *k > 0.0 && times.contains(h));
                    hovered |= style == VisualStyle::Flow && input.press.is_some_and(|(h, _)| times.contains(&h));
                    let chain = if style == VisualStyle::Rise && kind == SyncKind::Syllable && group.is_some() {
                        let anims = &self.anims;
                        part.syllable_chain(input.appearance.syllable_spacing, |si| {
                            anims
                                .get(&(bi, part.kind, si))
                                .map(|a| a.scale.position as f32)
                                .unwrap_or(if state == State::Sung { 1.0 } else { rest_scale })
                        })
                    } else {
                        Vec::new()
                    };
                    let mut boxes: HashMap<(i32, u64), HitBox> = HashMap::new();
                    for (g, time) in part.glyphs.iter().zip(&times).filter(|(g, _)| !g.blank) {
                        let key = (g.baseline as i32, time.to_bits());
                        let (a, s) = chain.get(g.syl.min(chain.len().saturating_sub(1))).copied().unwrap_or((0.0, 1.0));
                        let gx0 = x0 + part.x + a + g.glyph.x * s;
                        let gx1 = gx0 + g.glyph.w * s;
                        let by = y + part.top + g.baseline;
                        let e = boxes.entry(key).or_insert((gx0, by, gx1, *time));
                        e.0 = e.0.min(gx0);
                        e.2 = e.2.max(gx1);
                    }
                    let em = part.size;
                    for (_, (a, by, c, time)) in boxes {
                        push_px_hit(&mut info.hits, (a, by - em * 0.85, c, by + em * 0.25), (cw, ch), clip_rows, time);
                        info.marks.push(Mark { x0: a, y0: by - em * MARK_ASCENT, x1: c, y1: by + em * MARK_DESCENT, time });
                    }
                }
            }
            let static_kind = kind == SyncKind::Static;
            let blur_target = if input.appearance.depth_dimming && !manual && !static_kind && state != State::Active {
                distance.min(5) as f64 * 0.03 * size as f64
            } else {
                0.0
            };
            let active_target = if !static_kind && state == State::Active { 1.0 } else { 0.0 };
            let look = self.lines.step(item_idx, active_target, blur_target, input.dt);
            let line = &prepared.lyrics.lines[li];
            let bloom_settling = style == VisualStyle::Flow && state == State::Sung && t - line.full_end() < 1.5;
            let springs_busy = !self.springs_settled.get(&bi).copied().unwrap_or(true);
            let refocusing = !look.settled && state != State::Active && look.active < 0.001;
            let live = !static_kind && (state == State::Active || (!look.settled && !refocusing) || springs_busy || bloom_settling);
            let fade = if input.appearance.fade_previous && !manual && state == State::Sung && item_idx < target {
                1.0 - ((t - it.end) / 0.4).clamp(0.0, 1.0) as f32
            } else {
                1.0
            };
            let (ix, sub_x) = split_subpixel(x0);
            let (iy, sub_y) = split_subpixel(y);
            if live || hovered {
                animating |= live;
                let block = LiveBlock {
                    bi,
                    li,
                    start: it.start,
                    state,
                    t,
                    height: bheight,
                    active: look.active as f32,
                    blur: look.depth as f32,
                    fade,
                    ix,
                    iy,
                    fx: if inked { 0.0 } else { sub_x as f32 / SUBPIXEL_STEPS },
                    fy: if inked { 0.0 } else { sub_y as f32 / SUBPIXEL_STEPS },
                    clip,
                    glow_color,
                };
                let settled = if inked { self.ink_live_block(input, &block, (x0, y)) } else { self.draw_live_block(input, &block) };
                self.springs_settled.insert(bi, settled);
                continue;
            }
            self.forget_block(bi);
            animating |= refocusing;
            if state == State::NotSung {
                self.unsung.insert(bi, self.frame);
            }
            let rest = if state == State::Active { State::NotSung } else { state };
            let depth = look.depth.max(0.0) as f32;
            let depth = if look.settled { depth } else { (depth * BLUR_STEPS).round() / BLUR_STEPS };
            let blur = (depth * BLUR_KEY_SCALE).round() as u16;
            let idle = state == State::NotSung;
            for pi in 0..part_count {
                let alpha = {
                    let part = &self.layout.as_ref().unwrap().blocks[bi].parts[pi];
                    (rest_alpha(input, rest, part, line, t) * fade * contrast * input.look.inactive.clamp(0.0, 1.0)).clamp(0.0, 1.0)
                };
                if alpha <= 0.01 {
                    continue;
                }
                if inked {
                    self.ink_rest((bi, pi), idle, input, ((x0, y), look.depth.max(0.0) as f32, alpha));
                    continue;
                }
                let key = MaskKey { block: bi, part: pi, blur, idle, sub_x, sub_y };
                if let Some(mask) = self.part_mask(key, input) {
                    let (mw, mh, mx, my) = (mask.w, mask.h, mask.x, mask.y);
                    let data = std::mem::take(&mut mask.data);
                    self.canvas.draw_alpha(&data, mw, mh, ix + mx, iy + my, clip, (text, alpha));
                    if let Some((mask, _)) = self.masks.get_mut(&key) {
                        mask.data = data;
                    }
                }
            }
        }
        if inked {
            self.warm_ahead(input, target);
            if let Some(ink) = self.ink.as_mut() {
                ink.warm(&mut self.fonts);
                ink.glow_color = glow_color;
                animating |= ink.rough;
            }
        } else if input.theme.paint == Background::None {
            self.canvas.underlay(look.shadow, size, look.outline);
        }
        self.masks.retain(|_, (_, used)| input.wall - *used <= MASK_TTL_SECS);
        info.animating = animating;
        let last = item_tops.len().checked_sub(1);
        let credits_offset = last.map(|last| self.scroller.item_offset(last, input.wall)).unwrap_or(0.0);
        let credits_y = ly + (credits_top as f64 - spacing.shift(usize::MAX) - base + credits_offset) as f32;
        let snap = last
            .filter(|_| !inked)
            .and_then(|last| self.layout.as_ref()?.blocks.iter().rev().find(|b| b.item == last).map(|b| (last, b.top)))
            .map(|(last, top)| {
                let y = ly + (top as f64 - spacing.shift(last) - base + credits_offset) as f32;
                let (whole, sub) = split_subpixel(y);
                whole as f32 + sub as f32 / SUBPIXEL_STEPS - y
            })
            .unwrap_or(0.0);
        PixelFrame {
            info,
            credits_y: Some(credits_y + snap).filter(|cy| *cy < ly + lh),
            content_x: x0,
        }
    }

    fn ink_live_block(&mut self, input: &FrameInput, block: &LiveBlock, at: (f32, f32)) -> bool {
        let parts = self.layout.as_ref().unwrap().blocks[block.bi].parts.clone();
        let (glow_radius, visible) = glow_look(input.style(), &parts, block);
        let mut paper = Paper::Ink {
            at,
            sigma: block.blur,
            glow_radius,
            glow_seen: if input.appearance.glow { visible } else { 0.0 },
        };
        let mut settled = true;
        for part in &parts {
            settled &= self.render_part(input, part, block, &mut paper);
        }
        settled
    }

    fn draw_live_block(&mut self, input: &FrameInput, block: &LiveBlock) -> bool {
        let parts = self.layout.as_ref().unwrap().blocks[block.bi].parts.clone();
        let Some(mut layer) = self.layer_for(block.bi) else { return true };
        let mut tint = input.look.highlight.map(|_| layer.clone());
        let mut glows: Vec<Glow> = Vec::new();
        let mut settled = true;
        let mut paper = Paper::Mask {
            layer: &mut layer,
            tint: tint.as_mut(),
            glows: &mut glows,
        };
        for part in &parts {
            settled &= self.render_part(input, part, block, &mut paper);
        }
        if input.appearance.glow && !glows.is_empty() {
            let (radius, visible) = glow_look(input.style(), &parts, block);
            for (key, gx, gy, g, gsize) in glows {
                if let Some(m) = self.glow_mask(key, (gsize * radius).max(2.4)) {
                    let a = (g * 0.45 * visible).min(1.0);
                    self.canvas.draw_alpha(
                        &m.data,
                        m.w,
                        m.h,
                        block.ix + gx + m.x,
                        block.iy + gy + m.y,
                        block.clip,
                        (block.glow_color, a),
                    );
                }
            }
        }
        let text = input.theme.text;
        let (layer, tint) = if block.blur > 0.05 { (layer.blurred(block.blur), tint.map(|t| t.blurred_like(block.blur, &layer))) } else { (layer, tint) };
        if let (Some(tint), Some(lit)) = (tint.as_ref(), input.look.highlight) {
            self.canvas.draw_tinted(&layer, &tint.data, (block.ix, block.iy), block.clip, (text, lit));
            return settled;
        }
        self.canvas.draw_alpha(
            &layer.data,
            layer.w,
            layer.h,
            block.ix + layer.x,
            block.iy + layer.y,
            block.clip,
            (text, 1.0),
        );
        settled
    }

    fn render_part(
        &mut self,
        input: &FrameInput,
        part: &Part,
        block: &LiveBlock,
        paper: &mut Paper,
    ) -> bool {
        let inactive = input.look.inactive.clamp(0.0, 1.0);
        let lights = !matches!(part.kind, PartKind::Translation | PartKind::Roman { timed: false, .. });
        let held = if lights && input.style() == VisualStyle::Flow && block.state == State::Sung && input.prepared.lyrics.kind != SyncKind::Static {
            1.0 - effects::bloom_sung_dim(block.t - input.prepared.lyrics.lines[block.li].full_end()) as f32
        } else {
            0.0
        };
        let lit_by = block.active;
        let dim = move |a: f32, lit: f32| {
            let lit = (lit * lit_by + held * (1.0 - lit_by)).clamp(0.0, 1.0);
            (a * (inactive + (1.0 - inactive) * lit), lit)
        };
        let prepared = input.prepared;
        let kind = prepared.lyrics.kind;
        let style = input.style();
        let contrast = input.appearance.contrast;
        let line = &prepared.lyrics.lines[block.li];
        let (bi, state, t) = (block.bi, block.state, block.t);
        let size = part.size;
        let background = part.background;
        let rest_state = if state == State::Active { State::NotSung } else { state };
        let rest = rest_alpha(input, rest_state, part, line, t);
        let roman_k = if matches!(part.kind, PartKind::Roman { timed: true, .. }) { 0.82 } else { 1.0 };
        let (active, fade) = (block.active, block.fade);
        let mix = move |act: f32| ((rest + (act * roman_k - rest) * active) * contrast * fade).clamp(0.0, 1.0);
        let press = input.press.filter(|_| style == VisualStyle::Flow);
        let times = if input.hover.is_empty() && press.is_none() {
            Vec::new()
        } else {
            glyph_times(part, part_group(part.kind, line), input.scroll.click_seek, kind, block.start)
        };
        let hover_of = |gi: usize| {
            times.get(gi).map_or(0.0, |t| input.hover.iter().filter(|(h, _)| h == t).map(|(_, k)| *k).fold(0.0, f32::max))
        };
        let tone = hover_tone(style, background) * contrast;
        let raise = move |a: f32, k: f32| a + (tone * fade - a).max(0.0) * k;
        let px = part.x + block.fx;
        let py = part.top + block.fy;
        let zoom = if style == VisualStyle::Flow && kind != SyncKind::Static {
            flow_zoom(part, block.height, block.active, (block.fx, block.fy))
        } else {
            Zoom::NONE
        };
        let pressed = press.and_then(|(at, amount)| {
            let (lo, hi) = part
                .glyphs
                .iter()
                .zip(&times)
                .filter(|(g, t)| !g.blank && **t == at)
                .fold(((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)), |(lo, hi), (g, _)| {
                    let (x, y) = (px + g.glyph.x, py + g.baseline);
                    ((lo.0.min(x), lo.1.min(y - size * MARK_ASCENT)), (hi.0.max(x + g.glyph.w), hi.1.max(y + size * MARK_DESCENT)))
                });
            (lo.0 <= hi.0).then(|| {
                let k = 1.0 + (bloom::TOUCH_DOWN_SCALE - 1.0) * amount;
                (at, Zoom::about(((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0), k).then(zoom))
            })
        });
        let zoom_of = |gi: usize| match pressed {
            Some((at, z)) if times.get(gi) == Some(&at) => z,
            _ => zoom,
        };

        let Some(group) = part_group(part.kind, line).filter(|_| kind == SyncKind::Syllable) else {
            let (act, lit) = match (part.kind, kind, style) {
                (PartKind::Translation | PartKind::Roman { .. }, _, _) => (0.62, 0.0),
                (_, SyncKind::Line, VisualStyle::Flow) => {
                    let tone = effects::bloom_line_tone(t, line.start, line.end);
                    (lerp(bloom::UNLIT as f64, bloom::LIT as f64, tone) as f32, tone as f32)
                }
                (_, SyncKind::Line, VisualStyle::Rise) => {
                    let p = process::progress(t, line.start, line.end);
                    (lerp(spring::LINE_UNLIT as f64, spring::ACTIVE_LIT as f64, p) as f32, p as f32)
                }
                _ => (0.6, 0.0),
            };
            let glow = if kind == SyncKind::Line && style == VisualStyle::Rise {
                effects::SPLINES.line_glow.at(process::progress(t, line.start, line.end)) as f32 * 0.4 * active
            } else {
                0.0
            };
            let alpha = mix(act);
            for (gi, g) in part.glyphs.iter().enumerate().filter(|(_, g)| !g.blank) {
                let shade = dim(raise(alpha, hover_of(gi)), lit);
                let z = zoom_of(gi);
                self.lay(paper, &g.glyph, z.apply((px + g.glyph.x, py + g.baseline)), z.k, Ramp::flat(0.0), |_| shade, (glow, size));
            }
            return true;
        };

        let (unlit, lit) = match style {
            VisualStyle::Rise if background => (spring::BG_UNLIT, spring::BG_LIT),
            VisualStyle::Rise => (spring::ACTIVE_UNLIT, spring::ACTIVE_LIT),
            VisualStyle::Flow if background => (bloom::BG_UNLIT, bloom::BG_LIT),
            VisualStyle::Flow => (bloom::UNLIT, bloom::LIT),
        };
        let words = process::words(group);
        let line_done = if state == State::Sung { Some(line.full_end()) } else { None };
        let emphasis_on = input.appearance.emphasis && !matches!(part.kind, PartKind::Roman { .. });
        let mut settled = true;

        if style == VisualStyle::Rise {
            let dt = input.dt;
            let from_rest = self.unsung.get(&bi).is_some_and(|f| f + 1 == self.frame);
            let rest_scale = effects::SPLINES.letter_scale.at(0.0);
            let rest_lift = effects::SPLINES.letter_lift.at(0.0);
            for si in 0..group.syllables.len() {
                let s = &group.syllables[si];
                let p = process::progress(t, s.start, s.end);
                let goal = (effects::SPLINES.word_scale.at(p), effects::SPLINES.word_lift.at(p), effects::glow(p));
                let anim = self.anims.entry((bi, part.kind, si)).or_insert_with(|| if from_rest { SylAnim::new() } else { SylAnim::at(goal.0, goal.1, goal.2) });
                settled &= anim.drive(goal.0, goal.1, goal.2, dt);
                if !(emphasis_on && process::spring_emphasis(s)) {
                    continue;
                }
                let n = part.syl_letters.get(si).copied().unwrap_or(1).max(1);
                let window = |k: usize| effects::spring_letter_window(s.start, s.end, n, k);
                let active_letter = (0..n).find_map(|k| {
                    let (ws, we) = window(k);
                    (process::state(t, ws, we) == State::Active).then(|| (k, process::progress(t, ws, we)))
                });
                let syl_state = process::state(t, s.start, s.end);
                for k in 0..n {
                    let (ws, we) = window(k);
                    let letter_state = process::state(t, ws, we);
                    let (ts, tl, tg) = match syl_state {
                        State::NotSung => (rest_scale, rest_lift, 0.0),
                        State::Sung => (
                            effects::SPLINES.letter_scale.at(1.0),
                            effects::SPLINES.letter_lift.at(1.0),
                            effects::glow(1.0),
                        ),
                        State::Active => {
                            let mut v = (rest_scale, rest_lift, 0.0);
                            if let Some((a, pct)) = active_letter {
                                let d = k.abs_diff(a) as f64;
                                let falloff = 1.0 / (1.0 + d.powf(2.8));
                                let glow_falloff = 1.0 / (1.0 + 0.9 * d);
                                v = (
                                    rest_scale + (effects::SPLINES.letter_scale.at(pct) - rest_scale) * falloff,
                                    rest_lift + (effects::SPLINES.letter_lift.at(pct) - rest_lift) * falloff,
                                    effects::glow(pct) * glow_falloff,
                                );
                            }
                            if letter_state == State::NotSung {
                                v = (rest_scale, rest_lift, 0.0);
                            } else if letter_state == State::Sung && active_letter.is_none() {
                                v.2 = effects::glow(0.2);
                            }
                            v
                        }
                    };
                    let letter = self.letters.entry((bi, part.kind, si, k)).or_insert_with(|| if from_rest { SylAnim::letter() } else { SylAnim::at(ts, tl, tg) });
                    settled &= letter.drive(ts, tl, tg, dt);
                }
            }
        }

        let merge_words = input.appearance.flow_merge_words;
        let units = if style == VisualStyle::Flow && !merge_words { process::syllable_spans(group) } else { Vec::new() };
        let mut edges: HashMap<i32, f64> = HashMap::new();
        if style == VisualStyle::Flow && state == State::Active {
            let fade = bloom::FEATHER * size as f64;
            for (row, ws) in edge_rows(part, group, if merge_words { &words } else { &units }) {
                edges.insert(row, effects::bloom_row_edge(&ws, t, fade));
            }
        }

        let chain = if style == VisualStyle::Rise {
            let anims = &self.anims;
            part.syllable_chain(input.appearance.syllable_spacing, |si| {
                anims
                    .get(&(bi, part.kind, si))
                    .map(|a| a.scale.position as f32)
                    .unwrap_or_else(|| effects::SPLINES.word_scale.at(0.0) as f32)
            })
        } else {
            Vec::new()
        };
        let glyphs = part.glyphs.clone();
        for (gi, g) in glyphs.iter().enumerate().filter(|(_, g)| !g.blank) {
            let hk = hover_of(gi);
            let si = g.syl.min(group.syllables.len() - 1);
            let s = &group.syllables[si];
            let (sx0, sx1) = part.syl_boxes[si];
            let sw = (sx1 - sx0).max(1.0);
            let baseline = py + g.baseline;
            let gx0 = px + g.glyph.x;
            let gw = g.glyph.w.max(1.0);
            let origin0 = (gx0, baseline);
            let (ul, l) = (unlit, lit);
            match style {
                VisualStyle::Rise => {
                    let syl = self.anims.get(&(bi, part.kind, si)).copied().unwrap_or_else(SylAnim::new);
                    let (ca, cs) = chain[si.min(chain.len() - 1)];
                    let place = |x: f32| px + ca + (x - px) * cs;
                    let emphasized = emphasis_on && process::spring_emphasis(s);
                    let (origin, scale, lift, glow, fill_p, fill_x0, fill_w) = if emphasized {
                        let n = part.syl_letters.get(si).copied().unwrap_or(1).max(1);
                        let k = g.letter_in_syl;
                        let letter = self.letters.get(&(bi, part.kind, si, k)).copied().unwrap_or_else(SylAnim::letter);
                        let (ws, we) = effects::spring_letter_window(s.start, s.end, n, k);
                        let letter_pivot = (gx0 + gw / 2.0, baseline);
                        let ls = letter.scale.position as f32;
                        let o = scale_about(origin0, letter_pivot, ls);
                        (
                            (place(o.0), o.1),
                            ls * cs,
                            syl.lift.position + 2.0 * letter.lift.position,
                            letter.glow.position as f32,
                            effects::spring_letter_fill(t, ws, we),
                            place(o.0),
                            gw * ls * cs,
                        )
                    } else {
                        (
                            (place(gx0), baseline),
                            cs,
                            syl.lift.position,
                            syl.glow.position as f32 * 0.5,
                            process::progress(t, s.start, s.end),
                            place(px + sx0),
                            sw * cs,
                        )
                    };
                    let origin = (origin.0, origin.1 + lift as f32 * size);
                    let ramp = effects::spring_ramp(fill_p, fill_x0, fill_w);
                    let tone = move |fill: f32| dim(raise(mix(lerp(ul as f64, l as f64, fill as f64) as f32), hk), fill);
                    self.lay(paper, &g.glyph, origin, scale, ramp, tone, (glow * active, size * scale));
                }
                VisualStyle::Flow => {
                    let w = &words[g.word.min(words.len() - 1)];
                    let lift_from = if merge_words { w.start } else { s.start };
                    let mut lift = bloom_lift(t - lift_from) * bloom::SYLLABLE_LIFT;
                    if let Some(done) = line_done {
                        lift *= 1.0 - bloom_lift(t - done);
                    }
                    let mut scale = 1.0f32;
                    let mut glow = 0.0f32;
                    if emphasis_on && process::bloom_emphasis(group, w, background) && t >= w.start {
                        let n = part.word_letters.get(g.word).copied().unwrap_or(1);
                        let amount = effects::bloom_flame(t - w.start, w.end - w.start, n, g.letter);
                        scale = 1.0 + (effects::bloom_flame_peak(w.end - w.start) * amount) as f32;
                        glow = (amount * 0.5) as f32 * active;
                    }
                    let edge = edges.get(&(g.baseline as i32)).copied();
                    let fade_w = bloom::FEATHER * size as f64;
                    let done = state == State::Sung;
                    let s_end = s.end;
                    let origin = scale_about(origin0, (gx0 + gw / 2.0, baseline), scale);
                    let z = zoom_of(gi);
                    let origin = z.apply((origin.0, origin.1 - lift as f32 * size));
                    let scale = scale * z.k;
                    let ramp = match edge {
                        Some(e) => effects::bloom_ramp(e, fade_w, z.tx + px * z.k, z.k),
                        None => Ramp::flat(if done || t >= s_end { 1.0 } else { 0.0 }),
                    };
                    let tone = move |fill: f32| dim(raise(mix(lerp(ul as f64, l as f64, fill as f64) as f32), hk), fill);
                    self.lay(paper, &g.glyph, origin, scale, ramp, tone, (glow, size * scale));
                }
            }
        }
        settled
    }

    #[cfg(test)]
    pub fn save_png(&self, path: &str) {
        let img = image::RgbaImage::from_raw(self.canvas.w as u32, self.canvas.h as u32, self.canvas.straight_rgba()).unwrap();
        img.save(path).unwrap();
    }

}

struct LiveBlock {
    bi: usize,
    li: usize,
    start: f64,
    state: State,
    t: f64,
    height: f32,
    active: f32,
    blur: f32,
    fade: f32,
    ix: i32,
    iy: i32,
    fx: f32,
    fy: f32,
    clip: (i32, i32, i32, i32),
    glow_color: Rgb,
}

fn glow_look(style: VisualStyle, parts: &[Part], block: &LiveBlock) -> (f32, f32) {
    let size = parts.first().map_or(16.0, |p| p.size);
    let radius = if style == VisualStyle::Flow { bloom::GLOW_RADIUS as f32 } else { 0.078 };
    (radius, (1.0 - block.blur / (0.15 * size)).clamp(0.0, 1.0))
}

fn hover_tone(style: VisualStyle, background: bool) -> f32 {
    let (unlit, lit) = match style {
        VisualStyle::Rise if background => (spring::BG_UNLIT, spring::BG_LIT),
        VisualStyle::Rise => (spring::ACTIVE_UNLIT, spring::ACTIVE_LIT),
        VisualStyle::Flow if background => (bloom::BG_UNLIT, bloom::BG_LIT),
        VisualStyle::Flow => (bloom::UNLIT, bloom::LIT),
    };
    lerp(unlit as f64, lit as f64, HOVER_SHARE) as f32
}

fn rest_alpha(input: &FrameInput, rest: State, part: &Part, line: &LyricLine, t: f64) -> f32 {
    let kind = input.prepared.lyrics.kind;
    let style = input.style();
    if kind == SyncKind::Static {
        return if matches!(part.kind, PartKind::Translation | PartKind::Roman { .. }) { 0.6 } else { 0.9 };
    }
    if matches!(part.kind, PartKind::Translation | PartKind::Roman { timed: false, .. }) {
        return if rest == State::Sung { 0.32 } else { 0.26 };
    }
    let mut a = match (style, rest) {
        (VisualStyle::Flow, State::Sung) => {
            let (lit, unlit) = if part.background { (bloom::BG_LIT, bloom::BG_UNLIT) } else { (bloom::LIT, bloom::UNLIT) };
            lerp(lit as f64, unlit as f64, effects::bloom_sung_dim(t - line.full_end())) as f32
        }
        (VisualStyle::Flow, _) if part.background => bloom::BG_UNLIT,
        (VisualStyle::Flow, _) => bloom::UNLIT,
        (VisualStyle::Rise, State::Sung) => spring::SUNG,
        _ => spring::NOT_SUNG,
    };
    if part.background && style == VisualStyle::Rise {
        a *= spring::BG_REST;
    }
    if matches!(part.kind, PartKind::Roman { timed: true, .. }) {
        a *= 0.82;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppearanceConfig, LyricsConfig};
    use crate::lyrics::process::{PrepareOptions, prepare};
    use crate::lyrics::{Credits, LyricLine, Lyrics, Syllable};
    use crate::render::Follow;
    use crate::theme::{Palette, Theme};

    #[test]
    fn hover_tone_sits_between_unlit_and_lit() {
        let rise = hover_tone(VisualStyle::Rise, false);
        let flow = hover_tone(VisualStyle::Flow, false);
        assert!((rise - 0.652).abs() < 1e-4, "{rise}");
        assert!((flow - 0.496).abs() < 1e-4, "{flow}");
        assert!(rise > spring::ACTIVE_UNLIT && rise < spring::ACTIVE_LIT - 0.2);
        assert!(flow > bloom::UNLIT + 0.25 && flow < bloom::LIT - 0.4);
    }

    #[test]
    fn background_hover_tone_is_darker_than_lead_and_lit() {
        let rise = hover_tone(VisualStyle::Rise, true);
        let flow = hover_tone(VisualStyle::Flow, true);
        assert!((rise - 0.412).abs() < 1e-4, "{rise}");
        assert!((flow - 0.368).abs() < 1e-4, "{flow}");
        assert!(rise > spring::SUNG * spring::BG_REST && rise < spring::BG_LIT - 0.2);
        assert!(flow > bloom::BG_UNLIT + 0.2 && flow < bloom::BG_LIT - 0.2);
        assert!(rise < hover_tone(VisualStyle::Rise, false) && flow < hover_tone(VisualStyle::Flow, false));
    }

    fn words(text: &str, start: f64, each: f64) -> VocalGroup {
        let mut syllables = Vec::new();
        let mut t = start;
        for w in text.split(' ') {
            let parts: Vec<&str> = w.split('|').collect();
            for (i, p) in parts.iter().enumerate() {
                let dur = if p.ends_with('~') { each * 4.0 } else { each };
                syllables.push(Syllable {
                    text: p.trim_end_matches('~').to_string(),
                    start: t,
                    end: t + dur,
                    part_of_word: i + 1 < parts.len(),
                    roman: None,
                    roman_part_of_word: false,
                });
                t += dur;
            }
        }
        VocalGroup {
            start,
            end: t,
            syllables,
            roman: None,
            translation: None,
        }
    }

    fn sample() -> Lyrics {
        let mut lines = Vec::new();
        let texts = [
            "Shine a lit|tle brigh|ter to|night",
            "Hold on to the morn|ing light~",
            "Ev|ery cit|y sings a|long",
            "We are danc|ing in the rain",
            "Nev|er let the mu|sic fade",
        ];
        let mut t = 1.0;
        for (i, s) in texts.iter().enumerate() {
            let lead = words(s, t, 0.35);
            let end = lead.end;
            let mut background = Vec::new();
            if i == 1 {
                background.push(words("(oh|oh oh)", end - 0.6, 0.2));
            }
            lines.push(LyricLine { start: t, end, opposite: i == 3, lead, background, background_only: false });
            t = end + 0.4;
        }
        Lyrics { kind: crate::lyrics::SyncKind::Syllable, lines, credits: Credits::default(), language: None, instrumental: false }
    }

    fn centroid(mask: &Mask) -> (f64, f64) {
        let (mut sx, mut sy, mut m) = (0.0, 0.0, 0.0);
        for r in 0..mask.h {
            for c in 0..mask.w {
                let a = mask.data[r * mask.w + c] as f64;
                sx += a * c as f64;
                sy += a * r as f64;
                m += a;
            }
        }
        (sx / m, sy / m)
    }

    #[test]
    fn glyphs_move_by_subpixel_steps() {
        let mut renderer = PixelRenderer::new(load_fonts());
        let (glyphs, _) = shape(
            &mut renderer.fonts,
            ShapeSpec { text: "o", ranges: std::slice::from_ref(&(0..1)), words_of_syl: &[0], size: 44.0, width: 400.0, align: Align::Left, family: "", weight: 700, leading: 1.22, tracking: 0.0, italic: false },
        );
        let glyph = glyphs[0].glyph.clone();
        let mut last: Option<(f64, f64)> = None;
        for step in 0..=20 {
            let off = step as f32 * 0.1;
            let mut mask = Mask::new(0, 0, 80, 80);
            renderer.stamp_glyph(&mut mask, &glyph, (10.0 + off, 50.0 + off), 1.0, |_| 1.0);
            let c = centroid(&mask);
            if let Some(prev) = last {
                assert!((c.0 - prev.0 - 0.1).abs() < 0.04, "x step {} at {off}", c.0 - prev.0);
                assert!((c.1 - prev.1 - 0.1).abs() < 0.04, "y step {} at {off}", c.1 - prev.1);
            }
            last = Some(c);
        }
    }

    #[test]
    fn splits_positions_into_quarter_pixels() {
        for v in [-3.3f32, -0.3, -0.05, 0.0, 0.2, 0.9, 2.62, 17.0] {
            let (whole, sub) = split_subpixel(v);
            assert!(sub < SUBPIXEL_STEPS as u8);
            assert!((whole as f32 + sub as f32 / SUBPIXEL_STEPS - v).abs() <= 0.5 / SUBPIXEL_STEPS + 1e-4, "{v}");
        }
    }

    #[test]
    fn multi_word_syllables_wrap_as_one() {
        let mut renderer = PixelRenderer::new(load_fonts());
        for middle in ["bbbb cccc", "bbbb-cccc", "bbbb/cccc", "bb-bb cc-cc", "bbbb\u{200b}cccc", "\u{200b}bbbb cccc", "bbbb cccc\u{200b}"] {
            let group = VocalGroup {
                syllables: ["aaaa", middle, "dddd"]
                    .iter()
                    .map(|t| Syllable {
                        text: t.to_string(),
                        start: 0.0,
                        end: 1.0,
                        part_of_word: false,
                        roman: None,
                        roman_part_of_word: false,
                    })
                    .collect(),
                ..Default::default()
            };
            let rows = |renderer: &mut PixelRenderer, sync: SyncKind| {
                let part = renderer.build_part(PartKind::Lead, &group, sync, false, 44.0, 300.0, 0.0, Align::Left, "", 700, 1.22);
                let mut rows: Vec<f32> = part.glyphs.iter().filter(|g| !g.blank && g.syl == 1).map(|g| g.baseline).collect();
                rows.dedup();
                (rows.len(), part.syl_letters[1])
            };
            assert_eq!(rows(&mut renderer, SyncKind::Line).0, 2, "{middle}");
            let (count, letters) = rows(&mut renderer, SyncKind::Syllable);
            assert_eq!(count, 1, "{middle}");
            assert_eq!(letters, middle.chars().filter(|c| !c.is_whitespace() && *c != '\u{200b}').count(), "{middle}");
        }
    }

    #[test]
    fn bloom_edge_follows_words_split_across_rows() {
        let mut renderer = PixelRenderer::new(load_fonts());
        let group = words("I'ma have that pus|sy on lock like po-|po", 0.0, 0.3);
        let word_spans = process::words(&group);
        let mut split = 0;
        for width in (300..1200).step_by(10) {
            let part = renderer.build_part(PartKind::Lead, &group, SyncKind::Syllable, false, 44.0, width as f32, 0.0, Align::Left, "", 700, 1.22);
            let last = word_spans.last().unwrap().syllables.clone();
            if part.syl_rows[last.start] != part.syl_rows[last.end - 1] {
                split += 1;
            }
            for (row, ws) in edge_rows(&part, &group, &word_spans) {
                for pair in ws.windows(2) {
                    assert!(pair[0].x + pair[0].w <= pair[1].x, "width {width} row {row}: overlapping edge words");
                    assert!(pair[0].end <= pair[1].start, "width {width} row {row}: edge words out of time order");
                }
                for w in &ws {
                    let on_row = part.glyphs.iter().filter(|g| !g.blank && g.baseline as i32 == row);
                    let (lo, hi) = on_row.fold((f32::MAX, f32::MIN), |(lo, hi), g| (lo.min(g.glyph.x), hi.max(g.glyph.x + g.glyph.w)));
                    assert!(w.x >= lo as f64 - 1e-3 && w.x + w.w <= hi as f64 + 1e-3, "width {width} row {row}: edge word outside its row");
                }
            }
        }
        assert!(split > 0, "no width wrapped the hyphenated word");
    }

    #[test]
    fn zooms_keep_their_pivot_and_compose_in_order() {
        let inner = Zoom::about((10.0, 20.0), 0.95);
        let outer = Zoom::about((0.0, 50.0), 0.98);
        assert_eq!(inner.apply((10.0, 20.0)), (10.0, 20.0));
        let p = (130.0, 44.0);
        let (a, b) = (inner.then(outer).apply(p), outer.apply(inner.apply(p)));
        assert!((a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4);
        assert!((inner.then(outer).k - 0.95 * 0.98).abs() < 1e-6);
    }

    #[test]
    fn syllables_stay_joined_while_scaled() {
        let mut renderer = PixelRenderer::new(load_fonts());
        let group = words("brigh|ter to|night", 0.0, 0.3);
        let part = renderer.build_part(PartKind::Lead, &group, SyncKind::Syllable, false, 44.0, 800.0, 0.0, Align::Left, "", 700, 1.22);
        let uniform = part.syllable_chain(SyllableSpacing::Joined, |_| 0.95);
        for (si, &(a, s)) in uniform.iter().enumerate() {
            let (x0, x1) = part.syl_boxes[si];
            let w = part.syl_words[si];
            let segment: Vec<usize> = (0..part.syl_boxes.len()).filter(|&k| part.syl_words[k] == w).collect();
            let lo = segment.iter().map(|&k| part.syl_boxes[k].0).fold(f32::MAX, f32::min);
            let hi = segment.iter().map(|&k| part.syl_boxes[k].1).fold(f32::MIN, f32::max);
            let centre = (lo + hi) / 2.0;
            assert!((a + x0 * s - (centre + (x0 - centre) * 0.95)).abs() < 1e-3);
            assert!((a + x1 * s - (centre + (x1 - centre) * 0.95)).abs() < 1e-3);
        }
        let scales = [0.95, 1.05, 1.0, 0.97];
        let mixed = part.syllable_chain(SyllableSpacing::Joined, |si| scales[si]);
        for (left, right) in [(0, 1), (2, 3)] {
            let end = mixed[left].0 + part.syl_boxes[right].0 * mixed[left].1;
            let start = mixed[right].0 + part.syl_boxes[right].0 * mixed[right].1;
            assert!((end - start).abs() < 1e-3, "gap {} between syllables {left} and {right}", start - end);
        }
        let separate = part.syllable_chain(SyllableSpacing::Separate, |si| scales[si]);
        for (si, &(a, s)) in separate.iter().enumerate() {
            let (x0, x1) = part.syl_boxes[si];
            let centre = (x0 + x1) / 2.0;
            assert!((a + centre * s - centre).abs() < 1e-3);
            assert!((s - scales[si]).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore]
    fn render_preview_pngs() {
        let lyrics = sample();
        let mut renderer = PixelRenderer::new(load_fonts());
        for (name, style, t) in [("spring", VisualStyle::Rise, 4.6), ("spring-held", VisualStyle::Rise, 6.4), ("bloom", VisualStyle::Flow, 4.6)] {
            let appearance = AppearanceConfig { style, ..Default::default() };
            let prepared = prepare(&lyrics, PrepareOptions { interludes: true, interlude_threshold: 3.0, extend_lines: (style == VisualStyle::Flow).then_some(bloom::MAX_END_OFFSET), join_split_words: false, fix_background: false, background_interludes: true, hold_background: false });
            let theme = Theme::build(&appearance, Some(Palette { dominant: Rgb::new(0.12, 0.1, 0.25), accent: Rgb::new(0.85, 0.35, 0.55) }), None);
            let lyrics_cfg = LyricsConfig::default();
            let scroll_cfg = crate::config::ScrollConfig::default();
            let follow = Follow::default();
            let screen = Rect::new(0, 0, 100, 34);
            let area = Rect::new(0, 5, 100, 27);
            let started = std::time::Instant::now();
            for frame in 0..30 {
                let input = FrameInput {
                    look: &crate::render::TextLook::APP,
                    prepared: &prepared,
                    t: t - 0.5 + frame as f64 / 60.0,
                    length: 0.0,
                    wall: frame as f64 / 60.0,
                    dt: 1.0 / 60.0,
                    theme: &theme,
                    appearance: &appearance,
                    lyrics: &lyrics_cfg,
                    scroll: &scroll_cfg,
                    follow: &follow,
                    screen_height: 34,
                    show_cursor: false,
                    hover: &[],
                    press: None,
                    credit_source: None,
                };
                renderer.render(&input, 1 + name.len(), screen, area, (10.0, 22.0));
            }
            println!("{name}: {:.1} ms/frame", started.elapsed().as_secs_f64() * 1000.0 / 30.0);
            renderer.save_png(&format!("/tmp/rhylo-{name}.png"));
        }
    }

    #[test]
    fn resizing_keeps_the_followed_line_in_place() {
        let prepared = prepare(&crate::lyrics::process::jumble::jumbled(3), PrepareOptions { interludes: true, interlude_threshold: 3.0, extend_lines: None, join_split_words: false, fix_background: false, background_interludes: true, hold_background: false });
        let appearance = AppearanceConfig::default();
        let theme = Theme::build(&appearance, None, None);
        let lyrics_cfg = LyricsConfig::default();
        let scroll_cfg = crate::config::ScrollConfig::default();
        let follow = Follow::default();
        for focus in [None, Some(0.5)] {
            let look = crate::render::TextLook { focus, ..crate::render::TextLook::APP };
            let mut renderer = PixelRenderer::new(load_fonts());
            for (i, height) in [16, 30, 20, 21].into_iter().enumerate() {
                let area = Rect::new(0, 0, 60, height);
                let input = FrameInput {
                    look: &look,
                    prepared: &prepared,
                    t: 40.0,
                    length: 0.0,
                    wall: i as f64 / 60.0,
                    dt: 1.0 / 60.0,
                    theme: &theme,
                    appearance: &appearance,
                    lyrics: &lyrics_cfg,
                    scroll: &scroll_cfg,
                    follow: &follow,
                    screen_height: height,
                    show_cursor: false,
                    hover: &[],
                    press: None,
                    credit_source: None,
                };
                renderer.render(&input, 1, area, area, (10.0, 22.0));
                assert!(!renderer.scroller.is_animating(), "focus {focus:?}, {height} rows");
            }
        }
    }

    #[test]
    #[ignore]
    fn render_transition_strips() {
        let lyrics = sample();
        type Strip<'a> = (&'a str, VisualStyle, &'a [f64], (u32, u32, u32, u32));
        let strips: [Strip; 3] = [
            ("held", VisualStyle::Rise, &[6.25, 6.45, 6.65, 6.85, 7.05, 7.25, 7.45, 7.75, 8.3], (440, 320, 360, 90)),
            ("handover", VisualStyle::Rise, &[3.6, 3.85, 3.95, 4.05, 4.2, 4.35, 4.6, 5.2], (60, 230, 760, 250)),
            ("bloom-handover", VisualStyle::Flow, &[3.6, 3.85, 4.0, 4.2, 4.4, 4.7, 5.2], (60, 230, 760, 250)),
        ];
        for (name, style, times, (cx, cy, cw, chh)) in strips {
            let mut renderer = PixelRenderer::new(load_fonts());
            let appearance = AppearanceConfig { style, ..Default::default() };
            let prepared = prepare(&lyrics, PrepareOptions { interludes: true, interlude_threshold: 3.0, extend_lines: (style == VisualStyle::Flow).then_some(bloom::MAX_END_OFFSET), join_split_words: false, fix_background: false, background_interludes: true, hold_background: false });
            let theme = Theme::build(&appearance, Some(Palette { dominant: Rgb::new(0.12, 0.1, 0.25), accent: Rgb::new(0.85, 0.35, 0.55) }), None);
            let lyrics_cfg = LyricsConfig::default();
            let scroll_cfg = crate::config::ScrollConfig::default();
            let follow = Follow::default();
            let screen = Rect::new(0, 0, 100, 34);
            let area = Rect::new(0, 5, 100, 27);
            let mut out = image::RgbaImage::new(cw, chh * times.len() as u32);
            let start = times[0] - 1.0;
            let mut frame = 0u64;
            for (i, target) in times.iter().enumerate() {
                loop {
                    let t = start + frame as f64 / 60.0;
                    let input = FrameInput {
                        look: &crate::render::TextLook::APP,
                        prepared: &prepared,
                        t,
                        length: 0.0,
                        wall: frame as f64 / 60.0,
                        dt: 1.0 / 60.0,
                        theme: &theme,
                        appearance: &appearance,
                        lyrics: &lyrics_cfg,
                        scroll: &scroll_cfg,
                        follow: &follow,
                        screen_height: 34,
                        show_cursor: false,
                        hover: &[],
                        press: None,
                        credit_source: None,
                    };
                    renderer.render(&input, 7, screen, area, (10.0, 22.0));
                    frame += 1;
                    if t >= *target {
                        break;
                    }
                }
                let full = image::RgbaImage::from_raw(renderer.canvas.w as u32, renderer.canvas.h as u32, renderer.canvas.straight_rgba()).unwrap();
                let crop = image::imageops::crop_imm(&full, cx, cy, cw, chh).to_image();
                image::imageops::replace(&mut out, &crop, 0, (i as u32 * chh) as i64);
                for x in 0..cw {
                    out.put_pixel(x, i as u32 * chh, image::Rgba([255, 255, 255, 60]));
                }
            }
            out.save(format!("/tmp/rhylo-strip-{name}.png")).unwrap();
        }
    }
}
