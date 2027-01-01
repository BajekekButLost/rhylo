use std::time::{Duration, Instant};

use super::options::{Fill, Ink, Input, Options, Part, Show};
use crate::anim::{Rgb, Spring};
use crate::app::{App, LyricsState};
use crate::config::Config;
use crate::desktop::animated::Wake;
use crate::desktop::artwork::{self, Artwork};
use crate::desktop::gpu::Gpu;
use crate::desktop::lyrics;
use crate::desktop::motion;
use crate::desktop::paint::{NO_CLIP, Pen, Rect, TextAlign as Align};
use crate::desktop::parts::{self, Embed, Parts};
use crate::desktop::renderer::{Frame, PostMask, Quad, Renderer};
use crate::desktop::scenery::Scenery;
use crate::desktop::text::{self, Text};
use crate::desktop::ui::{self, Ui};
use crate::render::{TextAlign, TextLook};
use crate::theme::Theme;

const SHOW_SECS: f64 = 0.28;
const PROGRESS_TICK: Duration = Duration::from_millis(250);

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
    pub leap: bool,
    pub wall: f64,
    pub now: Instant,
}

pub struct Canvas<'a> {
    pub gpu: &'a Gpu,
    pub renderer: &'a mut Renderer,
    pub text: &'a mut Text,
}

pub struct View {
    pub ui: Ui,
    pub artwork: Artwork,
    scenery: Scenery,
    pub frame: Frame,
    reveal: Spring,
    last_lyrics: usize,
    shown: f64,
    next_tick: Option<Instant>,
    pub cursor: Option<(f32, f32)>,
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
        padding: opts.padding,
        focus: opts.focus,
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

pub fn parts(cfg: &Config, opts: &Options) -> Parts {
    let app = Parts::of(cfg);
    let on = |part: Part, auto: bool| match opts.part(part) {
        Show::Off => false,
        Show::On => true,
        Show::Auto => auto,
    };
    let cover = on(Part::Cover, app.cover);
    let buttons = on(Part::Buttons, app.buttons);
    Parts {
        cover,
        art: cover && on(Part::Cover, app.art),
        title: on(Part::Title, app.title),
        progress: on(Part::Progress, app.progress),
        buttons,
        modes: on(Part::Modes, buttons),
        volume: on(Part::Volume, app.volume),
        lyrics: on(Part::Lyrics, app.lyrics),
        messages: on(Part::Messages, app.messages),
    }
}

fn plain(parts: &Parts, opts: &Options) -> bool {
    parts.only_lyrics() && opts.interactive == Input::Off && !opts.full
}

impl View {
    pub fn new(wake: Wake, client: reqwest::Client) -> Self {
        let mut ui = Ui::default();
        ui.lyrics.preload();
        Self {
            ui,
            artwork: Artwork::new(wake, client),
            scenery: Scenery::default(),
            frame: Frame::default(),
            reveal: Spring::new(0.0, 1.4, 1.0),
            last_lyrics: 0,
            shown: 0.0,
            next_tick: None,
            cursor: None,
        }
    }

    pub fn shown(&self) -> f32 {
        self.shown as f32
    }

    pub fn renewed(&mut self) {
        self.frame.lyrics = Default::default();
        self.ui.art = Default::default();
        self.artwork.forget();
    }

    pub fn tick(&mut self, app: &mut App, opts: &Options, hidden: bool, now: Instant) {
        if self.next_tick.is_some_and(|at| now >= at) {
            self.next_tick = None;
            app.dirty = true;
        }
        let covers = &mut self.artwork.animated;
        if !parts(&app.cfg, opts).cover {
            covers.stop();
            return;
        }
        covers.update(app, (self.ui.wants_immersive, self.ui.wants_upright), hidden, now);
        if let Some(text) = covers.notice.take() {
            app.notify(text);
        }
        if let Some((key, choice)) = covers.revised.take() {
            app.set_cover_choice(&key, Some(choice));
        }
        if covers.holding(now) {
            app.dirty = true;
        }
    }

