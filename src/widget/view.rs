use std::time::Instant;

use super::options::{Fill, Ink, Options};
use crate::anim::{Rgb, Spring};
use crate::app::{App, LyricsState};
use crate::config::Config;
use crate::desktop::lyrics::{self, LyricsView};
use crate::desktop::motion;
use crate::desktop::paint::{NO_CLIP, Pen, Rect, TextAlign as Align};
use crate::desktop::renderer::{Frame, PostMask, Quad};
use crate::desktop::scenery::{self, Scenery};
use crate::desktop::text::Text;
use crate::render::{TextAlign, TextLook};
use crate::theme::Theme;

const SHOW_SECS: f64 = 0.28;

#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    pub content: Option<[f32; 4]>,
    pub clip: Option<[f32; 4]>,
    pub radius: Option<f32>,
    pub opacity: f32,
    pub visible: bool,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            content: None,
            clip: None,
            radius: None,
            opacity: 1.0,
            visible: true,
        }
    }
}

pub struct Ctx {
    pub size: (f32, f32),
    pub scale: f32,
    pub dt: f64,
    pub wall: f64,
    pub now: Instant,
}

pub struct View {
    lyrics: LyricsView,
    scenery: Scenery,
    pub frame: Frame,
    reveal: Spring,
    last_lyrics: usize,
    shown: f64,
    art_url: Option<String>,
    pub idle: bool,
}

impl Default for View {
    fn default() -> Self {
        let mut lyrics = LyricsView::default();
        lyrics.preload();
        Self {
            lyrics,
            scenery: Scenery::default(),
            frame: Frame::default(),
            reveal: Spring::new(0.0, 1.4, 1.0),
            last_lyrics: 0,
            shown: 0.0,
            art_url: None,
            idle: true,
        }
    }
}

fn scaled(r: [f32; 4], s: f32) -> Rect {
    Rect::new(r[0] * s, r[1] * s, r[2] * s, r[3] * s)
}

pub fn config(app: &Config, opts: &Options) -> Config {
    let mut cfg = app.clone();
    if let Some(f) = &opts.font {
        cfg.desktop.font_family = f.clone();
    }
    if let Some(w) = opts.font_weight {
        cfg.desktop.font_weight = w;
    }
    if let Some(px) = opts.font_size {
        cfg.desktop.text_size = px;
    }
    cfg
}

fn ink(app: &App, ink: Ink) -> Rgb {
    match ink {
        Ink::Theme => app.theme.text,
        Ink::Fixed(c) => c,
        Ink::Album => match app.artwork.as_ref() {
            Some(a) => {
                let mut look = app.cfg.appearance.clone();
                look.album_theming = true;
                Theme::build(&look, Some(a.palette), None).accent
            }
            None => app.theme.text,
        },
    }
}

pub fn look(app: &App, opts: &Options, text: Rgb) -> TextLook {
    let highlight = opts.highlight.map(|i| ink(app, i)).filter(|c| *c != text);
    TextLook {
        align: opts.align,
        padding: Some(opts.padding),
        focus: Some(opts.focus),
        line_height: opts.line_height,
        letter_spacing: opts.letter_spacing,
        italic: opts.italic,
        highlight,
        glow: highlight.or((opts.color != Ink::Theme).then_some(text)),
        inactive: opts.inactive_opacity,
        shadow: opts.shadow,
        outline: opts.outline,
    }
}

impl View {
    pub fn shown(&self) -> f32 {
        self.shown as f32
    }

    pub fn sync_artwork(&mut self, app: &App) {
        let url = app.artwork.as_ref().map(|a| a.url.clone());
        if url == self.art_url {
            return;
        }
        self.art_url = url.clone();
        let colors = match app.artwork.as_ref() {
            Some(a) => scenery::extract(&a.image),
            None => scenery::RHYLO.map(|c| (c, 1.0 / 6.0)),
        };
        self.scenery.set_palette(url, colors);
    }

    pub fn wanted(&self, app: &App, opts: &Options, geo: &Geometry) -> bool {
        geo.visible && !(opts.hide_when_idle && idle(app))
    }

    pub fn settled_hidden(&self, app: &App, opts: &Options, geo: &Geometry) -> bool {
        !self.wanted(app, opts, geo) && self.shown <= 0.0
    }

