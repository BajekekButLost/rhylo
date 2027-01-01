use std::ops::Range;

use cosmic_text::Align;

use super::ink::Batch;
use super::paint::{Color, Rect};
use super::renderer::{GlyphInst, Layer, Quad};
use super::text::{Glyph, Shaped, Style, Text};
use crate::anim::Rgb;
use crate::config::{Alignment, Background, Config, Processor, Renderer, VisualStyle};
use crate::lyrics::Credits;
use crate::lyrics::process::Prepared;
use crate::render::pixel::{Fonts, PixelRenderer, load_fonts};
use crate::render::{Follow, FrameInput};
use crate::theme::Theme;

const ROWS_PER_LINE: f32 = 2.0;
const STYLE_FADE: f32 = 0.32;

pub fn row_height(cfg: &Config, scale: f32) -> f32 {
    (cfg.desktop.text_size * scale).max(8.0) / ROWS_PER_LINE
}

pub struct Input<'a> {
    pub look: &'a crate::render::TextLook,
    pub prepared: &'a Prepared,
    pub prepared_id: usize,
    pub credits_in_header: bool,
    pub credit_source: Option<&'a str>,
    pub t: f64,
    pub length: f64,
    pub wall: f64,
    pub dt: f64,
    pub cfg: &'a Config,
    pub theme: &'a Theme,
    pub follow: &'a Follow,
    pub area: Rect,
    pub blend: bool,
    pub scale: f32,
    pub text: Rgb,
    pub reveal: f32,
    pub playing: bool,
    pub hover: &'a [(f64, f32)],
    pub press: Option<(f64, f32)>,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub animating: bool,
    pub changed: bool,
    pub base: f64,
    pub total: f64,
    pub viewport: f64,
    pub target: Option<usize>,
    pub cursor_item: Option<usize>,
    pub hits: Vec<(Rect, f64)>,
    pub marks: Vec<(Rect, f64)>,
    pub links: Vec<(Rect, String)>,
    pub tips: Vec<(Rect, String)>,
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

struct CreditLine {
    shaped: Shaped,
    links: Vec<(Range<usize>, String)>,
    emphasis: bool,
    people: Option<People>,
}

struct People {
    offset: f32,
    gap: f32,
    between: f32,
    pad: f32,
    size: f32,
    faces: Vec<Face>,
}

struct Face {
    name: String,
    url: Option<String>,
    avatar: Option<String>,
    initial: Shaped,
}

#[derive(Default)]
pub struct Drawing {
    pub image: Option<Image>,
    pub batch: Option<Batch>,
}

#[derive(Default)]
pub struct LyricsView {
    pixel: Option<PixelRenderer>,
    loading: Option<std::thread::JoinHandle<Fonts>>,
    pub drawing: Drawing,
    inked: bool,
    crossfade: Option<f32>,
    pub placed: Option<(Rect, f32)>,
    pub inset: Option<f32>,
    style: Option<VisualStyle>,
    fade: Fade,
    last_hash: Option<u64>,
    cols: Option<u16>,
}

fn fonts() -> Fonts {
    let mut fonts = load_fonts();
    super::text::prefer_sans(&mut fonts.system);
    fonts
}

impl LyricsView {
    pub fn preload(&mut self) {
        if self.pixel.is_none() && self.loading.is_none() {
            self.loading = std::thread::Builder::new().name("lyric-fonts".into()).spawn(fonts).ok();
        }
    }

    pub fn restyled(&self, cfg: &Config) -> bool {
        self.style.is_some_and(|s| s != cfg.appearance.style)
    }

    fn begin_fade(&mut self, input: &Input, cols: u16) {
        let style = input.cfg.appearance.style;
        let restyled = self.style.is_some_and(|s| s != style);
        let reflowed = input.blend && self.cols.is_some_and(|c| c != cols);
        if restyled || reflowed {
            if let Some(img) = self.drawing.image.as_ref() {
                self.fade = Some((img.pixels.clone(), img.width, img.height, 0.0));
            }
            if let Some(batch) = self.drawing.batch.as_mut() {
                batch.snapshot = true;
                self.crossfade = Some(0.0);
            }
        }
        self.style = Some(style);
        self.cols = Some(cols);
    }