    fn sync_artwork(&mut self, app: &App, canvas: &mut Canvas, now: Instant) -> bool {
        let mut stage = artwork::Stage {
            app,
            art: &mut self.ui.art,
            scenery: &mut self.scenery,
            gpu: Some(canvas.gpu),
            renderer: Some(canvas.renderer),
            now,
        };
        let holding = self.artwork.sync_still(&mut stage);
        self.artwork.sync_video(&mut stage, false);
        self.ui.cover_expected = self.artwork.animated.expecting();
        self.ui.covers = self.artwork.animated.availability();
        holding
    }

    pub fn wanted(&self, app: &App, opts: &Options, geo: &Geometry) -> bool {
        geo.visible && !(opts.hide_when_idle && idle(app))
    }

    pub fn settled_hidden(&self, app: &App, opts: &Options, geo: &Geometry) -> bool {
        !self.wanted(app, opts, geo) && self.shown <= 0.0
    }

    #[allow(clippy::too_many_arguments)]
    fn build_ui(&mut self, app: &mut App, text: &mut Text, opts: &Options, cfg: Config, parts: Parts, area: Rect, ctx: &Ctx) -> bool {
        let playing = app.clock.is_playing();
        self.ui.embed = Some(Embed {
            parts,
            area,
            look: look(app, opts, ink(app, opts.color)),
            ink: (opts.color != Ink::Theme).then(|| ink(app, opts.color)),
            lines: opts.lines,
            inner_fade: opts.inner_fade,
            inner_fade_size: opts.inner_fade_size,
            idle_text: opts.idle_text.clone(),
            clear: opts.background != Fill::Scenery || opts.opacity < 1.0,
        });
        let quality = cfg.desktop.scenery_quality.step();
        let every = cfg.desktop.scenery_fps;
        let inner = ui::Ctx {
            size: ctx.size,
            scale: ctx.scale,
            now: ctx.now,
            dt: ctx.dt,
            leap: ctx.leap,
            wall: ctx.wall,
            fullscreen: opts.full,
            cursor: self.cursor,
            cursor_hidden: self.cursor.is_none(),
            family: text::ui_family(&cfg.desktop.ui_font_family),
        };
        let own = std::mem::replace(&mut app.cfg, cfg);
        let built = self.ui.build(app, text, &mut self.frame, &inner);
        app.cfg = own;
        self.frame.scenery_step = quality;
        self.frame.scenery_every = if every == 0 { Duration::ZERO } else { Duration::from_secs_f64(1.0 / every as f64) };
        if playing && parts.progress {
            self.next_tick = Some(ctx.now + PROGRESS_TICK);
        }
        built.animating
    }

