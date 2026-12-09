use std::collections::HashMap;
use std::ops::Range;

use cosmic_text::Align;

use super::paint::{Color, Rect};
use super::renderer::{GlyphInst, Layer, Quad};
use super::text::{Glyph, Shaped, Style, Text};
use crate::anim::{Rgb, Spring};
use crate::config::{Alignment, ClickSeek, Config, ScrollAnimation};
use crate::lyrics::process::{self, ItemKind, Prepared, WordSpan};
use crate::lyrics::{Credits, LyricLine, SyncKind, VocalGroup};
use crate::render::Follow;
use crate::render::pixel::{WORD_JOINER, group_text};

pub const ROW: f32 = 24.0;
const ANCHOR: f32 = 0.38;
const EDGE_FADE: f32 = 0.09;

type WordBox = (f32, f32, f32, f32, f64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartKind {
    Lead,
    Bg(usize),
    Roman { timed: bool },
    Translation,
}

#[derive(Debug, Clone)]
struct PGlyph {
    glyph: Glyph,
    syl: usize,
    word: usize,
    letter: usize,
    blank: bool,
}

#[derive(Debug, Clone)]
struct Part {
    kind: PartKind,
    size: f32,
    top: f32,
    x: f32,
    width: f32,
    height: f32,
    glyphs: Vec<PGlyph>,
    syl_boxes: Vec<(f32, f32)>,
    word_letters: Vec<usize>,
    words: Vec<WordSpan>,
}

#[derive(Debug, Clone)]
struct Block {
    item: usize,
    height: f32,
    parts: Vec<Part>,
    interlude: Option<(f64, f64)>,
    opposite: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Key {
    prepared: usize,
    width: u32,
    size: u32,
    family: String,
    weight: u16,
    roman: bool,
    translation: bool,
    background: bool,
    center: bool,
}

struct CreditLine {
    shaped: Shaped,
    links: Vec<(Range<usize>, String)>,
    emphasis: bool,
}

struct Layout {
    key: Key,
    blocks: Vec<Block>,
    gap: f32,
    width: f32,
    credits: Vec<CreditLine>,
    credits_h: f32,
}

struct Anim {
    y: Spring,
    focus: Spring,
    open: Spring,
    release: f64,
}

pub struct Input<'a> {
    pub prepared: &'a Prepared,
    pub prepared_id: usize,
    pub credits_in_header: bool,
    pub t: f64,
    pub length: f64,
    pub wall: f64,
    pub dt: f64,
    pub cfg: &'a Config,
    pub follow: &'a Follow,
    pub area: Rect,
    pub scale: f32,
    pub text: Rgb,
    pub accent: Rgb,
    pub reveal: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub animating: bool,
    pub base: f64,
    pub total: f64,
    pub viewport: f64,
    pub cursor_item: Option<usize>,
    pub hits: Vec<(Rect, f64)>,
    pub links: Vec<(Rect, String)>,
}

#[derive(Default)]
pub struct LyricsView {
    layout: Option<Layout>,
    anims: Vec<Anim>,
    words: HashMap<(usize, usize, usize), Spring>,
    last_active: Option<usize>,
    prepared_id: usize,
    placed: bool,
}

fn part_group(kind: PartKind, line: &LyricLine) -> Option<&VocalGroup> {
    match kind {
        PartKind::Lead | PartKind::Roman { timed: true } => Some(&line.lead),
        PartKind::Bg(i) => line.background.get(i),
        _ => None,
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl LyricsView {
    pub fn reset(&mut self) {
        self.layout = None;
        self.anims.clear();
        self.words.clear();
        self.last_active = None;
        self.placed = false;
    }

    fn build_part(text: &mut Text, kind: PartKind, group: &VocalGroup, sync: SyncKind, roman: bool, style: &Style) -> Part {
        let (s, ranges) = group_text(group, roman, group.keeps_syllables_whole(sync));
        let words = process::words(group);
        let mut words_of_syl = vec![0usize; group.syllables.len().max(1)];
        for (wi, w) in words.iter().enumerate() {
            for si in w.syllables.clone() {
                words_of_syl[si] = wi;
            }
        }
        let shaped = text.shape(&s, style);
        let mut syl_boxes = vec![(f32::MAX, f32::MIN); group.syllables.len().max(1)];
        let mut word_letters = vec![0usize; words.len().max(1)];
        let mut glyphs = Vec::with_capacity(shaped.glyphs.len());
        for g in &shaped.glyphs {
            let syl = ranges
                .iter()
                .position(|r| g.start >= r.start && g.start < r.end)
                .or_else(|| ranges.iter().rposition(|r| r.start <= g.start))
                .unwrap_or(0)
                .min(syl_boxes.len() - 1);
            let blank = s[g.start..g.end.min(s.len())]
                .chars()
                .all(|c| c.is_whitespace() || c == WORD_JOINER || c == '\u{200b}');
            let word = words_of_syl.get(syl).copied().unwrap_or(0).min(word_letters.len() - 1);
            let mut letter = 0;
            if !blank {
                let b = &mut syl_boxes[syl];
                b.0 = b.0.min(g.x);
                b.1 = b.1.max(g.x + g.advance);
                letter = word_letters[word];
                word_letters[word] += 1;
            }
            glyphs.push(PGlyph {
                glyph: *g,
                syl,
                word,
                letter,
                blank,
            });
        }
        Part {
            kind,
            size: style.size,
            top: 0.0,
            x: 0.0,
            width: shaped.width,
            height: shaped.height,
            glyphs,
            syl_boxes,
            word_letters,
            words,
        }
    }

    fn build(&mut self, text: &mut Text, input: &Input, key: Key) {
        let prepared = input.prepared;
        let size = key.size as f32;
        let width = key.width as f32;
        let has_duets = !key.center && prepared.lyrics.lines.iter().any(|l| l.opposite);
        let inset = if has_duets { width * 0.14 } else { 0.0 };
        let wrap = width - inset;
        let gap = size * 0.62;
        let family = key.family.clone();
        let mut blocks = Vec::new();
        for (idx, item) in prepared.items.iter().enumerate() {
            let align = if key.center {
                Align::Center
            } else if item.opposite {
                Align::Right
            } else {
                Align::Left
            };
            let x = if item.opposite && !key.center { inset } else { 0.0 };
            match item.kind {
                ItemKind::Interlude { start, end } => blocks.push(Block {
                    item: idx,
                    height: size * 1.05,
                    parts: Vec::new(),
                    interlude: Some((start, end)),
                    opposite: item.opposite,
                }),
                ItemKind::Line(li) => {
                    let line = &prepared.lyrics.lines[li];
                    let mut parts = Vec::new();
                    let mut y = 0.0;
                    let mut push = |mut p: Part, gap_after: f32, parts: &mut Vec<Part>| {
                        p.top = y;
                        p.x = x;
                        y += p.height + gap_after;
                        parts.push(p);
                    };
                    let lead_size = if line.background_only { size * 0.7 } else { size };
                    let style = |s: f32, w: u16| Style::new(s, w, &family).wrap(wrap).align(align).leading(1.18);
                    let lead = Self::build_part(text, PartKind::Lead, &line.lead, prepared.lyrics.kind, false, &style(lead_size, key.weight));
                    push(lead, size * 0.06, &mut parts);
                    if key.roman && (line.lead.syllables.iter().any(|s| s.roman.is_some()) || line.lead.roman.is_some()) {
                        let timed = line.lead.syllables.iter().any(|s| s.roman.is_some()) && prepared.lyrics.kind == SyncKind::Syllable;
                        let group = if timed {
                            line.lead.clone()
                        } else {
                            VocalGroup::single(line.lead.roman_text().unwrap_or_default(), line.start, line.end)
                        };
                        let p = Self::build_part(text, PartKind::Roman { timed }, &group, prepared.lyrics.kind, timed, &style(size * 0.56, key.weight.min(600)));
                        push(p, size * 0.06, &mut parts);
                    }
                    if key.background {
                        for (bi, bg) in line.background.iter().enumerate() {
                            let p = Self::build_part(text, PartKind::Bg(bi), bg, prepared.lyrics.kind, false, &style(size * 0.66, key.weight));
                            push(p, size * 0.05, &mut parts);
                        }
                    }
                    if key.translation
                        && let Some(tr) = &line.lead.translation
                    {
                        let g = VocalGroup::single(tr.clone(), line.start, line.end);
                        let p = Self::build_part(text, PartKind::Translation, &g, prepared.lyrics.kind, false, &style(size * 0.52, 500));
                        push(p, 0.0, &mut parts);
                    }
                    blocks.push(Block {
                        item: idx,
                        height: y.max(size),
                        parts,
                        interlude: None,
                        opposite: item.opposite,
                    });
                }
            }
        }
        let credits = credit_lines(text, &prepared.lyrics.credits, input.credits_in_header, size * 0.4, wrap, &family, key.center);
        let credits_h = credits.iter().map(|c| c.shaped.height).sum::<f32>();
        self.anims = blocks
            .iter()
            .map(|_| Anim {
                y: Spring::new(0.0, 1.0, 0.9),
                focus: Spring::new(0.0, 2.2, 1.0),
                open: Spring::new(1.0, 2.0, 1.0),
                release: 0.0,
            })
            .collect();
        self.words.clear();
        self.placed = false;
        self.layout = Some(Layout {
            key,
            blocks,
            gap,
            width,
            credits,
            credits_h,
        });
    }

    pub fn frame(&mut self, input: &Input, text: &mut Text, layer: &mut Layer) -> Output {
        let cfg = input.cfg;
        let d = &cfg.desktop;
        let speed = (d.animation_speed as f64).clamp(0.25, 4.0);
        let area = input.area;
        let size = (d.text_size * input.scale).round().max(8.0);
        let key = Key {
            prepared: input.prepared_id,
            width: area.w.max(size * 4.0).round() as u32,
            size: size as u32,
            family: d.font_family.trim().to_string(),
            weight: d.font_weight.clamp(100, 900),
            roman: cfg.lyrics.romanization,
            translation: cfg.lyrics.translation,
            background: cfg.lyrics.background_vocals,
            center: cfg.appearance.alignment == Alignment::Center,
        };
        if input.prepared_id != self.prepared_id {
            self.prepared_id = input.prepared_id;
            self.reset();
        }
        if self.layout.as_ref().is_none_or(|l| l.key != key) {
            self.build(text, input, key);
        }
        let Some(layout) = self.layout.as_ref() else { return Output::default() };
        let prepared = input.prepared;
        let kind = prepared.lyrics.kind;
        let stat = kind == SyncKind::Static;
        let t = input.t;
        let dt = input.dt;
        let mut out = Output::default();

        let lead = cfg.scroll.lead_ms as f64 / 1000.0;
        let active = prepared.scroll_target(t + lead).min(layout.blocks.len().saturating_sub(1));
        let current: Vec<usize> = prepared.active_items(t).collect();
        for (i, b) in layout.blocks.iter().enumerate() {
            let a = &mut self.anims[i];
            let open_goal = match b.interlude {
                Some(_) => {
                    let live = current.contains(&i) || (i == active && !stat);
                    if cfg.lyrics.reserve_interlude_space || live { 1.0 } else { 0.0 }
                }
                None => 1.0,
            };
            a.open.frequency = 2.0 * speed;
            a.open.set_goal(open_goal);
            a.open.step(dt);
            let lit = stat || current.contains(&i) || (current.is_empty() && i == active && b.interlude.is_none() && prepared.items[i].start <= t + lead);
            let focus_goal = if lit { 1.0 } else { 0.0 };
            a.focus.frequency = 2.4 * speed;
            a.focus.set_goal(focus_goal);
            a.focus.step(dt);
        }
        let mut tops = Vec::with_capacity(layout.blocks.len());
        let mut acc = 0.0f32;
        for (i, b) in layout.blocks.iter().enumerate() {
            tops.push(acc);
            let open = self.anims[i].open.position.clamp(0.0, 1.0) as f32;
            acc += (b.height + layout.gap) * open;
        }
        let items_end = acc;
        let credits_top = items_end + size * 0.4;
        let total = credits_top + layout.credits_h + size * 2.0;
        let row = ROW * input.scale;
        let anchor = area.h * ANCHOR;
        let manual = input.follow.manual;
        let scroll = if manual {
            input.follow.offset as f32 * row
        } else if stat {
            let fits = items_end <= area.h;
            if fits || input.length <= 0.0 {
                -size * 0.5
            } else {
                let top = -size * 0.5;
                let bottom = total - area.h + size;
                top + (bottom - top) * (t / input.length).clamp(0.0, 1.0) as f32
            }
        } else {
            let h = layout.blocks.get(active).map(|b| b.height).unwrap_or(size);
            tops.get(active).copied().unwrap_or(0.0) + h * 0.5 - anchor
        };
        let jumped = self.last_active.is_none_or(|p| (p as i64 - active as i64).abs() > 4);
        let staggered = cfg.scroll.animation == ScrollAnimation::Staggered && !stat && !manual;
        if self.last_active != Some(active) && !manual {
            for (i, a) in self.anims.iter_mut().enumerate() {
                let distance = (i as f64 - active as f64).abs().min(14.0);
                a.release = if staggered && !jumped { input.wall + distance * 0.035 / speed } else { input.wall };
            }
            self.last_active = Some(active);
        }
        let glide = (cfg.scroll.speed * speed).clamp(0.2, 6.0);
        let mut animating = false;
        for (i, a) in self.anims.iter_mut().enumerate() {
            let goal = (area.y + tops[i] - scroll) as f64;
            if !self.placed {
                a.y.snap(goal);
            }
            if manual {
                a.y.frequency = 3.2;
                a.y.damping = 1.0;
                a.y.set_goal(goal);
            } else {
                a.y.frequency = 0.95 * glide;
                a.y.damping = 0.86;
                if input.wall >= a.release {
                    a.y.set_goal(goal);
                }
            }
            a.y.step(dt);
            animating |= !a.y.is_settled() || !a.focus.is_settled() || !a.open.is_settled() || input.wall < a.release;
        }
        self.placed = true;
        out.base = (scroll / row) as f64;
        out.total = (total / row) as f64;
        out.viewport = (area.h / row) as f64;

        let fade_band = area.h * EDGE_FADE;
        let clip = [area.x - size * 2.0, area.y, area.right() + size * 2.0, area.bottom()];
        let contrast = cfg.appearance.contrast.clamp(0.5, 2.5);
        let sung_alpha = if cfg.appearance.fade_previous { 0.16 } else { 0.5 } * contrast;
        let rest_alpha = (0.34 * contrast).min(0.95);
        let glow_on = cfg.appearance.glow;
        let emphasis = cfg.appearance.emphasis;
        let depth = d.depth_blur && !manual && !stat;
        let words_mode = cfg.scroll.click_seek == ClickSeek::Words && kind == SyncKind::Syllable;
        let click = cfg.scroll.click_seek != ClickSeek::Off && !stat;
        let mut nearest: Option<(f32, usize)> = None;
        let reveal = input.reveal.clamp(0.0, 1.0);

        let mut live_words: Vec<(usize, usize, usize)> = Vec::new();
        for (bi, b) in layout.blocks.iter().enumerate() {
            let a = &self.anims[bi];
            let y0 = a.y.position as f32;
            let open = a.open.position.clamp(0.0, 1.0) as f32;
            let h = b.height;
            if y0 + h < area.y - size || y0 > area.bottom() + size || open < 0.01 {
                continue;
            }
            let item = prepared.items[b.item];
            let focus = a.focus.position.clamp(0.0, 1.0) as f32;
            let center_y = y0 + h * 0.5;
            if manual {
                let dist = (center_y - (area.y + anchor)).abs();
                if nearest.is_none_or(|(d, _)| dist < d) {
                    nearest = Some((dist, b.item));
                }
            }
            let distance = (bi as f32 - active as f32).abs();
            let defocus = if depth { ((distance - 0.5) * 0.3).clamp(0.0, 0.85) * (1.0 - focus) } else { 0.0 };
            let shrink = if stat { 1.0 } else { 0.955 + 0.045 * focus };
            let pivot_x = if layout.key.center {
                area.x + layout.width * 0.5
            } else if b.opposite {
                area.x + layout.width
            } else {
                area.x
            };
            let pivot_y = center_y;
            let sung = t >= item.end;
            let base_alpha = reveal * if stat { 0.85 * contrast.min(1.15) } else if sung { sung_alpha + (1.0 - sung_alpha) * focus } else { rest_alpha + (1.0 - rest_alpha) * focus };
            if let Some((start, end)) = b.interlude {
                interlude_dots(layer, InterludeDraw {
                    start,
                    end,
                    t,
                    wall: input.wall,
                    x: pivot_x,
                    center: layout.key.center,
                    right: b.opposite && !layout.key.center,
                    y: y0 + h * 0.5 * open,
                    size,
                    alpha: open * reveal,
                    color: input.text,
                    clip,
                });
                continue;
            }
            if click {
                let r = Rect::new(area.x, y0, layout.width, h);
                if !(words_mode && kind == SyncKind::Syllable) {
                    out.hits.push((r, item.start));
                }
            }
            let line = match item.kind {
                ItemKind::Line(li) => &prepared.lyrics.lines[li],
                _ => continue,
            };
            for (pi, p) in b.parts.iter().enumerate() {
                let group = part_group(p.kind, line);
                let timed_part = group.is_some() && !stat;
                let part_alpha = match p.kind {
                    PartKind::Lead if line.background_only => 0.8,
                    PartKind::Lead => 1.0,
                    PartKind::Bg(_) => 0.78,
                    PartKind::Roman { .. } => 0.72,
                    PartKind::Translation => 0.62,
                };
                let lit_a = (base_alpha * part_alpha).min(1.0);
                let dim_a = if stat { lit_a } else { (rest_alpha * reveal * part_alpha).min(lit_a) };
                let mut word_boxes: HashMap<(usize, i32), WordBox> = HashMap::new();
                for g in &p.glyphs {
                    if g.blank {
                        continue;
                    }
                    let Some(tile) = text.tile(g.glyph.key, true) else { continue };
                    let (mut lift, mut scale, mut glow, mut accent_mix) = (0.0f32, 1.0f32, 0.0f32, 0.0f32);
                    let (edge, feather) = match (group, timed_part) {
                        (Some(grp), true) if kind == SyncKind::Syllable => {
                            let syl = &grp.syllables[g.syl.min(grp.syllables.len() - 1)];
                            let (sx0, sx1) = p.syl_boxes[g.syl.min(p.syl_boxes.len() - 1)];
                            let prog = process::progress(t, syl.start, syl.end) as f32;
                            let feather = (size * 0.5).max((sx1 - sx0) * 0.35);
                            let edge = sx0 - feather * 0.5 + prog * (sx1 - sx0 + feather);
                            if let Some(w) = p.words.get(g.word) {
                                let wkey = (bi, pi, g.word);
                                let held = emphasis && w.end - w.start >= 0.9 && matches!(p.kind, PartKind::Lead | PartKind::Bg(_));
                                let wprog = process::progress(t, w.start, w.end) as f32;
                                let singing = t >= w.start && t < w.end;
                                let spring = self.words.get(&wkey).copied();
                                let level = spring.map(|s| s.position as f32).unwrap_or(0.0);
                                if singing || level > 0.002 {
                                    live_words.push(wkey);
                                }
                                lift = -size * 0.045 * level;
                                scale = 1.0 + 0.025 * level;
                                if held && singing {
                                    let n = p.word_letters.get(g.word).copied().unwrap_or(1).max(1) as f32;
                                    let local = (wprog * (n + 1.5) - g.letter as f32).clamp(0.0, 1.0);
                                    let bump = (local * std::f32::consts::PI).sin();
                                    lift -= size * 0.07 * bump;
                                    scale += 0.05 * bump;
                                    glow = 0.55 + 0.45 * smooth(wprog);
                                    accent_mix = 0.35 * smooth(wprog);
                                } else if glow_on {
                                    glow = 0.45 * level;
                                    accent_mix = 0.12 * level;
                                }
                            }
                            (edge, feather)
                        }
                        (Some(_), true) => {
                            let prog = ((t - item.start) / 0.55).clamp(0.0, 1.0) as f32;
                            let feather = size * 3.0;
                            let span = p.width + feather;
                            let edge = -feather * 0.5 + prog * span;
                            if glow_on {
                                glow = 0.35 * focus;
                            }
                            (if t >= item.start { edge } else { -feather }, feather)
                        }
                        _ => (1.0e6, 1.0),
                    };
                    if words_mode && matches!(p.kind, PartKind::Lead) && let Some(grp) = group {
                        let w = p.words.get(g.word);
                        let gx = area.x + p.x + g.glyph.x;
                        let e = word_boxes.entry((g.word, g.glyph.line as i32)).or_insert((f32::MAX, f32::MAX, f32::MIN, f32::MIN, w.map(|w| w.start).unwrap_or(item.start)));
                        e.0 = e.0.min(gx);
                        e.1 = e.1.min(y0 + p.top + g.glyph.baseline - p.size);
                        e.2 = e.2.max(gx + g.glyph.advance);
                        e.3 = e.3.max(y0 + p.top + g.glyph.baseline + p.size * 0.25);
                        let _ = grp;
                    }
                    let local_left = g.glyph.x + tile.left;
                    let mut gx = area.x + p.x + local_left;
                    let mut gy = y0 + p.top + g.glyph.baseline - tile.top + lift;
                    let gw = tile.width * scale * shrink;
                    let gh = tile.height * scale * shrink;
                    let cx = area.x + p.x + g.glyph.x + g.glyph.advance * 0.5;
                    let by = y0 + p.top + g.glyph.baseline;
                    gx = cx + (gx - cx) * scale;
                    gy = by + (gy - by) * scale;
                    gx = pivot_x + (gx - pivot_x) * shrink;
                    gy = pivot_y + (gy - pivot_y) * shrink;
                    let k = scale * shrink;
                    let lit_rgb = input.text.mix(input.accent, accent_mix);
                    let lit: Color = [lit_rgb.r, lit_rgb.g, lit_rgb.b, lit_a];
                    let dim: Color = [input.text.r, input.text.g, input.text.b, dim_a];
                    layer.glyphs.push(GlyphInst {
                        rect: [gx, gy, gw, gh],
                        uv: tile.uv,
                        lit,
                        dim,
                        params: [(edge - local_left) * k, feather * k, if tile.color { 0.0 } else { glow }, defocus],
                        clip,
                        flags: [if tile.color { 1.0 } else { 0.0 }, fade_band, 0.0, 0.0],
                    });
                }
                for (_, (x0, y0b, x1, y1, time)) in word_boxes {
                    out.hits.push((Rect::new(x0, y0b, x1 - x0, y1 - y0b), time));
                }
            }
            let _ = h;
        }

        for (bi, b) in layout.blocks.iter().enumerate() {
            if !self.anims[bi].y.position.is_finite() {
                continue;
            }
            let ItemKind::Line(li) = prepared.items[b.item].kind else { continue };
            let line = &prepared.lyrics.lines[li];
            for (pi, p) in b.parts.iter().enumerate() {
                let Some(grp) = part_group(p.kind, line) else { continue };
                if kind != SyncKind::Syllable {
                    continue;
                }
                for (wi, w) in p.words.iter().enumerate() {
                    let singing = t >= w.start && t < w.end;
                    let key = (bi, pi, wi);
                    if !singing && !self.words.contains_key(&key) {
                        continue;
                    }
                    let s = self.words.entry(key).or_insert_with(|| Spring::new(0.0, 2.6, 0.62));
                    s.frequency = 2.6 * speed;
                    s.set_goal(if singing { 1.0 } else { 0.0 });
                    s.step(dt);
                    animating |= !s.is_settled() || singing;
                }
                let _ = grp;
            }
        }
        self.words.retain(|k, s| !(s.is_settled() && s.goal == 0.0) || live_words.contains(k));

        let credit_y0 = self.anims.last().map(|a| a.y.position as f32 + layout.blocks.last().map(|b| b.height).unwrap_or(0.0)).unwrap_or(area.y) + size * 0.9;
        let mut cy = credit_y0;
        for c in &layout.credits {
            if cy > area.bottom() + size || cy + c.shaped.height < area.y - size {
                cy += c.shaped.height;
                continue;
            }
            let alpha = if c.emphasis { 0.7 } else { 0.5 } * reveal;
            let color: Color = [input.text.r, input.text.g, input.text.b, alpha];
            for g in &c.shaped.glyphs {
                let Some(tile) = text.tile(g.key, false) else { continue };
                let gx = (area.x + g.x).round() + tile.left;
                let gy = (cy + g.baseline).round() - tile.top;
                layer.glyphs.push(GlyphInst {
                    rect: [gx, gy, tile.width, tile.height],
                    uv: tile.uv,
                    lit: color,
                    dim: color,
                    params: [1.0e6, 1.0, 0.0, 0.0],
                    clip,
                    flags: [if tile.color { 1.0 } else { 0.0 }, fade_band, 0.0, 0.0],
                });
            }
            for (range, url) in &c.links {
                let gl: Vec<&Glyph> = c.shaped.glyphs_in(range.clone()).collect();
                if let (Some(first), Some(last)) = (gl.first(), gl.last()) {
                    let x0 = area.x + first.x;
                    let x1 = area.x + last.x + last.advance;
                    let r = Rect::new(x0, cy, x1 - x0, c.shaped.line_height);
                    out.links.push((r, url.clone()));
                    layer.quads.push(Quad {
                        rect: [x0, cy + c.shaped.line_height * 0.92, x1 - x0, (input.scale).max(1.0)],
                        shape: [0.0, 0.0, 0.0, 0.0],
                        fill: [input.text.r, input.text.g, input.text.b, alpha * 0.35],
                        stroke: [0.0; 4],
                        shade: [0.0; 4],
                        clip,
                        extra: [0.0; 4],
                    });
                }
            }
            cy += c.shaped.height;
        }

        out.cursor_item = nearest.map(|(_, i)| i);
        out.animating = animating;
        out
    }
}

struct InterludeDraw {
    start: f64,
    end: f64,
    t: f64,
    wall: f64,
    x: f32,
    center: bool,
    right: bool,
    y: f32,
    size: f32,
    alpha: f32,
    color: Rgb,
    clip: [f32; 4],
}

fn interlude_dots(layer: &mut Layer, d: InterludeDraw) {
    if d.alpha < 0.01 {
        return;
    }
    let dur = (d.end - d.start).max(0.1);
    let p = ((d.t - d.start) / dur).clamp(0.0, 1.0) as f32;
    let remaining = (d.end - d.t) as f32;
    let exit = (remaining / 0.45).clamp(0.0, 1.0);
    let breathe = 1.0 + 0.07 * ((d.wall as f32) * 2.2).sin();
    let r = d.size * 0.13 * breathe * (0.35 + 0.65 * exit);
    let spacing = d.size * 0.46;
    let span = spacing * 2.0;
    let x0 = if d.center {
        d.x - span * 0.5
    } else if d.right {
        d.x - span - r
    } else {
        d.x + r
    };
    for k in 0..3 {
        let fill = (p * 3.0 - k as f32).clamp(0.0, 1.0);
        let a = d.alpha * (0.22 + 0.78 * smooth(fill)) * (0.25 + 0.75 * exit);
        let cx = x0 + k as f32 * spacing;
        layer.quads.push(Quad {
            rect: [cx - r, d.y - r, r * 2.0, r * 2.0],
            shape: [r, 0.0, r * 1.6 * fill, 0.0],
            fill: [d.color.r, d.color.g, d.color.b, a],
            stroke: [0.0; 4],
            shade: [0.0, r * 0.2, 0.0, 0.18 * fill * d.alpha],
            clip: d.clip,
            extra: [0.0; 4],
        });
    }
}

fn credit_lines(text: &mut Text, credits: &Credits, header: bool, size: f32, width: f32, family: &str, center: bool) -> Vec<CreditLine> {
    let parts = crate::render::cell::layout::credit_parts(credits, header);
    let align = if center { Align::Center } else { Align::Left };
    let style = Style::new(size, 500, family).wrap(width).align(align);
    let mut out = Vec::new();
    if let Some(w) = parts.written {
        out.push(CreditLine {
            shaped: text.shape(&w, &style),
            links: Vec::new(),
            emphasis: false,
        });
    }
    if let Some((short, url)) = parts.provided {
        let s = format!("Lyrics provided by {short}");
        let links = url.map(|u| vec![(0..s.len(), u)]).unwrap_or_default();
        out.push(CreditLine {
            shaped: text.shape(&s, &style),
            links,
            emphasis: true,
        });
    }
    if !parts.segments.is_empty() {
        let mut s = String::new();
        let mut links = Vec::new();
        for (i, (seg, url)) in parts.segments.iter().enumerate() {
            if i > 0 {
                s.push_str(" · ");
            }
            let start = s.len();
            s.push_str(seg);
            if let Some(u) = url {
                links.push((start..s.len(), u.clone()));
            }
        }
        out.push(CreditLine {
            shaped: text.shape(&s, &style),
            links,
            emphasis: true,
        });
    }
    out
}