    fn unchanged(&mut self, placed: Rect) -> bool {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (placed.x.to_bits() as u64) << 32 ^ placed.y.to_bits() as u64;
        let mut add = |bytes: &[u8]| {
            for chunk in bytes.as_chunks::<8>().0 {
                h = (h ^ u64::from_le_bytes(*chunk)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        if let Some(img) = self.drawing.image.as_ref() {
            add(&img.pixels);
        } else if let Some(b) = self.drawing.batch.as_ref() {
            add(bytemuck::cast_slice(&b.insts));
            let [text, lit, glow] = [b.text, b.lit, b.glow].map(|c| [c.r, c.g, c.b, 1.0]);
            add(bytemuck::bytes_of(&[text, lit, glow]));
        } else {
            return false;
        }
        let same = self.last_hash == Some(h);
        self.last_hash = Some(h);
        same
    }

    pub fn frame(&mut self, input: &Input, text: &mut Text, layer: &mut Layer) -> Output {
        let d = &input.cfg.desktop;
        let area = input.area;
        let size = (d.text_size * input.scale).max(8.0);
        let ch = row_height(input.cfg, input.scale);
        let cw = ch * 0.5;
        let cols = ((area.w / cw).floor() as u16).max(1);
        let rows = ((area.h / ch).floor() as u16).max(1);
        self.begin_fade(input, cols);
        let loading = self.loading.take();
        let pixel = self.pixel.get_or_insert_with(|| PixelRenderer::new(loading.and_then(|h| h.join().ok()).unwrap_or_else(fonts)));
        let inked = d.lyrics_renderer == Processor::Gpu && input.look.shadow <= 0.0 && input.look.outline <= 0.0;
        if self.inked && self.drawing.batch.is_none() {
            pixel.use_ink(false);
        }
        pixel.use_ink(inked);
        self.inked = inked;
        let cells = ratatui::layout::Rect::new(0, 0, cols, rows);
        let mut appearance = input.cfg.appearance.clone();
        appearance.renderer = Renderer::Pixel;
        appearance.font_scale = ROWS_PER_LINE;
        appearance.font_family = d.font_family.clone();
        appearance.font_weight = d.font_weight;
        appearance.depth_dimming = d.depth_blur;
        let mut theme = *input.theme;
        theme.paint = Background::None;
        let frame_input = FrameInput {
            look: input.look,
            prepared: input.prepared,
            t: input.t,
            length: input.length,
            wall: input.wall,
            dt: input.dt,
            theme: &theme,
            appearance: &appearance,
            lyrics: &input.cfg.lyrics,
            scroll: &input.cfg.scroll,
            follow: input.follow,
            screen_height: rows,
            show_cursor: input.cfg.controls.enabled,
            hover: input.hover,
            press: input.press,
            credit_source: input.credit_source,
        };
        let out = pixel.render(&frame_input, input.prepared_id, cells, cells, (cw, ch));
        let (width, height) = (pixel.canvas.w as u32, pixel.canvas.h as u32);
        let fading = if let Some(ink) = pixel.ink() {
            self.drawing.image = None;
            self.fade = None;
            let batch = self.drawing.batch.get_or_insert_default();
            std::mem::swap(&mut batch.insts, &mut ink.insts);
            batch.uploads.append(&mut ink.uploads);
            (batch.width, batch.height) = (width, height);
            batch.text = theme.text;
            batch.lit = input.look.highlight.unwrap_or(theme.text);
            batch.glow = ink.glow_color;
            let speed = super::motion::pace(d.animation_speed);
            self.crossfade = self.crossfade.map(|t| t + input.dt as f32 * speed / STYLE_FADE).filter(|t| *t < 1.0);
            batch.keep = self.crossfade.map_or(0.0, |t| 1.0 - super::motion::EASE.ease(t));
            self.crossfade.is_some()
        } else {
            self.drawing.batch = None;
            self.crossfade = None;
            let canvas = &mut pixel.canvas;
            let mut pixels = self.drawing.image.take().map(|i| i.pixels).unwrap_or_default();
            if pixels.len() == canvas.px.len() {
                std::mem::swap(&mut pixels, &mut canvas.px);
            } else {
                pixels.clear();
                pixels.extend_from_slice(&canvas.px);
            }
            self.drawing.image = Some(Image { width, height, pixels });
            blend_fade(&mut self.fade, &mut self.drawing.image, input)
        };
        let placed = Rect::new(area.x.round(), area.y.round(), width as f32, height as f32);
        self.placed = Some((placed, input.reveal.clamp(0.0, 1.0)));
        self.inset = Some(out.content_x);
        let info = out.info;
        let still = if input.playing || fading {
            self.last_hash = None;
            false
        } else {
            self.unchanged(placed)
        };
        let mut result = Output {
            animating: (info.animating && !still) || fading,
            changed: !still,
            base: info.base,
            total: info.total,
            viewport: info.viewport,
            target: info.target,
            cursor_item: info.cursor_item,
            hits: info
                .hits
                .iter()
                .map(|h| (Rect::new(placed.x + h.x0 as f32 * cw, placed.y + h.y as f32 * ch, (h.x1 - h.x0) as f32 * cw, ch), h.time))
                .collect(),
            marks: info
                .marks
                .iter()
                .map(|m| (Rect::new(placed.x + m.x0, placed.y + m.y0, m.x1 - m.x0, m.y1 - m.y0), m.time))
                .collect(),
            links: Vec::new(),
            tips: Vec::new(),
        };
        if let Some(cy) = out.credits_y {
            let center = input.cfg.appearance.alignment == Alignment::Center;
            let content_w = (area.right() - placed.x - out.content_x).min(area.w).max(cw * 10.0);
            let x = if center { area.x } else { placed.x + out.content_x };
            let width = if center { area.w } else { content_w - cw };
            let family = d.font_family.trim().to_string();
            let header = (input.credits_in_header, input.credit_source);
            let lines = credit_lines(text, &input.prepared.lyrics.credits, header, size * 0.4, width, &family, center);
            let all_sung = input.prepared.all_sung(input.t);
            let alpha = input.reveal * if all_sung { 1.0 } else { 0.75 };
            draw_credits(layer, text, &lines, x, placed.y + cy, area, input.text, alpha, input.scale, &mut result);
        }
        result
    }
}

type Fade = Option<(Vec<u8>, u32, u32, f32)>;

fn blend_fade(fade: &mut Fade, image: &mut Option<Image>, input: &Input) -> bool {
    let Some((old, w, h, t)) = fade.as_mut() else { return false };
    let Some(img) = image.as_mut() else { return false };
    let speed = super::motion::pace(input.cfg.desktop.animation_speed);
    *t = (*t + input.dt as f32 * speed / STYLE_FADE).min(1.0);
    let (ow, oh) = (*w as usize * 4, *h as usize);
    let nw = img.width as usize * 4;
    if old.len() != ow * oh || img.pixels.len() != nw * img.height as usize || *t >= 1.0 {
        *fade = None;
        return false;
    }
    let k = super::motion::EASE.ease(*t);
    let keep = ((1.0 - k) * 256.0) as u32;
    let mix = |p: &mut u8, o: u8| *p = ((*p as u32 * (256 - keep) + o as u32 * keep) >> 8) as u8;
    let span = ow.min(nw);
    for (y, row) in img.pixels.chunks_exact_mut(nw).enumerate() {
        let (shared, rest) = row.split_at_mut(span);
        match old.get(y * ow..y * ow + span).filter(|_| y < oh) {
            Some(from) => shared.iter_mut().zip(from).for_each(|(p, o)| mix(p, *o)),
            None => shared.iter_mut().for_each(|p| mix(p, 0)),
        }
        rest.iter_mut().for_each(|p| mix(p, 0));
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn draw_credits(layer: &mut Layer, text: &mut Text, lines: &[CreditLine], x: f32, top: f32, area: Rect, ink: Rgb, alpha: f32, scale: f32, out: &mut Output) {
    let clip = [area.x, area.y, area.right(), area.bottom()];
    let links = &mut out.links;
    let whole = top.floor();
    let mark = layer.mark();
    let mut cy = whole;
    for c in lines {
        let height = c.people.as_ref().map_or(c.shaped.height, |p| p.size.max(c.shaped.line_height) + p.pad * 2.0);
        if cy > area.bottom() || cy + height < area.y {
            cy += height;
            continue;
        }
        let a = if c.emphasis { 0.7 } else { 0.5 } * alpha;
        let color: Color = [ink.r, ink.g, ink.b, a];
        if let Some(p) = &c.people {
            let mid = cy + height / 2.0;
            let lx = x + p.offset;
            glyphs(layer, text, &c.shaped, lx, c.shaped.top_for_middle(mid), color, clip);
            let faces = Faces {
                x: lx + c.shaped.width + p.gap,
                mid,
                ink,
                alpha,
                clip,
            };
            draw_faces(layer, text, p, &faces, &mut out.tips, links);
            cy += height;
            continue;
        }
        glyphs(layer, text, &c.shaped, x, cy, color, clip);
        for (range, url) in &c.links {
            let gl: Vec<&Glyph> = c.shaped.glyphs_in(range.clone()).collect();
            if let (Some(first), Some(last)) = (gl.first(), gl.last()) {
                let x0 = x + first.x;
                let x1 = x + last.x + last.advance;
                links.push((Rect::new(x0, cy, x1 - x0, c.shaped.line_height), url.clone()));
                layer.quads.push(Quad {
                    rect: [x0, cy + c.shaped.line_height * 0.92, x1 - x0, scale.max(1.0)],
                    shape: [0.0; 4],
                    fill: [ink.r, ink.g, ink.b, a * 0.35],
                    stroke: [0.0; 4],
                    shade: [0.0; 4],
                    clip,
                    extra: [0.0; 4],
                    mat: [0.0; 4],
                    edge: [0.0; 4],
                });
            }
        }
        cy += c.shaped.height;
    }
    layer.slide(mark, (0.0, top - whole));
}

fn glyphs(layer: &mut Layer, text: &mut Text, shaped: &Shaped, x: f32, y: f32, color: Color, clip: [f32; 4]) {
    for g in &shaped.glyphs {
        let (key, px, py) = g.place(x, y);
        let Some(tile) = text.tile(key, false) else { continue };
        layer.glyphs.push(GlyphInst {
            rect: [px + tile.left, py - tile.top, tile.width, tile.height],
            uv: tile.uv,
            lit: color,
            dim: color,
            params: [1.0e6, 1.0, 0.0, 0.0],
            clip,
            flags: [if tile.color { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        });
    }
}

struct Faces {
    x: f32,
    mid: f32,
    ink: Rgb,
    alpha: f32,
    clip: [f32; 4],
}

fn draw_faces(layer: &mut Layer, text: &mut Text, p: &People, at: &Faces, tips: &mut Vec<(Rect, String)>, links: &mut Vec<(Rect, String)>) {
    let d = p.size;
    let y = (at.mid - d / 2.0).round();
    let mut x = at.x.round();
    let ink = at.ink;
    for f in &p.faces {
        let r = Rect::new(x, y, d, d);
        let picture = f.avatar.as_deref().and_then(|url| {
            let img = super::avatars::get(url)?;
            text.picture(super::avatars::id(url), d as u32, &img)
        });
        match picture {
            Some(tile) => layer.glyphs.push(GlyphInst {
                rect: [x, y, tile.width, tile.height],
                uv: tile.uv,
                lit: [1.0, 1.0, 1.0, at.alpha],
                dim: [1.0, 1.0, 1.0, at.alpha],
                params: [1.0e6, 1.0, 0.0, 0.0],
                clip: at.clip,
                flags: [1.0, 0.0, 0.0, 0.0],
            }),
            None => {
                layer.quads.push(Quad {
                    rect: [x, y, d, d],
                    shape: [d / 2.0, 0.0, 0.0, 0.0],
                    fill: [ink.r, ink.g, ink.b, 0.18 * at.alpha],
                    clip: at.clip,
                    ..Default::default()
                });
                let top = f.initial.top_for_middle(y + d / 2.0);
                glyphs(layer, text, &f.initial, x + (d - f.initial.width) / 2.0, top, [ink.r, ink.g, ink.b, 0.8 * at.alpha], at.clip);
            }
        }
        if let Some(url) = &f.url {
            links.push((r, url.clone()));
        }
        tips.push((r, f.name.clone()));
        x += d + p.between;
    }
}

fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect())
}

fn credit_lines(text: &mut Text, credits: &Credits, (header, source): (bool, Option<&str>), size: f32, width: f32, family: &str, center: bool) -> Vec<CreditLine> {
    let parts = crate::render::cell::layout::credit_parts(credits, header, source);
    let align = if center { Align::Center } else { Align::Left };
    let style = Style::new(size, 500, family).wrap(width).align(align);
    let mut out = Vec::new();
    let mut line = |text: &mut Text, s: &str, url: Option<String>, emphasis: bool| {
        out.push(CreditLine {
            shaped: text.shape(s, &style),
            links: url.map(|u| vec![(0..s.len(), u)]).unwrap_or_default(),
            emphasis,
            people: None,
        })
    };
    if let Some(w) = &parts.written {
        line(text, w, None, false);
    }
    if let Some(s) = &parts.source {
        line(text, s, None, true);
    }
    if let Some((short, url)) = &parts.provided {
        line(text, &format!("Lyrics provided by {short}"), url.clone(), true);
    }
    if let Some((credit, url)) = &parts.credit {
        line(text, credit, url.clone(), true);
    }
    let people = parts.distinct_people();
    if people.is_empty() {
        return out;
    }
    let d = (size * 1.7).round().max(8.0);
    let face_style = Style::new(d * 0.42, 600, family);
    let faces: Vec<Face> = people
        .iter()
        .map(|c| Face {
            name: c.name.clone(),
            url: c.url.clone(),
            avatar: c.avatar.clone(),
            initial: text.shape(&initial(&c.name), &face_style),
        })
        .collect();
    let shaped = text.shape("Credit:", &Style::new(size, 500, family));
    let (gap, between) = (size * 0.55, size * 0.35);
    let total = shaped.width + gap + faces.len() as f32 * (d + between) - between;
    let offset = if center { ((width - total) / 2.0).max(0.0) } else { 0.0 };
    out.push(CreditLine {
        shaped,
        links: Vec::new(),
        emphasis: false,
        people: Some(People {
            offset,
            gap,
            between,
            pad: size * 0.2,
            size: d,
            faces,
        }),
    });
    out
}