    pub fn build(&mut self, app: &mut App, canvas: &mut Canvas, opts: &Options, geo: &Geometry, ctx: &Ctx) -> bool {
        let s = ctx.scale;
        let (w, h) = ctx.size;
        let full = Rect::new(0.0, 0.0, w, h);
        let cfg = config(&app.cfg, opts);
        let pace = motion::pace(cfg.desktop.animation_speed) as f64;
        let holding = self.sync_artwork(app, canvas, ctx.now);
        let text = &mut *canvas.text;
        let want = if self.wanted(app, opts, geo) { 1.0 } else { 0.0 };
        self.shown = toward(self.shown, want, ctx.dt * pace / SHOW_SECS);
        let mut animating = self.shown != want || holding;
        let content = geo.content.map(|r| scaled(r, s)).unwrap_or(full);
        let clip = geo.clip.or(opts.clip).map(|r| scaled(r, s)).unwrap_or(full);
        let playing = app.clock.is_playing();
        let scenery_on = opts.background == Fill::Scenery;
        if scenery_on {
            animating |= self.scenery.update(ctx.dt, playing, &cfg.desktop);
        }
        self.frame.scenery = self.scenery.uniform((w as u32, h as u32), &cfg.desktop, if scenery_on { opts.opacity } else { 0.0 });
        let eased = motion::EASE.ease(self.shown as f32);
        let mask = PostMask {
            clip: [clip.x, clip.y, clip.right(), clip.bottom()],
            radius: geo.radius.unwrap_or(opts.clip_radius) * s,
            opacity: geo.opacity.clamp(0.0, 1.0) * eased,
            fade: opts.fade_edges,
            feather: opts.fade_size * s,
        };
        self.next_tick = None;
        let shown = parts(&cfg, opts);
        if !plain(&shown, opts) {
            animating |= self.build_ui(app, text, opts, cfg, shown, content, ctx);
            if opts.background == Fill::Solid {
                let c = opts.background_color;
                self.frame.scene.quads.insert(0, Quad {
                    rect: [0.0, 0.0, w, h],
                    fill: [c[0], c[1], c[2], c[3] * opts.opacity],
                    clip: NO_CLIP,
                    ..Default::default()
                });
                self.frame.scene.chunks.iter_mut().filter(|c| c.0 > 0).for_each(|c| c.0 += 1);
            }
            self.frame.overlay.fade((0, 0), mask.opacity);
            let whole = clip == full && mask.radius <= 0.0 && mask.opacity >= 1.0 && mask.fade == [false; 4];
            self.frame.mask = (!whole).then_some(mask);
            app.dirty = false;
            return animating;
        }
        let frame = &mut self.frame;
        frame.scene.clear();
        frame.overlay.clear();
        frame.lyrics_dirty = false;
        frame.blur = 0.0;
        frame.dim = 1.0;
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
        let pad = opts.padding.unwrap_or(0.0) * s;
        let inner = Rect::new(content.x, content.y + pad, content.w, (content.h - pad * 2.0).max(1.0));
        let (area, soft) = parts::lines_area(&cfg, &look, opts.lines, inner, content, s);
        let ready = matches!(app.lyrics, LyricsState::Ready { .. });
        let lyrics_id = app.prepared().map(|(_, id)| id).unwrap_or(0);
        if lyrics_id != self.last_lyrics {
            self.last_lyrics = lyrics_id;
            if !self.ui.lyrics.restyled(&cfg) {
                self.reveal.snap(0.0);
            }
        }
        self.reveal.set_goal(if ready { 1.0 } else { 0.0 });
        self.reveal.step(ctx.dt * pace);
        animating |= !self.reveal.is_settled();
        app.frame.animating = false;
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
            self.ui.lyrics.drawing = std::mem::take(&mut frame.lyrics);
            let quad_at = frame.scene.quads.len();
            let out = self.ui.lyrics.frame(&input, text, &mut frame.scene);
            frame.lyrics = std::mem::take(&mut self.ui.lyrics.drawing);
            frame.lyrics_dirty = out.changed;
            if let Some((r, alpha)) = self.ui.lyrics.placed {
                let window = area;
                let auto = soft.unwrap_or_else(|| parts::edge_fade(window, s));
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
            let y = inner.y + (inner.h - shaped.height) * opts.focus.unwrap_or(0.5);
            pen.shaped(&shaped, inner.x + pad, y, [ink_text.r, ink_text.g, ink_text.b, 0.72]);
        }
        frame.mask = Some(mask);
        app.dirty = false;
        animating
    }
}

pub fn idle(app: &App) -> bool {
    !matches!(app.lyrics, LyricsState::Ready { .. }) || !app.clock.is_playing()
}

fn toward(from: f64, goal: f64, step: f64) -> f64 {
    from + (goal - from).clamp(-step, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_stops_at_its_goal() {
        assert_eq!(toward(1.0, 1.0, 0.06), 1.0);
        assert_eq!(toward(0.0, 0.0, 7.0), 0.0);
        assert_eq!(toward(0.5, 1.0, 0.1), 0.6);
        assert_eq!(toward(0.5, 0.0, 0.1), 0.4);
        assert_eq!(toward(0.2, 1.0, 7.0), 1.0);
        assert_eq!(toward(0.2, 0.0, 7.0), 0.0);
    }
}