    pub fn build(&mut self, app: &mut App, text: &mut Text, opts: &Options, geo: &Geometry, ctx: &Ctx) -> bool {
        let s = ctx.scale;
        let (w, h) = ctx.size;
        let full = Rect::new(0.0, 0.0, w, h);
        let cfg = config(&app.cfg, opts);
        let pace = motion::pace(cfg.desktop.animation_speed) as f64;
        self.sync_artwork(app);
        self.idle = idle(app);
        let want = if self.wanted(app, opts, geo) { 1.0 } else { 0.0 };
        let step = ctx.dt * pace / SHOW_SECS;
        self.shown = if want > self.shown { (self.shown + step).min(1.0) } else { (self.shown - step).max(0.0) };
        let mut animating = self.shown != want;
        let frame = &mut self.frame;
        frame.scene.clear();
        frame.overlay.clear();
        frame.lyrics_dirty = false;
        frame.blur = 0.0;
        frame.dim = 1.0;
        let content = geo.content.map(|r| scaled(r, s)).unwrap_or(full);
        let clip = geo.clip.or(opts.clip).map(|r| scaled(r, s)).unwrap_or(full);
        let playing = app.clock.is_playing();
        let scenery_on = opts.background == Fill::Scenery;
        if scenery_on {
            animating |= self.scenery.update(ctx.dt, playing, &cfg.desktop);
        }
        frame.scenery = self.scenery.uniform((w as u32, h as u32), &cfg.desktop, if scenery_on { opts.opacity } else { 0.0 });
        let family = cfg.desktop.font_family.trim().to_string();
        if opts.background == Fill::Solid {
            let c = opts.background_color;
            let mut pen = Pen {
                text,
                layer: &mut frame.scene,
                clip: NO_CLIP,
                edge: [0.0; 2],
                family: &family,
                scale: s,
            };
            pen.fill(full, [c[0], c[1], c[2], c[3] * opts.opacity], 0.0);
        }
        let ink_text = ink(app, opts.color);
        let look = look(app, opts, ink_text);
        let pad = opts.padding * s;
        let inner = Rect::new(content.x, content.y + pad, content.w, (content.h - pad * 2.0).max(1.0));
        let font_px = (cfg.desktop.text_size * s).max(8.0);
        let (pitch, gap) = crate::render::pixel::line_pitch(cfg.appearance.style, font_px, opts.line_height);
        let area = if opts.lines > 0 {
            let row = lyrics::row_height(&cfg, s);
            let tall = ((pitch * opts.lines as f32 / row).ceil() * row).min(content.h).max(font_px);
            Rect::new(inner.x, content.y + (content.h - tall) * opts.focus, inner.w, tall)
        } else {
            inner
        };
        let ready = matches!(app.lyrics, LyricsState::Ready { .. });
        let lyrics_id = app.prepared().map(|(_, id)| id).unwrap_or(0);
        if lyrics_id != self.last_lyrics {
            self.last_lyrics = lyrics_id;
            if !self.lyrics.restyled(&cfg) {
                self.reveal.snap(0.0);
            }
        }
        self.reveal.set_goal(if ready { 1.0 } else { 0.0 });
        self.reveal.step(ctx.dt * pace);
        animating |= !self.reveal.is_settled();
        if let Some((prepared, id)) = app.prepared() {
            let mut theme = app.theme;
            theme.text = ink_text;
            let t = app.song_time(ctx.now);
            let input = lyrics::Input {
                look: &look,
                prepared: &prepared,
                prepared_id: id,
                credits_in_header: false,
                credit_source: None,
                t,
                length: app.clock.duration.unwrap_or(0.0),
                wall: ctx.wall,
                dt: ctx.dt,
                cfg: &cfg,
                theme: &theme,
                follow: &app.follow,
                area,
                blend: false,
                scale: s,
                text: ink_text,
                reveal: self.reveal.position as f32,
                playing,
                hover: &[],
                press: None,
            };
            self.lyrics.drawing = std::mem::take(&mut frame.lyrics);
            let quad_at = frame.scene.quads.len();
            let out = self.lyrics.frame(&input, text, &mut frame.scene);
            frame.lyrics = std::mem::take(&mut self.lyrics.drawing);
            frame.lyrics_dirty = out.changed;
            if let Some((r, alpha)) = self.lyrics.placed {
                let window = area;
                let auto = if opts.lines > 0 { gap * 0.5 } else { (window.h * 0.14).min(110.0 * s) };
                let f = opts.inner_fade_size.map_or(auto, |px| (px * s).min(window.h * 0.5));
                let [top, bottom] = opts.inner_fade.map(|on| if on { f } else { 0.0 });
                frame.scene.quads.insert(quad_at, Quad {
                    rect: [r.x, r.y, r.w, r.h],
                    clip: [window.x, window.y, window.right(), window.bottom()],
                    extra: [2.0, alpha, 0.0, 0.0],
                    edge: [top, bottom, 0.0, 0.0],
                    ..Default::default()
                });
            }
            app.frame.base = out.base;
            app.frame.total = out.total;
            app.frame.viewport = out.viewport;
            app.frame.cursor_item = out.cursor_item;
            app.frame.animating = out.animating;
            animating |= out.animating;
        } else if let Some(idle_text) = opts.idle_text.as_deref().filter(|_| !matches!(app.lyrics, LyricsState::Loading)) {
            let mut pen = Pen {
                text,
                layer: &mut frame.scene,
                clip: [content.x, content.y, content.right(), content.bottom()],
                edge: [0.0; 2],
                family: &family,
                scale: s,
            };
            let width = (inner.w - pad * 2.0).max(1.0);
            let align = match look.align {
                Some(TextAlign::Left) => Align::Left,
                Some(TextAlign::Right) => Align::Right,
                _ => Align::Center,
            };
            let shaped = pen.shape(idle_text, cfg.desktop.text_size, cfg.desktop.font_weight, Some(width), align);
            let y = inner.y + (inner.h - shaped.height) * opts.focus;
            pen.shaped(&shaped, inner.x + pad, y, [ink_text.r, ink_text.g, ink_text.b, 0.72]);
        }
        let eased = motion::EASE.ease(self.shown as f32);
        frame.mask = Some(PostMask {
            clip: [clip.x, clip.y, clip.right(), clip.bottom()],
            radius: geo.radius.unwrap_or(opts.clip_radius) * s,
            opacity: geo.opacity.clamp(0.0, 1.0) * eased,
            fade: opts.fade_edges,
            feather: opts.fade_size * s,
        });
        app.dirty = false;
        animating
    }
}

pub fn idle(app: &App) -> bool {
    !matches!(app.lyrics, LyricsState::Ready { .. }) || !app.clock.is_playing()
}
