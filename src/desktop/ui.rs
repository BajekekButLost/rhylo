use std::time::Instant;

use winit::window::CursorIcon;

use super::icons::Icon;
use super::logo::{self, Tint, Variant};
use super::lyrics::{self, LyricsView};
use super::motion::{self, Motion};
use super::paint::{Color, Cover, NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color, rgba, with_alpha};
use super::parts::{self, Embed, Parts, Strip};
use super::previews::Reel;
use super::renderer::Frame;
use super::scroll::Scrolls;
use super::text::Text;
use crate::anim::{Rgb, Spring};
use crate::app::{App, LyricsState, Overlay};
use crate::config::{ClickSeek, HoverHighlight, ImmersiveCover, SongSide, ToastPosition, VisualStyle};
use crate::render::effects::bloom;
use crate::player::{Repeat, Status};
use crate::ui::draw::{Target, credit_source, fmt_time, header_source};
use crate::ui::keys::Action;

pub const BRAND: Rgb = Rgb::new(0.97, 0.45, 0.52);
const SONG_SPLIT: f32 = 0.4;
const EXPANDED_SONG_SPLIT: f32 = 0.5;

const STATUS_H: f32 = 50.0;
const STATUS_PILL: f32 = 30.0;
const STATUS_MARGIN: f32 = 12.0;
const STATUS_PAD: f32 = 12.0;
const STATUS_ICON_GAP: f32 = 7.0;
const STATUS_GAP: f32 = 4.0;
const STATUS_ICON: f32 = 14.0;
const STATUS_TEXT: f32 = 12.5;
const DOCK_BOTTOM_BELOW: f32 = 1080.0;
const CORNER_NEAR: f32 = 18.0;
const CORNER_FAR: f32 = 260.0;
const LYRIC_BOXES: usize = 2;
const LYRIC_TINTS: usize = 8;
const TIP_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

type StatusPart<'a> = (String, Option<Icon>, Option<Action>, Option<&'a str>);

#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    Action(Action),
    Target(Target),
    Guide(Target),
    Seek,
    Volume,
    Lyric(f64),
    Link(String),
    Drag,
    Modal,
    Backdrop,
    Dock,
    NavCollapse,
    Search,
    ClearSearch,
    Found(usize),
    Close,
    Key(usize, crossterm::event::KeyCode),
    Set(usize, crate::ui::settings::Direct),
    Slider(usize, Rect),
    GuideArea,
    RowKey(usize, crossterm::event::KeyCode),
    GuideKey(usize, crossterm::event::KeyCode),
    GuideSave,
    GuideNext,
    GuideSkip,
    GuideBack,
    GuideJump(usize),
    GuideSet(usize, crate::ui::settings::Direct),
    GuideSlider(usize, Rect),
    GuideFont(String),
    GuideFold(bool),
    Menu(usize),
    MenuButton(usize, usize),
    MenuArea,
    PlayerPick(usize),
    PlayerArea,
    CheckArea,
    CheckFrame,
    CheckDismiss,
    Ndi(super::ndi_view::Command),
    Lab(super::lab::Press),
}

pub struct Ctx {
    pub size: (f32, f32),
    pub scale: f32,
    pub now: Instant,
    pub dt: f64,
    pub leap: bool,
    pub wall: f64,
    pub fullscreen: bool,
    pub cursor: Option<(f32, f32)>,
    pub cursor_hidden: bool,
    pub family: String,
}

#[derive(Clone, Copy)]
pub struct Ink {
    pub text: Rgb,
    pub accent: Rgb,
    pub tint: Rgb,
    pub sheer: Rgb,
}

impl Ink {
    pub fn of(app: &App) -> Self {
        Self::with(if app.artwork.is_some() && app.cfg.appearance.album_theming { app.theme.accent } else { BRAND })
    }

    pub fn with(accent: Rgb) -> Self {
        let text = Rgb::new(0.97, 0.97, 0.99).mix(accent, 0.05);
        Self {
            text,
            accent,
            tint: Rgb::new(0.085, 0.085, 0.1).mix(accent, 0.12),
            sheer: Rgb::new(0.62, 0.62, 0.66).mix(accent, 0.3),
        }
    }

    pub fn t(&self, a: f32) -> Color {
        rgba(self.text, a)
    }

    pub fn a(&self, a: f32) -> Color {
        rgba(self.accent, a)
    }

    pub fn on_accent(&self, a: f32) -> Color {
        if self.accent.luminance() > 0.4 { [0.05, 0.05, 0.07, a] } else { self.t(a) }
    }

    pub fn rim(&self, a: f32) -> Color {
        rgba(Rgb::new(1.0, 1.0, 1.0).mix(self.accent, 0.12), a)
    }

    pub fn panel(&self, radius: f32, scale: f32) -> Panel {
        Panel {
            fill: rgba(self.tint, 0.36),
            radius,
            border: scale.max(1.0),
            stroke: self.rim(0.55),
            shadow: 22.0 * scale,
            shadow_alpha: 0.3,
            glass: 1.0,
            rim: 1.0,
            sheen: 0.045,
            cap: 0.2,
            inset: 0.0,
        }
    }

    pub fn control(&self, radius: f32, scale: f32, hot: f32, down: f32) -> Panel {
        Panel {
            fill: rgba(self.sheer, 0.2 + 0.08 * hot - 0.08 * down),
            radius,
            border: scale.max(1.0),
            stroke: self.rim(0.26 + 0.22 * hot - 0.1 * down),
            shadow: (8.0 + 4.0 * hot - 4.0 * down) * scale,
            shadow_alpha: 0.2,
            glass: 1.0,
            rim: 1.0,
            sheen: 0.07 + 0.04 * hot - 0.05 * down,
            cap: 0.26 + 0.05 * hot - 0.06 * down,
            inset: down,
        }
    }

    pub fn chip(&self, radius: f32, scale: f32, hot: f32, down: f32) -> Panel {
        Panel {
            fill: rgba(self.sheer, 0.1 + 0.1 * hot - 0.04 * down),
            stroke: self.rim(0.16 + 0.24 * hot - 0.06 * down),
            shadow: (4.0 + 2.0 * hot) * scale,
            shadow_alpha: 0.12,
            sheen: 0.025 + 0.045 * hot - 0.02 * down,
            cap: 0.24 + 0.04 * hot - 0.04 * down,
            ..self.control(radius, scale, hot, down)
        }
    }

    pub fn bar_chip(&self, radius: f32, scale: f32, hot: f32, down: f32) -> Panel {
        Panel {
            border: 0.0,
            stroke: [0.0; 4],
            shadow: 0.0,
            shadow_alpha: 0.0,
            rim: 0.0,
            sheen: 0.0,
            cap: 0.0,
            inset: 0.0,
            ..self.chip(radius, scale, hot, down)
        }
    }

    pub fn lens(&self, radius: f32, scale: f32) -> Panel {
        Panel {
            fill: rgba(self.sheer, 0.34),
            stroke: self.rim(0.55),
            shadow: 5.0 * scale,
            shadow_alpha: 0.22,
            sheen: 0.12,
            cap: 0.34,
            ..self.control(radius, scale, 0.0, 0.0)
        }
    }

    pub fn bright(&self) -> Rgb {
        let l = self.accent.luminance();
        self.accent.mix(Rgb::WHITE, (0.62 - l).clamp(0.18, 0.5))
    }

    pub fn gloss(&self, fill: Color, radius: f32, scale: f32) -> Panel {
        Panel {
            border: scale.max(1.0),
            stroke: with_alpha([1.0, 1.0, 1.0, 0.55], fill[3]),
            rim: 1.0,
            sheen: 0.16 * fill[3],
            ..Panel::flat(fill, radius)
        }
    }

    pub fn knob(&self, radius: f32, scale: f32) -> Panel {
        Panel {
            border: scale.max(1.0),
            stroke: [1.0, 1.0, 1.0, 1.0],
            shadow: 7.0 * scale,
            shadow_alpha: 0.36,
            rim: 1.0,
            sheen: 0.6,
            ..Panel::flat(rgba(Rgb::new(0.84, 0.84, 0.87).mix(self.accent, 0.06), 1.0), radius)
        }
    }

    pub fn well(&self, radius: f32, scale: f32) -> Panel {
        Panel {
            fill: self.t(0.06),
            stroke: self.rim(0.13),
            sheen: 0.0,
            inset: 0.3,
            ..self.pane(radius, scale, 0.0)
        }
    }

    pub fn button(&self, radius: f32, scale: f32, hot: f32, down: f32) -> Panel {
        Panel {
            fill: self.t(0.08 + 0.06 * hot - 0.03 * down),
            stroke: self.rim(0.17 + 0.16 * hot - 0.05 * down),
            shadow: 4.0 * scale,
            shadow_alpha: 0.1 * (1.0 - down),
            sheen: 0.025 + 0.03 * hot - 0.02 * down,
            inset: down,
            ..self.pane(radius, scale, 0.0)
        }
    }

    pub fn tinted(&self, radius: f32, scale: f32, hot: f32) -> Panel {
        Panel {
            fill: self.a(0.2 + 0.08 * hot),
            stroke: self.rim(0.2 + 0.12 * hot),
            sheen: 0.03 + 0.02 * hot,
            ..self.pane(radius, scale, 0.0)
        }
    }

    pub fn pane(&self, radius: f32, scale: f32, hot: f32) -> Panel {
        Panel {
            fill: self.t(0.045 + 0.035 * hot),
            radius,
            border: scale.max(1.0),
            stroke: self.rim(0.1 + 0.08 * hot),
            rim: 1.0,
            sheen: 0.012 + 0.01 * hot,
            ..Panel::flat([0.0; 4], radius)
        }
    }
}

#[derive(Default)]
pub struct Art {
    current: Option<u32>,
    previous: Option<u32>,
    generation: i64,
    used: u32,
    clips: [Option<Clip>; 2],
    fading: [Option<Clip>; 2],
    clip_ids: i64,
}

struct ClipDraw {
    tex: u32,
    fade: f32,
    aspect: f32,
    under: Option<(u32, f32)>,
}

fn paint_clip(pen: &mut Pen, clip: Option<ClipDraw>, r: Rect, radius: f32, alpha: f32) {
    let Some(d) = clip else { return };
    if d.fade >= 1.0 || d.under.is_some() {
        pen.shadow_only();
    }
    if let Some((tex, aspect)) = d.under {
        pen.video(r, radius, alpha, tex, aspect);
    }
    pen.video(r, radius, alpha * d.fade, d.tex, d.aspect);
}

#[derive(Debug, Clone, Copy)]
pub struct Clip {
    pub aspect: f32,
    pub tex: u32,
    id: i64,
    instant: bool,
    source: u64,
    shown: bool,
}

impl Art {
    pub fn current(&self) -> Option<u32> {
        self.current
    }

    pub fn change(&mut self, image: bool) -> u32 {
        self.previous = self.current;
        self.generation += 1;
        if image {
            self.used = if self.current.is_some() { 1 - self.used } else { self.used };
            self.current = Some(self.used);
            self.clips[self.used as usize] = None;
            self.fading[self.used as usize] = None;
        } else {
            self.current = None;
        }
        self.used
    }

    pub fn clip(&self, slot: u32) -> Option<Clip> {
        self.clips[slot.min(1) as usize]
    }

    fn visible(&self, slot: u32) -> bool {
        self.clip(slot).is_some_and(|c| c.shown)
    }

    pub fn show_clip(&mut self, aspect: f32, instant: bool, source: u64) -> Option<u32> {
        let slot = self.current? as usize;
        if let Some(c) = self.clips[slot].as_mut()
            && c.source == source
        {
            c.aspect = aspect;
            c.shown = true;
            return Some(c.tex);
        }
        let old = self.clips[slot].take();
        let tex = match old {
            Some(o) => slot as u32 * 2 + (1 - o.tex % 2),
            None => self.fading[slot].map(|f| slot as u32 * 2 + (1 - f.tex % 2)).unwrap_or(slot as u32 * 2),
        };
        if old.is_some() {
            self.fading[slot] = old;
        }
        self.clip_ids += 1;
        self.clips[slot] = Some(Clip {
            aspect,
            tex,
            id: self.clip_ids,
            instant: instant && old.is_none(),
            source,
            shown: true,
        });
        Some(tex)
    }

    pub fn hide_clip(&mut self) {
        if let Some(slot) = self.current {
            self.clips[slot as usize] = None;
            self.fading[slot as usize] = None;
        }
    }

    pub fn fade_clip(&mut self) {
        if let Some(c) = self.current.and_then(|slot| self.clips[slot as usize].as_mut()) {
            c.shown = false;
        }
    }
}

pub struct Ui {
    pub art: Art,
    layout_in: f32,
    status_in: f32,
    pub lyrics: LyricsView,
    pub hits: Vec<(Rect, Hit)>,
    pub scrub: Option<f64>,
    pub volume_drag: Option<f64>,
    pub hover: Option<Hit>,
    pub cursor: Option<(f32, f32)>,
    toast_text: String,
    avoid: Vec<Rect>,
    pub motion: Motion,
    pub pressed: Option<(f32, f32)>,
    pub dragging: Option<(usize, Rect)>,
    reveal: Spring,
    last_lyrics: usize,
    pub bar: Option<Rect>,
    pub volume_bar: Option<Rect>,
    pub guide_rect: Option<Rect>,
    pub fields: Vec<Rect>,
    pub docked: bool,
    pub dock: Rect,
    pub dock_k: f32,
    pub dock_bottom: f32,
    pub nav_collapsed: bool,
    pub nav_choice: Option<bool>,
    pub nav_narrow: Option<bool>,
    pub results: super::settings_view::Results,
    pub ndi: super::ndi_view::Page,
    pub field_scroll: std::collections::HashMap<u64, f32>,
    pub placed_fields: Vec<super::field::Placed>,
    tips: Vec<(Rect, String)>,
    tip: Option<(String, Rect, Instant)>,
    tip_shown: Option<(String, Rect)>,
    pub menu: Option<super::menu::Menu>,
    pub popover: super::player_menu::Popover,
    pub modal_rect: Option<Rect>,
    pub corner: Option<Rect>,
    pub song_right: bool,
    pub last_item: Option<usize>,
    pub scroll: Scrolls,
    pub keyboard: bool,
    pub focus: f32,
    pub logo: Variant,
    pub logo_tint: Tint,
    logo_dark: f32,
    lyric_slot: Option<(usize, Rect, [f32; 4])>,
    lyric_hover: Vec<(f64, f32, Rect)>,
    lyric_press: Option<(f64, f32)>,
    dock_moving: bool,
    lyric_marks: Vec<(Rect, f64)>,
    immersive: Option<Rect>,
    immersive_k: f32,
    split_k: f32,
    pub wants_immersive: bool,
    pub wants_upright: bool,
    pub cover_expected: bool,
    pub check: Option<std::sync::Arc<crate::providers::spicy_sdk::ChallengeFrame>>,
    pub check_frame: Option<(Rect, (u32, u32))>,
    pub tour: super::tour::State,
    pub scenery_light: f32,
    pub intro_hiding: bool,
    pub intro_on: bool,
    pub covers: super::animated::Availability,
    pub posters: super::posters::Posters,
    pub reels: [Option<Reel>; 2],
    pub live_reels: [Option<(Reel, f32)>; 2],
    pub last_reel: Option<(Reel, f32)>,
    pub dropping: bool,
    pub embed: Option<Embed>,
    parts: Parts,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            art: Art::default(),
            layout_in: 1.0,
            status_in: 1.0,
            lyrics: LyricsView::default(),
            hits: Vec::new(),
            scrub: None,
            volume_drag: None,
            hover: None,
            cursor: None,
            toast_text: String::new(),
            avoid: Vec::new(),
            motion: Motion::default(),
            pressed: None,
            dragging: None,
            reveal: Spring::new(0.0, 1.4, 1.0),
            last_lyrics: 0,
            bar: None,
            volume_bar: None,
            guide_rect: None,
            fields: Vec::new(),
            docked: false,
            dock: Rect::new(0.0, 0.0, 0.0, 0.0),
            dock_k: 0.0,
            dock_bottom: 0.0,
            nav_collapsed: false,
            nav_choice: None,
            nav_narrow: None,
            results: Default::default(),
            ndi: Default::default(),
            field_scroll: std::collections::HashMap::new(),
            placed_fields: Vec::new(),
            tips: Vec::new(),
            tip: None,
            tip_shown: None,
            menu: None,
            popover: Default::default(),
            modal_rect: None,
            corner: None,
            song_right: false,
            last_item: None,
            scroll: Scrolls::default(),
            keyboard: false,
            focus: 0.0,
            logo: Variant::Light,
            logo_tint: Tint::BRAND,
            logo_dark: 0.0,
            lyric_slot: None,
            lyric_hover: Vec::new(),
            lyric_press: None,
            dock_moving: false,
            lyric_marks: Vec::new(),
            immersive: None,
            immersive_k: 0.0,
            split_k: 0.0,
            wants_immersive: false,
            wants_upright: false,
            cover_expected: false,
            check: None,
            check_frame: None,
            tour: super::tour::State::default(),
            scenery_light: 1.0,
            intro_hiding: false,
            intro_on: false,
            covers: Default::default(),
            posters: Default::default(),
            reels: [None, None],
            live_reels: [None, None],
            last_reel: None,
            dropping: false,
            embed: None,
            parts: Parts::of(&crate::config::Config::default()),
        }
    }
}

pub struct Built {
    pub animating: bool,
}

impl Ui {
    pub fn beside_dock(&self, app: &App, x: f32, y: f32) -> bool {
        self.docked && matches!(app.overlay, Overlay::Settings(_)) && !self.dock.contains(x, y)
    }

    pub fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| h.clone())
    }

    pub fn cursor_icon(&self, x: f32, y: f32, lyric_seek: bool) -> CursorIcon {
        if self.scrub.is_some() || self.volume_drag.is_some() || self.dragging.is_some() {
            return CursorIcon::Grabbing;
        }
        let hit = self.hits.iter().rev().find(|(r, _)| r.contains(x, y));
        let field = self.fields.iter().any(|r| r.contains(x, y));
        match hit.map(|(_, h)| h) {
            Some(Hit::Seek | Hit::Volume | Hit::Slider(..) | Hit::GuideSlider(..)) => CursorIcon::Grab,
            Some(Hit::Key(..) | Hit::Target(_) | Hit::Guide(_) | Hit::Search) if field => CursorIcon::Text,
            Some(Hit::Lyric(_)) if lyric_seek => CursorIcon::Pointer,
            Some(Hit::Lyric(_) | Hit::Drag | Hit::Modal | Hit::GuideArea | Hit::MenuArea | Hit::PlayerArea | Hit::CheckArea | Hit::CheckFrame) | None => CursorIcon::Default,
            Some(_) => CursorIcon::Pointer,
        }
    }

    pub fn start(&mut self, dt: f64, cursor: Option<(f32, f32)>) {
        self.hits.clear();
        self.tips.clear();
        self.fields.clear();
        self.placed_fields.clear();
        self.cursor = cursor;
        self.motion.begin(dt, 1.0);
        self.scroll.begin(dt);
    }

    pub fn lyric_rects(&self) -> impl Iterator<Item = Rect> + '_ {
        self.lyric_marks.iter().map(|(r, _)| *r)
    }

    pub fn part_rects(&self) -> Vec<(&'static str, Rect)> {
        let lyrics = self.lyric_slot.map(|(_, r, _)| r);
        let canvas = self.lyrics.placed.filter(|_| lyrics.is_some()).map(|(r, _)| r);
        let dock = (self.docked && self.modal_rect.is_some()).then_some(self.dock);
        let mut out: Vec<(&'static str, Rect)> = [
            ("lyrics canvas", canvas),
            ("lyrics", lyrics),
            ("immersive cover", self.immersive),
            ("progress", self.bar),
            ("volume", self.volume_bar),
            ("tour", self.guide_rect),
            ("dialog", self.modal_rect),
            ("dock", dock),
            ("corner button", self.corner),
        ]
        .into_iter()
        .filter_map(|(name, r)| Some((name, r?)))
        .collect();
        out.extend(self.avoid.iter().map(|r| ("kept clear", *r)));
        out
    }

    fn hovered(&self, r: Rect, ctx: &Ctx) -> bool {
        ctx.cursor.is_some_and(|(x, y)| r.contains(x, y))
    }

    pub fn hover(&mut self, tag: &str, index: usize, r: Rect) -> f32 {
        let on = self.cursor.is_some_and(|(x, y)| r.contains(x, y));
        self.motion.hover(motion::key(tag, index), on)
    }

    pub fn press(&mut self, tag: &str, index: usize, r: Rect) -> f32 {
        let on = self.pressed.is_some_and(|(x, y)| r.contains(x, y)) && self.cursor.is_some_and(|(x, y)| r.contains(x, y));
        self.motion.press(motion::key(tag, index), on)
    }

    pub fn tip(&mut self, r: Rect, text: &str) {
        self.tips.push((r, text.to_string()));
    }

    pub fn marks(&self) -> (usize, usize) {
        (self.hits.len(), self.tips.len())
    }

    pub fn rewind(&mut self, (hits, tips): (usize, usize)) {
        self.hits.truncate(hits);
        self.tips.truncate(tips);
    }

    fn draw_tip(&mut self, pen: &mut Pen, ink: &Ink, ctx: &Ctx) -> bool {
        let s = pen.scale;
        let same = |a: &Rect, b: &Rect| (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0;
        let top = ctx.cursor.and_then(|(x, y)| self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(r, _)| *r));
        let under = top.and_then(|t| self.tips.iter().rev().find(|(r, _)| same(r, &t) && (r.w - t.w).abs() < 1.0).cloned());
        match under {
            Some((r, text)) => {
                if !self.tip.as_ref().is_some_and(|(t, tr, _)| *t == text && same(tr, &r)) {
                    self.tip = Some((text, r, ctx.now));
                }
            }
            None => self.tip = None,
        }
        let mut waiting = false;
        let show = match &self.tip {
            Some((text, r, since)) if self.pressed.is_none() => {
                if ctx.now.saturating_duration_since(*since) >= TIP_DELAY {
                    self.tip_shown = Some((text.clone(), *r));
                    true
                } else {
                    waiting = true;
                    false
                }
            }
            _ => false,
        };
        let k = self.motion.toward(motion::key("tooltip", 0), show, motion::POP_IN, motion::POP_OUT, motion::EASE_OUT);
        let Some((text, r)) = self.tip_shown.clone() else { return waiting };
        if k <= 0.0 {
            if !show {
                self.tip_shown = None;
            }
            return waiting;
        }
        let w = pen.measure(&text, 12.5, 600) + 20.0 * s;
        let h = 26.0 * s;
        let (sw, sh) = ctx.size;
        let below = r.bottom() + 8.0 * s;
        let y = if below + h > sh - 4.0 * s { r.y - 8.0 * s - h } else { below };
        let x = (r.x + r.w / 2.0 - w / 2.0).clamp(4.0 * s, (sw - w - 4.0 * s).max(4.0 * s));
        let y = y + (1.0 - k) * 4.0 * s * if y < r.y { 1.0 } else { -1.0 };
        let b = Rect::new(x, y, w, h);
        let mark = pen.layer.mark();
        pen.panel(b, &Panel { shadow: 12.0 * s, ..ink.panel(h / 2.0, s) }.faded(k));
        pen.label_mid_center(&text, b.x + b.w / 2.0, b.y + b.h / 2.0, 12.5, 600, ink.t(0.95 * k));
        let anchor = (r.x + r.w / 2.0, if b.y < r.y { b.bottom() } else { b.y });
        pen.layer.transform(mark, anchor, 0.94 + 0.06 * k, (0.0, 0.0));
        waiting
    }

    pub fn clip_hits(&mut self, from: usize, view: Rect) {
        let mut i = from;
        while i < self.hits.len() {
            match self.hits[i].0.intersect(&view) {
                Some(r) => {
                    self.hits[i].0 = r;
                    i += 1;
                }
                None => {
                    self.hits.remove(i);
                }
            }
        }
    }

    pub fn build(&mut self, app: &mut App, text: &mut Text, frame: &mut Frame, ctx: &Ctx) -> Built {
        self.hits.clear();
        self.avoid.clear();
        self.placed_fields.clear();
        self.fields.clear();
        self.tips.clear();
        self.cursor = if self.popover.covers(ctx.cursor) { None } else { ctx.cursor };
        let chip_ready = self.popover.face.is_some() && self.status_in >= 1.0 && app.cfg.appearance.show_status && !ctx.fullscreen && app.guide.is_none();
        if matches!(app.overlay, Overlay::Players { .. }) && chip_ready {
            app.overlay = Overlay::None;
            if self.popover.open {
                self.popover.open = false;
            } else {
                self.popover.show(app);
            }
        }
        self.bar = None;
        self.volume_bar = None;
        self.guide_rect = None;
        self.modal_rect = None;
        self.lyric_slot = None;
        self.lyric_marks.clear();
        frame.scene.clear();
        frame.overlay.clear();
        frame.lyrics_dirty = false;
        let ink = Ink::of(app);
        let s = ctx.scale;
        let (w, h) = ctx.size;
        let embedded = self.embed.is_some();
        let shown = self.embed.as_ref().map_or_else(|| Parts::of(&app.cfg), |e| e.parts);
        let view = self.embed.as_ref().map_or(Rect::new(0.0, 0.0, w, h), |e| e.area);
        app.volume_slider = shown.volume && app.volume().is_some() && parts::volume_fits(embedded, view.w, s);
        self.parts = Parts { volume: app.volume_slider, ..shown };
        if !app.volume_slider {
            self.volume_drag = None;
        }
        let mut animating = false;

        if ctx.leap {
            self.motion.leap(ctx.dt, app.cfg.desktop.animation_speed);
        } else {
            self.motion.begin(ctx.dt, app.cfg.desktop.animation_speed);
        }
        self.scroll.begin(ctx.dt);
        self.posters.begin();
        self.reels = [None, None];
        self.focus = self.motion.toward(motion::key("focus-visible", 0), self.keyboard, motion::HOVER_IN, motion::HOVER_OUT, motion::EASE);
        self.logo_dark = self.motion.latch(motion::key("logo-dark", 0), self.logo == Variant::Dark, motion::OPEN * 2.5, motion::OPEN * 2.5, motion::EASE);
        let overlay_open = !matches!(app.overlay, Overlay::None);
        let modal = self.motion.toward(motion::key("modal", 0), overlay_open, motion::OPEN, motion::CLOSE, motion::EASE_OUT);
        if !overlay_open && modal <= 0.0 {
            app.closing = None;
        }

        let settings_open = matches!(app.overlay, Overlay::Settings(_));
        let dock_full = (w * 0.55).clamp(620.0 * s, 860.0 * s).min(w * 0.66);
        let dock_tall = (h * 0.58).clamp(380.0 * s, 640.0 * s).min(h * 0.72);
        let below = self.motion.toward(motion::key("settings-dock-bottom", 0), w < DOCK_BOTTOM_BELOW * s, motion::OPEN, motion::CLOSE, motion::EASE_OUT);
        self.dock_bottom = below;
        let mix = |a: f32, b: f32| a + (b - a) * below;
        self.dock = Rect::new(mix(w - dock_full, 0.0), mix(0.0, h - dock_tall), mix(dock_full, w), mix(h, dock_tall));
        self.dock_k = self.motion.toward(motion::key("settings-docked", 0), self.docked, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
        let dock_k = self.motion.toward(motion::key("settings-dock", 0), self.docked && settings_open, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
        if app.guide.is_none() {
            self.tour = super::tour::State::default();
        }
        let split_now = SONG_SPLIT + (EXPANDED_SONG_SPLIT - SONG_SPLIT) * self.split_k;
        let lyric_left = w * split_now + if ctx.fullscreen { 72.0 } else { 40.0 } * s + self.lyrics.inset.unwrap_or(0.0);
        let stage = super::tour::stage(self, app, (w, h), s, (split_now, lyric_left));
        self.scenery_light = stage.as_ref().map_or(1.0, |st| st.light);
        let side = match stage.as_ref() {
            Some(st) => !st.narrow,
            None => !self.parts.lyrics || super::tour::wide_layout(app, view.w, s),
        };
        let top = stage.as_ref().map(|st| st.top);
        let shrunk = |k: f32| {
            let base = Rect::new(view.x, view.y, view.w - dock_full * k * (1.0 - below), view.h - dock_tall * k * below);
            top.map_or(base, |t| Rect::new(base.x, base.y, base.w, base.h.min(t.h)))
        };
        let content = shrunk(dock_k);
        let status_shown = app.cfg.appearance.show_status && !embedded && !ctx.fullscreen &&!(self.docked && settings_open) && app.guide.is_none() && !self.intro_hiding;
        self.status_in = 1.0 - self.motion.latch(motion::key("status-hidden", 0), !status_shown, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
        if !status_shown || overlay_open || app.guide.is_some() {
            self.popover.open = false;
        }
        self.popover.focus = self.popover.focus.min(app.players.len());
        self.popover.k = self.motion.toward(motion::key("player-pop", 0), self.popover.open, motion::POPOVER_IN, motion::POPOVER_OUT, motion::SNAP);
        let status_h = STATUS_H * s * self.status_in;
        let body_of = |c: Rect| Rect::new(c.x, c.y, c.w, c.h - status_h);
        let body = body_of(content);

        let ready = matches!(app.lyrics, LyricsState::Ready { .. });
        let lyrics_id = app.prepared().map(|(_, id)| id).unwrap_or(0);
        if lyrics_id != self.last_lyrics {
            self.last_lyrics = lyrics_id;
            if !self.lyrics.restyled(&app.cfg) {
                self.reveal.snap(0.0);
            }
        }
        self.reveal.set_goal(if ready { 1.0 } else { 0.0 });
        self.reveal.step(ctx.dt * motion::pace(app.cfg.desktop.animation_speed) as f64);
        animating |= !self.reveal.is_settled();

        let header = self.parts.header() && app.track.is_some();
        let strip = self.embed.as_ref().and_then(|_| {
            let parts = if header { self.parts } else { Parts { cover: false, title: false, ..self.parts } };
            Strip::wanted(&parts, view, s).then(|| Strip::new(&parts, view, s))
        });
        let gone = stage.as_ref().map_or(1.0, |st| st.gone * st.world);
        let (lyrics_dx, song_dx) = stage.as_ref().map_or((0.0, 0.0), |st| (st.lyrics_dx, st.song_dx));
        let (lyrics_on, song_on) = stage.as_ref().map_or((self.parts.lyrics, true), |st| (st.lyrics_on, st.song_on));
        let side_k = self.motion.latch(motion::key("side-layout", 0), side, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
        let may_immerse = !embedded || (self.parts.cover && self.parts.lyrics && strip.is_none());
        let mode = if may_immerse { app.cfg.desktop.immersive_cover } else { ImmersiveCover::Off };
        let animated_shown = self.art.current.is_some_and(|slot| self.art.visible(slot));
        let narrow_tour = stage.as_ref().is_some_and(|st| st.narrow);
        let song_only = narrow_tour && !lyrics_on;
        let immersive_on = !narrow_tour
            && match mode {
                ImmersiveCover::Off => false,
                ImmersiveCover::On => true,
                ImmersiveCover::Animated => animated_shown || (self.immersive_k > 0.0 && self.cover_expected),
            };
        let expand = match app.cfg.desktop.expand_immersive_cover {
            ImmersiveCover::Off => false,
            ImmersiveCover::On => true,
            ImmersiveCover::Animated => animated_shown || (self.split_k > 0.0 && self.cover_expected),
        };
        let tour_big = song_only
            && self.parts.art
            && match mode {
                ImmersiveCover::Off => false,
                ImmersiveCover::On => true,
                ImmersiveCover::Animated => animated_shown || self.cover_expected,
            };
        self.wants_upright = song_only && mode != ImmersiveCover::Off;
        self.wants_immersive = (side && mode != ImmersiveCover::Off) || self.wants_upright;
        self.immersive_k = self.motion.latch(motion::key("immersive-cover", 0), immersive_on, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
        animating |= self.immersive_k > 0.0 && self.immersive_k < 1.0;
        let expanded = immersive_on && expand && self.parts.art && self.art.current().is_some();
        let split_k = self.motion.latch(motion::key("immersive-split", 0), expanded, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
        self.split_k = split_k;
        let split_moving = split_k > 0.0 && split_k < 1.0;
        animating |= split_moving;
        let whole = !self.parts.lyrics;
        let split_at = |k: f32| if whole { 1.0 } else { SONG_SPLIT + (EXPANDED_SONG_SPLIT - SONG_SPLIT) * k };
        let foot = self.parts.footer();
        let (side_lyrics, side_info) = areas(body_of(shrunk(0.0)), true, header, split_at(split_k), foot, app, ctx);
        let side_goal = if split_moving { areas(body_of(shrunk(0.0)), true, header, split_at(if expanded { 1.0 } else { 0.0 }), foot, app, ctx).0 } else { side_lyrics };
        self.immersive = (self.immersive_k > 0.0 && may_immerse).then(|| song_half(body_of(shrunk(0.0)), split_at(split_k), app, view));
        let (stack_lyrics, stack_info) = areas(body_of(shrunk(0.0)), false, header, SONG_SPLIT, foot, app, ctx);
        let stack_lyrics = match stage.as_ref().filter(|st| st.narrow) {
            Some(st) => areas(body_of(shrunk(0.0)), false, false, SONG_SPLIT, foot, app, ctx).0.lerp(&stack_lyrics, st.header_k),
            None => stack_lyrics,
        };
        let (docked_lyrics, docked_info) = areas(body_of(shrunk(1.0)), false, header, SONG_SPLIT, foot, app, ctx);
        let open_lyrics = stack_lyrics.lerp(&side_lyrics, side_k);
        let lyrics_area = open_lyrics.lerp(&docked_lyrics, dock_k);
        let moving = (dock_k > 0.0 && dock_k < 1.0) || (side_k > 0.0 && side_k < 1.0) || (side && split_moving);
        let goal = match (self.docked && settings_open, side) {
            (true, _) => docked_lyrics,
            (false, true) => side_goal,
            (false, false) => stack_lyrics,
        };
        let left = side_lyrics.x.min(stack_lyrics.x).min(docked_lyrics.x);
        let lyrics_render = if moving { reflow_rect(lyrics_area, goal, left) } else { lyrics_area };
        let lyrics_shift = lyrics_dx;
        let lyrics_area = Rect::new(lyrics_area.x + lyrics_shift, lyrics_area.y, lyrics_area.w, lyrics_area.h);
        let lyrics_render = Rect::new(lyrics_render.x + lyrics_shift, lyrics_render.y, lyrics_render.w, lyrics_render.h);
        let (lyrics_area, lyrics_render) = strip.map_or((lyrics_area, lyrics_render), |st| (st.lyrics, st.lyrics));
        let mut look = self.embed.as_ref().map_or(crate::render::TextLook::APP, |e| e.look.clone());
        if strip.is_some() && header {
            look.padding = Some(0.0);
        }
        let mut fades = [parts::edge_fade(lyrics_area, s); 2];
        let message_area = lyrics_area;
        let (lyrics_area, lyrics_render) = match self.embed.as_ref() {
            Some(e) => {
                let (area, soft) = parts::lines_area(&app.cfg, &look, e.lines, lyrics_area, lyrics_area, s);
                let size = e.inner_fade_size.map_or(soft.unwrap_or_else(|| parts::edge_fade(area, s)), |px| (px * s).min(area.h * 0.5));
                fades = e.inner_fade.map(|on| if on { size } else { 0.0 });
                (area, Rect::new(lyrics_render.x, area.y, lyrics_render.w, area.h))
            }
            None => (lyrics_area, lyrics_render),
        };
        let lyrics_clip = union(lyrics_area, lyrics_render);
        let reflow = strip.is_none() && (moving || self.dock_moving);
        self.dock_moving = moving;

        {
            let mut pen = Pen {
                text,
                layer: &mut frame.scene,
                clip: NO_CLIP,
                edge: [0.0; 2],
                family: &ctx.family,
                scale: s,
            };
            if !embedded {
                self.hits.push((Rect::new(0.0, 0.0, w, 28.0 * s), Hit::Drag));
            }
            let mark = pen.layer.mark();
            let mode = match (side_info.filter(|_| strip.is_none()), side) {
                (Some(_), true) => 2,
                (Some(_), false) => 1,
                (None, _) => 0,
            };
            self.song_right = side_k > 0.5 && side_info.is_some() && app.cfg.desktop.song_side == SongSide::Right;
            let (k, _) = self.motion.enter(motion::key("layout", 0), mode.min(1), motion::OPEN * 1.4);
            self.layout_in = k;
            let song_hits = self.hits.len();
            let p = 1.0 - side_k * (1.0 - dock_k);
            match (side_info, stack_info, docked_info) {
                _ if let Some(st) = strip => self.draw_strip(&mut pen, app, st, &ink, ctx),
                (Some((from, _)), Some((stack, _)), Some((docked, _))) => {
                    let to = stack.lerp(&docked, dock_k);
                    if p >= 1.0 {
                        if narrow_tour {
                            self.draw_tour_stacked(&mut pen, app, to, body, &ink, ctx, tour_big);
                        } else {
                            self.draw_stacked(&mut pen, app, to, body, &ink, ctx);
                        }
                    } else {
                        self.draw_side(&mut pen, app, from, &ink, ctx, Some((to, p)));
                        self.draw_footer(&mut pen, app, body, &ink, ctx, 1.0 - side_k);
                    }
                }
                _ => self.draw_footer_bar(&mut pen, app, body, &ink, ctx),
            }
            pen.layer.fade(mark, k * gone);
            let away = (1.0 - k) * 12.0 * s;
            let from_side = if app.cfg.desktop.song_side == SongSide::Right { away } else { -away };
            let (dx, dy) = if mode == 2 { (from_side, 0.0) } else { (0.0, if mode == 1 { -away } else { away }) };
            pen.layer.slide(mark, (dx + song_dx, dy));
            if !song_on {
                self.hits.truncate(song_hits);
            } else if song_dx.abs() > 0.5 {
                for (r, _) in self.hits.iter_mut().skip(song_hits) {
                    r.x += song_dx;
                }
            }
        }

        if embedded && !lyrics_on {
            self.last_item = None;
            app.frame.animating = false;
        } else if let LyricsState::Ready { prepared, id, .. } = &app.lyrics {
            let prepared = prepared.clone();
            let id = *id;
            let t = app.song_time(ctx.now);
            let length = app.clock.duration.unwrap_or(0.0);
            let in_header = self.parts.title;
            let source = credit_source(app).filter(|_| in_header || !embedded);
            let lyric_ink = self.embed.as_ref().and_then(|e| e.ink);
            let mut theme = app.theme;
            theme.text = lyric_ink.unwrap_or(theme.text);
            let hover: Vec<(f64, f32)> = if app.cfg.desktop.hover_highlight == HoverHighlight::Colored {
                self.lyric_hover.iter().map(|(time, k, _)| (*time, *k)).collect()
            } else {
                Vec::new()
            };
            let out = {
                let input = lyrics::Input {
                    look: &look,
                    prepared: &prepared,
                    prepared_id: id,
                    credits_in_header: in_header,
                    credit_source: source.as_deref(),
                    t,
                    length,
                    wall: ctx.wall,
                    dt: ctx.dt,
                    cfg: &app.cfg,
                    theme: &theme,
                    follow: &app.follow,
                    area: lyrics_render,
                    blend: reflow,
                    scale: s,
                    text: lyric_ink.unwrap_or(ink.text),
                    reveal: self.reveal.position as f32,
                    playing: app.clock.is_playing(),
                    hover: &hover,
                    press: self.lyric_press,
                };
                self.lyrics.drawing = std::mem::take(&mut frame.lyrics);
                let quad_at = frame.scene.quads.len();
                let out = self.lyrics.frame(&input, text, &mut frame.scene);
                frame.lyrics = std::mem::take(&mut self.lyrics.drawing);
                frame.lyrics_dirty = out.changed;
                if let Some((r, alpha)) = self.lyrics.placed {
                    let clip = [lyrics_clip.x, lyrics_clip.y, lyrics_clip.right(), lyrics_clip.bottom()];
                    let edge = [fades[0], fades[1], 0.0, 0.0];
                    frame.scene.quads.insert(quad_at, super::renderer::Quad {
                        rect: [r.x, r.y, r.w, r.h],
                        shape: [0.0; 4],
                        fill: [0.0; 4],
                        stroke: [0.0; 4],
                        shade: [0.0; 4],
                        clip,
                        extra: [2.0, alpha * (0.2 + 0.8 * self.layout_in) * gone, 0.0, 0.0],
                        mat: [0.0; 4],
                        edge,
                    });
                    for _ in 0..LYRIC_BOXES {
                        frame.scene.quads.insert(quad_at, super::renderer::Quad { clip, edge, ..Default::default() });
                    }
                    self.lyric_slot = Some((quad_at, lyrics_area, edge));
                }
                out
            };
            let at = t + app.follow.held + app.cfg.scroll.lead_ms as f64 / 1000.0;
            let item = prepared.scroll_target(at);
            self.last_item = Some(item);
            app.frame.base = out.base;
            app.frame.total = out.total;
            app.frame.viewport = out.viewport;
            app.frame.target = out.target;
            app.frame.cursor_item = out.cursor_item;
            app.frame.animating = out.animating;
            animating |= out.animating;
            self.lyric_marks = out.marks;
            if lyrics_on {
                for (r, time) in out.hits {
                    self.hits.push((r, Hit::Lyric(time)));
                }
                for (r, url) in out.links {
                    self.hits.push((r, Hit::Link(url)));
                }
                for (r, name) in out.tips {
                    self.tip(r, &name);
                }
            }
        } else {
            self.last_item = None;
            app.frame.animating = false;
            let mut pen = Pen {
                text,
                layer: &mut frame.scene,
                clip: NO_CLIP,
                edge: [0.0; 2],
                family: &ctx.family,
                scale: s,
            };
            let mark = pen.layer.mark();
            let keep = self.hits.len();
            animating |= self.draw_message(&mut pen, app, message_area, &ink, ctx);
            pen.layer.fade(mark, gone);
            if !lyrics_on {
                self.hits.truncate(keep);
            }
        }

        if status_h > 0.5 {
            let mut pen = Pen {
                text,
                layer: &mut frame.scene,
                clip: NO_CLIP,
                edge: [0.0; 2],
                family: &ctx.family,
                scale: s,
            };
            self.draw_status(&mut pen, app, Rect::new(content.x, h - status_h, content.w, status_h), &ink, ctx);
        }

        if let Some(st) = stage.as_ref() {
            let mut pen = Pen {
                text,
                layer: &mut frame.scene,
                clip: NO_CLIP,
                edge: [0.0; 2],
                family: &ctx.family,
                scale: s,
            };
            pen.chunk();
            animating |= super::tour::draw(self, &mut pen, app, st, &ink);
            pen.chunk();
        }

        let settings_shown = settings_open || matches!(app.closing, Some(Overlay::Settings(_)));
        let docked_view = if settings_shown { self.dock_k } else { 0.0 };
        frame.blur = 0.0;
        frame.dim = 1.0;
        if modal > 0.001 {
            frame.blur = app.cfg.desktop.glass_blur.clamp(0.0, 1.0).max(0.05) * modal.min(1.0);
            frame.dim = 1.0 - 0.28 * modal.min(1.0) * (1.0 - docked_view);
        }
        {
            let mut pen = Pen {
                text,
                layer: &mut frame.overlay,
                clip: NO_CLIP,
                edge: [0.0; 2],
                family: &ctx.family,
                scale: s,
            };
            if modal > 0.001 {
                let full = Rect::new(0.0, 0.0, w, h);
                let k = modal.min(1.0) * (1.0 - docked_view);
                if k > 0.001 {
                    pen.panel(full, &Panel { glass: 0.7 * k, ..Panel::flat([0.0, 0.0, 0.0, 0.26], 0.0) });
                    pen.chunk();
                }
                if overlay_open && !(self.docked && settings_open) {
                    self.hits.push((full, Hit::Backdrop));
                }
                let mark = pen.layer.mark();
                let (grow, rise) = if overlay_open { (0.04, 12.0) } else { (0.025, 6.0) };
                let settle = 1.0 - modal.min(1.0);
                if overlay_open {
                    animating |= super::dialogs::overlay(self, &mut pen, app, full, &ink, modal);
                } else if let Some(closing) = app.closing.take() {
                    let keep = self.hits.len();
                    let open = std::mem::replace(&mut app.overlay, closing);
                    super::dialogs::overlay(self, &mut pen, app, full, &ink, modal);
                    app.closing = Some(std::mem::replace(&mut app.overlay, open));
                    self.hits.truncate(keep);
                    self.modal_rect = None;
                }
                let side = docked_view;
                let below = self.dock_bottom;
                let push = (side - dock_k).max(0.0);
                pen.layer.transform(
                    mark,
                    (w / 2.0, h / 2.0),
                    1.0 - grow * settle * (1.0 - side),
                    (dock_full * push * (1.0 - below), dock_tall * push * below + rise * s * settle * (1.0 - side)),
                );
                pen.chunk();
            }
            if !embedded {
                self.corner_button(&mut pen, &ink, ctx, (w, h), overlay_open);
            }
            if self.parts.messages {
                animating |= self.draw_toast(&mut pen, app, Rect::new(content.x, view.y, content.w, view.h - status_h), &ink);
            }
            self.cursor = ctx.cursor;
            let live = if !embedded && crate::providers::spicy_sdk::challenge_active() { crate::providers::spicy_sdk::challenge_frame() } else { None };
            if live.is_some() || self.check.is_some() {
                let k = super::check_view::draw(self, &mut pen, live, Rect::new(0.0, 0.0, w, h), &ink);
                frame.dim = frame.dim.min(1.0 - 0.28 * k);
            }
            super::player_menu::draw(self, &mut pen, app, Rect::new(0.0, 0.0, w, h), &ink);
            pen.chunk();
            animating |= super::menu::draw(self, &mut pen, Rect::new(0.0, 0.0, w, h), &ink);
            animating |= self.draw_tip(&mut pen, &ink, ctx);
        }
        if frame.overlay.quads.iter().any(|q| q.shape[3] > 0.0) {
            frame.blur = frame.blur.max(app.cfg.desktop.glass_blur.clamp(0.05, 1.0));
        }
        self.draw_lyric_hover(frame, app, &ink, ctx);
        self.posters.hand_over(&mut frame.posters);
        animating |= self.motion.busy || self.scroll.busy;
        Built { animating }
    }

    pub fn logo(&self, pen: &mut Pen, r: Rect, alpha: f32) {
        let k = self.logo_dark;
        pen.panel(r.inset(r.w * 16.0 / 512.0), &Panel {
            shadow: r.w * 0.2,
            shadow_alpha: 0.3 * alpha,
            ..Panel::flat([0.0; 4], r.w * 116.0 / 512.0)
        });
        if k < 0.999 {
            Self::logo_layers(pen, Variant::Light, &self.logo_tint, r, alpha);
        }
        if k > 0.001 {
            Self::logo_layers(pen, Variant::Dark, &self.logo_tint, r, alpha * k);
        }
    }

    fn logo_layers(pen: &mut Pen, variant: Variant, tint: &Tint, r: Rect, alpha: f32) {
        for (layer, color) in logo::layers(variant, tint) {
            pen.logo(layer, r, color, alpha);
        }
    }

    fn cover(&mut self, pen: &mut Pen, r: Rect, ink: &Ink, floating: f32) {
        let art = self.parts.art;
        let shown = |slot: Option<u32>| slot.filter(|_| art);
        let (k, _) = self.motion.enter(motion::key("cover-art", 0), self.art.generation, motion::OPEN * 1.6);
        let hot = self.hover("cover", 0, r);
        let r = r.scale_about_center(1.0 + 0.012 * hot);
        let lift = 1.0 + 0.25 * hot;
        if k < 1.0 {
            let slot = shown(self.art.previous);
            self.clip_layer(pen, slot, r, ink, 1.0 - k.powi(3), (lift, floating));
        }
        let mark = pen.layer.mark();
        let slot = shown(self.art.current);
        self.clip_layer(pen, slot, r, ink, k, (lift, floating));
        pen.layer.transform(mark, (r.x + r.w / 2.0, r.y + r.h / 2.0), 0.96 + 0.04 * k, (0.0, 0.0));
    }

    fn clip_fade(&mut self, slot: Option<u32>) -> Option<ClipDraw> {
        let slot = slot?;
        let clip = self.art.clip(slot)?;
        let key = motion::key("cover-video", clip.id as usize);
        let fade = if clip.instant {
            self.motion.latch(key, clip.shown, motion::OPEN * 3.0, motion::MORPH_OUT, motion::EASE)
        } else {
            self.motion.toward(key, clip.shown, motion::OPEN * 3.0, motion::MORPH_OUT, motion::EASE)
        };
        if !clip.shown && fade <= 0.0 {
            self.art.clips[slot as usize] = None;
            self.art.fading[slot as usize] = None;
            return None;
        }
        if fade >= 1.0 {
            self.art.fading[slot as usize] = None;
        }
        Some(ClipDraw {
            tex: clip.tex,
            fade,
            aspect: clip.aspect,
            under: self.art.fading[slot as usize].map(|f| (f.tex, f.aspect)),
        })
    }

    pub fn picture_with_clip(&mut self, pen: &mut Pen, slot: u32, r: Rect, radius: f32, alpha: f32, shadow: f32) {
        let clip = self.clip_fade(Some(slot));
        pen.picture(r, radius, alpha, shadow, slot);
        paint_clip(pen, clip, r, radius, alpha);
    }

    fn clip_layer(&mut self, pen: &mut Pen, slot: Option<u32>, r: Rect, ink: &Ink, alpha: f32, (lift, floating): (f32, f32)) {
        let clip = self.clip_fade(slot);
        self.art_layer(pen, slot, r, ink, alpha, lift, floating);
        paint_clip(pen, clip, r, r.w * 0.06, alpha);
    }

    fn track_in(&mut self, track: &crate::player::TrackMeta) -> f32 {
        let token = motion::key(&track.title, track.artists.len()) ^ motion::key(&track.artists.join(","), 0);
        self.motion.enter(motion::key("track-text", 0), token as i64, motion::OPEN * 1.4).0
    }

    #[allow(clippy::too_many_arguments)]
    fn art_layer(&self, pen: &mut Pen, slot: Option<u32>, r: Rect, ink: &Ink, alpha: f32, lift: f32, floating: f32) {
        let radius = r.w * 0.06;
        let s = pen.scale;
        match slot {
            Some(slot) => pen.floating_picture(r, radius, alpha, slot, lift, floating),
            None => {
                let mark = pen.layer.mark();
                let base = ink.panel(radius, s);
                let m = |a: f32, b: f32| a + (b - a) * floating;
                let panel = Panel {
                    shadow: m(base.shadow, r.w * 0.15 * lift),
                    shadow_alpha: m(base.shadow_alpha, 0.45),
                    glass: if self.see_through() { 0.0 } else { base.glass },
                    ..base
                };
                pen.panel(r, &Panel {
                    fill: [ink.accent.r * 0.35, ink.accent.g * 0.35, ink.accent.b * 0.35, 0.55],
                    ..panel
                });
                pen.icon(Icon::MUSIC, r.x + r.w / 2.0, r.y + r.h / 2.0, r.w * 0.3 / s, ink.t(0.5));
                pen.layer.fade(mark, alpha);
            }
        }
    }

    fn see_through(&self) -> bool {
        self.embed.as_ref().is_some_and(|e| e.clear)
    }

    fn groove(&self, ink: &Ink, radius: f32, s: f32, hot: f32) -> Panel {
        if self.see_through() {
            return Panel::flat([1.0, 1.0, 1.0, 0.24 + 0.08 * hot], radius);
        }
        Panel {
            shadow: 0.0,
            shadow_alpha: 0.0,
            border: 0.0,
            stroke: [0.0; 4],
            rim: 0.0,
            sheen: 0.0,
            cap: 0.0,
            inset: 0.0,
            ..ink.control(radius, s, hot * 0.6, 0.0)
        }
    }

    fn draw_strip(&mut self, pen: &mut Pen, app: &App, strip: Strip, ink: &Ink, ctx: &Ctx) {
        let s = pen.scale;
        if let Some(track) = app.track.as_ref() {
            if let Some(r) = strip.cover {
                self.avoid.push(r);
                self.cover(pen,r, ink, 0.0);
            }
            if let Some(r) = strip.text {
                self.avoid.push(r);
                let text_in = self.track_in(track);
                let mark = pen.layer.mark();
                pen.fitted(&crate::title::shown(&track.title, &app.cfg), r.x, r.y, r.w, 17.0, 700, ink.t(0.97));
                let y = r.y + 23.0 * s;
                let used = pen.fitted(&track.artists.join(", "), r.x, y, r.w, 13.5, 500, ink.t(0.72));
                let source = header_source(app);
                let left = r.w - used - 12.0 * s;
                if !source.is_empty() && left > 60.0 * s {
                    pen.fitted(&source, r.x + used + 12.0 * s, y + 1.0 * s, left, 12.0, 600, ink.a(0.9));
                }
                pen.layer.fade(mark, text_in);
                pen.layer.slide(mark, ((1.0 - text_in) * 8.0 * s, 0.0));
            }
        }
        if let Some(r) = strip.foot {
            self.controls_row(pen, app, r, ink, ctx);
        }
    }

    fn draw_side(&mut self, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, ctx: &Ctx, morph: Option<(Rect, f32)>) {
        let s = pen.scale;
        let Some(track) = app.track.as_ref() else { return };
        let on = self.parts;
        let source = if on.title { header_source(app) } else { String::new() };
        let title = crate::title::shown(&track.title, &app.cfg);
        let artists = track.artists.join(", ");
        let transport = on.buttons || on.modes;
        let foot = on.progress || transport || on.volume;
        let room = |on: bool, h: f32| if on { h * s } else { 0.0 };
        let under_cover = room(on.cover, 26.0);
        let over_foot = room(foot && (on.cover || on.title), 18.0);
        let controls = under_cover + over_foot + room(on.progress, 44.0) + room(transport, 52.0) + room(on.volume, 40.0);
        let below_for = |pen: &mut Pen, w: f32| {
            if !on.title {
                return controls;
            }
            let t = pen.clamp_lines(&title, 25.0, 700, w, 2).height + 4.0 * s;
            let a = pen.clamp_lines(&artists, 17.0, 500, w, 2).height + 3.0 * s;
            controls + t + a + if source.is_empty() { 0.0 } else { 22.0 * s }
        };
        let full = self.immersive.filter(|_| on.art && self.art.current().is_some());
        let normal = if !on.cover {
            let width = r.w.min(560.0 * s);
            let below = below_for(pen, width);
            let top = r.y + ((r.h - below) * 0.45).max(0.0);
            let r = Rect::new(r.x + (r.w - width) / 2.0, r.y, width, r.h);
            let edge = Rect::new(r.x, top, width, 0.0);
            (r, width, edge, edge)
        } else {
            let mut below = below_for(pen, r.w.max(260.0 * s));
            let mut art = r.w.min(r.h - below).max(120.0 * s);
            if art < r.w {
                below = below_for(pen, art.max(260.0 * s));
                art = art.min(r.h - below).max(120.0 * s);
            }
            let block_h = art + below;
            let top = r.y + ((r.h - block_h) * 0.45).max(0.0);
            let width = art.max(260.0 * s);
            let r = Rect::new(r.x + ((r.w - width) / 2.0).max(0.0), r.y, width, r.h);
            let cover = Rect::new(r.x + (width - art) / 2.0, top, art, art);
            (r, width, cover, cover)
        };
        let immersive = full.map(|full| {
            let below = below_for(pen, r.w);
            let top = r.bottom() - below;
            (r, r.w, full, Rect::new(r.x, top - r.w, r.w, r.w))
        });
        let k = if immersive.is_some() { self.immersive_k } else { 0.0 };
        let (r, width, anchor) = match immersive {
            Some(i) => (normal.0.lerp(&i.0, k), normal.1 + (i.1 - normal.1) * k, normal.3.lerp(&i.3, k)),
            None => (normal.0, normal.1, normal.3),
        };
        let (stack, p) = morph.unwrap_or((r, 0.0));
        let small = stacked_cover(stack, on.cover, s);
        let carried = anchor.lerp(&small, p);
        if let Some((_, _, full, i_anchor)) = immersive.filter(|_| k > 0.0) {
            let mark = pen.layer.mark();
            if k >= 0.5 {
                self.avoid.push(Rect::new(r.x, i_anchor.bottom(), width, r.bottom() - i_anchor.bottom()));
            }
            let inner = full.w * 0.5;
            let bottom = full.bottom() - i_anchor.bottom() + full.h * 0.16;
            let fades = if app.cfg.desktop.song_side == SongSide::Right { [inner, 0.0, 0.0, bottom] } else { [0.0, inner, 0.0, bottom] };
            let vignette = self.motion.toward(motion::key("immersive-vignette", 0), app.cfg.desktop.immersive_vignette, motion::OPEN, motion::CLOSE, motion::EASE);
            self.immersive_cover(pen, full.lerp(&small, p), fades, (p, vignette));
            if k < 1.0 {
                pen.layer.fade(mark, k);
            }
        }
        if k < 1.0 && on.cover {
            let shown = normal.2.lerp(&small, p);
            let mark = pen.layer.mark();
            if k < 0.5 {
                self.avoid.push(shown);
            }
            self.cover(pen,shown, ink, 1.0 - p);
            if k > 0.0 {
                pen.layer.fade(mark, 1.0 - k);
            }
        }
        let cover = anchor;
        let pin = (cover.x, cover.bottom());
        let scale = (carried.w / cover.w).sqrt();
        let shift = (carried.x - cover.x, carried.bottom() - cover.bottom());
        let text_in = self.track_in(track);
        let side_a = (1.0 - p / 0.4).clamp(0.0, 1.0);
        let mut y = cover.bottom() + under_cover;
        if side_a > 0.0 && on.title {
            let mark = pen.layer.mark();
            let shaped = pen.clamp_lines(&title, 25.0, 700, width, 2);
            pen.shaped(&shaped, r.x, y, ink.t(0.97));
            y += shaped.height + 4.0 * s;
            let artists = pen.clamp_lines(&artists, 17.0, 500, width, 2);
            pen.shaped(&artists, r.x, y, ink.t(0.74));
            y += artists.height + 3.0 * s;
            if !source.is_empty() {
                pen.fitted(&source, r.x, y + 2.0 * s, width, 13.0, 600, ink.a(0.9));
                y += 22.0 * s;
            }
            pen.layer.fade(mark, text_in * side_a);
            pen.layer.slide(mark, (0.0, (1.0 - text_in) * 8.0 * s));
            pen.layer.transform(mark, pin, scale, shift);
        }
        let controls_a = (1.0 - p / 0.3).clamp(0.0, 1.0);
        if controls_a > 0.0 {
            let mark = pen.layer.mark();
            let keep = self.hits.len();
            y += over_foot;
            if on.progress {
                self.progress(pen, app, Rect::new(r.x, y, width, 34.0 * s), ink, ctx, false);
                y += 44.0 * s;
            }
            if transport {
                self.transport(pen, app, Rect::new(r.x, y, width, 52.0 * s), false);
                y += 52.0 * s;
            }
            if on.volume {
                self.volume(pen, app, Rect::new(r.x, y + 10.0 * s, width, 26.0 * s), ink, ctx);
            }
            pen.layer.fade(mark, controls_a);
            pen.layer.transform(mark, pin, scale, shift);
            if p > 0.0 {
                self.hits.truncate(keep);
            }
        }
        let stacked_a = ((p - 0.5) / 0.5).clamp(0.0, 1.0);
        if stacked_a > 0.0 && on.title {
            let to = (small.right() + 18.0 * s, small.y + 2.0 * s);
            let mark = pen.layer.mark();
            Self::stacked_text(pen, app, track, to, stack.right() - to.0, ink, (stacked_a, text_in));
            pen.layer.slide(mark, (carried.right() - small.right(), carried.y - small.y));
        }
    }

    fn immersive_cover(&mut self, pen: &mut Pen, r: Rect, fades: [f32; 4], (p, vignette): (f32, f32)) {
        let s = pen.scale;
        let (k, _) = self.motion.enter(motion::key("cover-art", 0), self.art.generation, motion::OPEN * 1.6);
        let calm = 1.0 - p;
        let radius = r.w.min(r.h) * 0.06 * p;
        let fades = fades.map(|f| f * calm);
        let look = (0.5 * calm * vignette, 0.03 * calm);
        if p > 0.0 {
            pen.panel(r, &Panel {
                shadow: 34.0 * s,
                shadow_alpha: 0.24 * p,
                ..Panel::flat([0.0; 4], radius)
            });
        }
        if k < 1.0
            && let Some(slot) = self.art.previous
        {
            self.immersive_layer(pen, r, radius, 1.0 - k.powi(3), slot, fades, look);
        }
        if let Some(slot) = self.art.current {
            self.immersive_layer(pen, r, radius, k, slot, fades, look);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn immersive_layer(&mut self, pen: &mut Pen, r: Rect, radius: f32, alpha: f32, slot: u32, fades: [f32; 4], look: (f32, f32)) {
        let clip = self.clip_fade(Some(slot));
        if clip.as_ref().is_none_or(|d| d.fade < 1.0 && d.under.is_none()) {
            pen.immersive_picture(r, radius, alpha, Cover::Picture(slot), fades, look);
        }
        if let Some(d) = clip {
            if let Some((tex, aspect)) = d.under {
                pen.immersive_picture(r, radius, alpha, Cover::Video(tex, aspect), fades, look);
            }
            pen.immersive_picture(r, radius, alpha * d.fade, Cover::Video(d.tex, d.aspect), fades, look);
        }
    }

    fn stacked_text(pen: &mut Pen, app: &App, track: &crate::player::TrackMeta, (x, y): (f32, f32), width: f32, ink: &Ink, (alpha, text_in): (f32, f32)) {
        let s = pen.scale;
        let mark = pen.layer.mark();
        pen.fitted(&crate::title::shown(&track.title, &app.cfg), x, y, width, 21.0, 700, ink.t(0.97));
        pen.fitted(&track.artists.join(", "), x, y + 28.0 * s, width, 15.0, 500, ink.t(0.72));
        let source = header_source(app);
        pen.fitted(&source, x, y + 50.0 * s, width, 12.5, 600, ink.a(0.9));
        pen.layer.fade(mark, alpha * text_in);
        pen.layer.slide(mark, ((1.0 - text_in) * 8.0 * s, 0.0));
    }

    fn draw_stacked(&mut self, pen: &mut Pen, app: &App, r: Rect, body: Rect, ink: &Ink, ctx: &Ctx) {
        let s = pen.scale;
        let Some(track) = app.track.as_ref() else { return };
        self.avoid.push(r);
        let cover = stacked_cover(r, self.parts.cover, s);
        if self.parts.cover {
            self.cover(pen,cover, ink, 0.0);
        }
        if self.parts.title {
            let at = (cover.right() + 18.0 * s, cover.y + 2.0 * s);
            let text_in = self.track_in(track);
            Self::stacked_text(pen, app, track, at, r.right() - at.0, ink, (1.0, text_in));
        }
        self.draw_footer_bar(pen, app, body, ink, ctx);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tour_stacked(&mut self, pen: &mut Pen, app: &App, r: Rect, body: Rect, ink: &Ink, ctx: &Ctx, wants_big: bool) {
        let s = pen.scale;
        let Some(track) = app.track.as_ref() else { return };
        let big = self.motion.latch(motion::key("tour-big", 0), wants_big, motion::MORPH_IN * 2.2, motion::MORPH_OUT * 2.2, motion::MORPH);
        self.avoid.push(r);
        let thumb = stacked_cover(r, true, s);
        let text_in = self.track_in(track);
        let small_a = (1.0 - big / 0.45).clamp(0.0, 1.0);
        if big <= 0.001 {
            self.cover(pen,thumb, ink, 0.0);
        }
        if small_a > 0.0 {
            let at = (thumb.right() + 18.0 * s, thumb.y + 2.0 * s);
            let mark = pen.layer.mark();
            Self::stacked_text(pen, app, track, at, r.right() - at.0, ink, (small_a, text_in));
            pen.layer.slide(mark, (big * 30.0 * s, 0.0));
        }
        if big > 0.001 {
            let slot = self.art.current.filter(|_| self.parts.art);
            let aspect = slot
                .and_then(|slot| self.art.clip(slot).map(|c| (c.aspect, c.shown)))
                .map_or(1.0, |(aspect, shown)| if shown { aspect } else { 1.0 });
            let aspect = 1.0 + (self.motion.glide(motion::key("tour-big-aspect", 0), aspect * 1000.0, false) / 1000.0 - 1.0);
            let foot = 74.0 * s;
            let visible = self.art.current.is_some_and(|slot| self.art.visible(slot));
            let extended = match app.cfg.desktop.expand_immersive_cover {
                ImmersiveCover::Off => false,
                ImmersiveCover::On => true,
                ImmersiveCover::Animated => visible || self.cover_expected,
            };
            let reach = if extended { body.h } else { (body.h - foot) * 0.72 };
            let goal_h = reach.max(80.0 * s).min(body.w / aspect);
            let pic_h = self.motion.glide(motion::key("tour-big-h", 0), goal_h, false);
            let pic = Rect::new(body.x, body.y, body.w, pic_h);
            let shown = thumb.lerp(&pic, big);
            let radius = thumb.w * 0.06 * (1.0 - big);
            let fades = [0.0, 0.0, 0.0, pic_h * 0.34 * big];
            match slot {
                Some(slot) => {
                    let (k, _) = self.motion.enter(motion::key("cover-art", 0), self.art.generation, motion::OPEN * 1.6);
                    if k < 1.0
                        && let Some(prev) = self.art.previous
                    {
                        self.immersive_layer(pen, shown, radius, 1.0 - k.powi(3), prev, fades, (0.0, 0.0));
                    }
                    self.immersive_layer(pen, shown, radius, k, slot, fades, (0.0, 0.0));
                }
                None => self.art_layer(pen, None, shown, ink, 1.0, 1.0, 0.0),
            }
            let text_a = ((big - 0.45) / 0.55).clamp(0.0, 1.0);
            if text_a > 0.0 {
                let x = body.x + 28.0 * s;
                let width = body.w - 56.0 * s;
                let bottom = pic.bottom().min(body.bottom() - foot) - 6.0 * s;
                let title = crate::title::shown(&track.title, &app.cfg);
                let title = pen.clamp_lines(&title, 27.0, 700, width, 2);
                let artists = pen.clamp_lines(&track.artists.join(", "), 17.0, 500, width, 1);
                let top = bottom - title.height - 4.0 * s - artists.height;
                let mark = pen.layer.mark();
                pen.shaped(&title, x, top, ink.t(0.98));
                pen.shaped(&artists, x, top + title.height + 4.0 * s, ink.t(0.76));
                let k = motion::EASE_OUT.ease(text_a);
                pen.layer.fade(mark, k * text_in);
                pen.layer.slide(mark, (0.0, (1.0 - k) * 14.0 * s));
            }
        }
        self.draw_footer_bar(pen, app, body, ink, ctx);
    }

    fn draw_footer_bar(&mut self, pen: &mut Pen, app: &App, body: Rect, ink: &Ink, ctx: &Ctx) {
        self.draw_footer(pen, app, body, ink, ctx, 1.0);
    }

    fn draw_footer(&mut self, pen: &mut Pen, app: &App, body: Rect, ink: &Ink, ctx: &Ctx, shown_k: f32) {
        let s = pen.scale;
        let bar_h = 54.0 * s;
        let shown = !(self.docked && matches!(app.overlay, Overlay::Settings(_)));
        let k = self.motion.toward(motion::key("footer-shown", 0), shown, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH) * shown_k;
        if k <= 0.001 || !self.parts.footer() {
            return;
        }
        let drop = (1.0 - k) * (bar_h + 24.0 * s);
        let r = Rect::new(body.x + 24.0 * s, body.bottom() - bar_h - 8.0 * s + drop, body.w - 48.0 * s, bar_h);
        let mark = pen.layer.mark();
        let keep = self.hits.len();
        self.controls_row(pen, app, r, ink, ctx);
        pen.layer.fade(mark, k);
        if shown_k < 1.0 {
            self.hits.truncate(keep);
        }
    }

    fn controls_row(&mut self, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, ctx: &Ctx) {
        let s = pen.scale;
        let on = self.parts;
        let controls_w = if on.buttons { 150.0 * s } else { 0.0 };
        if on.buttons {
            self.transport(pen, app, Rect::new(r.x, r.y, controls_w, r.h), true);
        }
        let volume_w = if on.volume { (178.0 * s).min((r.w - controls_w) * 0.3) } else { 0.0 };
        if volume_w > 0.0 {
            self.volume(pen, app, Rect::new(r.right() - volume_w, r.y, volume_w, r.h), ink, ctx);
        }
        if on.progress {
            let lead = if on.buttons { controls_w + 18.0 * s } else { 0.0 };
            let gap = if volume_w > 0.0 { volume_w + 22.0 * s } else { 0.0 };
            self.progress(pen, app, Rect::new(r.x + lead, r.y, r.w - lead - gap, r.h), ink, ctx, true);
        }
    }

    fn progress(&mut self, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, ctx: &Ctx, inline: bool) {
        self.avoid.push(r);
        let s = pen.scale;
        let len = app.track.as_ref().and_then(|t| t.length).unwrap_or(0.0);
        let pos = self.scrub.map(|f| f * len).unwrap_or_else(|| app.position(ctx.now));
        let frac = if len > 0.0 { (pos / len).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let left = fmt_time(pos);
        let right = if len > 0.0 { format!("-{}", fmt_time((len - pos).max(0.0))) } else { "--:--".into() };
        let slot = if inline {
            pen.measure(&left, 12.0, 600).max(pen.measure(&right, 12.0, 600)).max(pen.measure("-00:00", 12.0, 600)) + 14.0 * s
        } else {
            0.0
        };
        let track = if inline {
            Rect::new(r.x + slot, r.y + r.h / 2.0 - 2.5 * s, r.w - slot * 2.0, 5.0 * s)
        } else {
            Rect::new(r.x, r.y + 6.0 * s, r.w, 5.0 * s)
        };
        let zone = Rect::new(track.x - 6.0 * s, track.y - 10.0 * s, track.w + 12.0 * s, 24.0 * s);
        let on = self.hovered(zone, ctx) || self.scrub.is_some();
        let hot = self.motion.hover(motion::key("progress", 0), on);
        let thick = (8.0 + 2.0 * hot) * s;
        let bar = Rect::new(track.x, track.y + (5.0 * s - thick) / 2.0, track.w, thick);
        pen.panel(bar, &self.groove(ink, thick / 2.0, s, hot));
        let frac = self.motion.glide(motion::key("progress-fill", 0), frac * bar.w, self.scrub.is_some()) / bar.w.max(1.0);
        let lit = bar.inset(1.0 * s);
        let cut = bar.x + bar.w * frac;
        if cut - lit.x > 0.5 {
            let keep = pen.clip;
            pen.clip = [keep[0].max(lit.x - 1.0), keep[1], keep[2].min(cut), keep[3]];
            pen.panel(lit, &Panel::flat([1.0, 1.0, 1.0, 0.68 + 0.22 * hot], lit.h / 2.0));
            pen.clip = keep;
        }
        let hit = Rect::new(track.x - 8.0 * s, track.y - 12.0 * s, track.w + 16.0 * s, 26.0 * s);
        self.bar = Some(bar);
        self.hits.push((hit, Hit::Seek));
        let time = ink.t(0.55 + 0.2 * hot);
        if inline {
            let cy = track.y + track.h / 2.0;
            pen.figures(&left, track.x - 14.0 * s, cy, 12.0, 600, time, true);
            pen.figures(&right, r.right(), cy, 12.0, 600, time, true);
        } else {
            let cy = pen.middle_of(track.bottom() + 8.0 * s, 12.0, 600);
            pen.figures(&left, r.x, cy, 12.0, 600, time, false);
            pen.figures(&right, r.right(), cy, 12.0, 600, time, true);
        }
    }

    fn volume(&mut self, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, ctx: &Ctx) {
        let Some(level) = self.volume_drag.or(app.volume()) else { return };
        self.avoid.push(r);
        let s = pen.scale;
        let cy = r.y + r.h / 2.0;
        let edge = 28.0 * s;
        let icon_box = Rect::new(r.x - 4.0 * s, cy - edge / 2.0, edge, edge);
        let hot_icon = self.hover("volume-icon", 0, icon_box);
        let down_icon = self.press("volume-icon", 0, icon_box);
        let glyph = match level {
            l if l <= 0.0 => Icon::VOLUME_MUTED,
            l if l < 0.5 => Icon::VOLUME_LOW,
            _ => Icon::VOLUME_HIGH,
        };
        let (ix, iy) = (icon_box.x + icon_box.w / 2.0, cy);
        let mark = pen.layer.mark();
        pen.icon(glyph, ix, iy, 16.0, [1.0, 1.0, 1.0, 0.6 + 0.3 * hot_icon - 0.15 * down_icon]);
        pen.layer.transform(mark, (ix, iy), 1.0 + 0.08 * hot_icon - 0.14 * down_icon, (0.0, 0.0));
        self.hits.push((icon_box, Hit::Action(Action::Mute)));
        self.tip(icon_box, if level <= 0.0 { "Unmute" } else { "Mute" });
        let start = icon_box.right() + 6.0 * s;
        let track = Rect::new(start, cy - 2.5 * s, (r.right() - start).max(1.0), 5.0 * s);
        let zone = Rect::new(track.x - 6.0 * s, track.y - 10.0 * s, track.w + 12.0 * s, 24.0 * s);
        let on = self.hovered(zone, ctx) || self.volume_drag.is_some();
        let hot = self.motion.hover(motion::key("volume", 0), on);
        let thick = (6.0 + 2.0 * hot) * s;
        let bar = Rect::new(track.x, track.y + (5.0 * s - thick) / 2.0, track.w, thick);
        pen.panel(bar, &self.groove(ink, thick / 2.0, s, hot));
        let frac = self.motion.glide(motion::key("volume-fill", 0), level.clamp(0.0, 1.0) as f32 * bar.w, self.volume_drag.is_some()) / bar.w.max(1.0);
        let lit = bar.inset(1.0 * s);
        let cut = bar.x + bar.w * frac;
        if cut - lit.x > 0.5 {
            let keep = pen.clip;
            pen.clip = [keep[0].max(lit.x - 1.0), keep[1], keep[2].min(cut), keep[3]];
            pen.panel(lit, &Panel::flat([1.0, 1.0, 1.0, 0.68 + 0.22 * hot], lit.h / 2.0));
            pen.clip = keep;
        }
        let hit = Rect::new(track.x - 6.0 * s, track.y - 12.0 * s, track.w + 12.0 * s, 26.0 * s);
        self.volume_bar = Some(bar);
        self.hits.push((hit, Hit::Volume));
        self.tip(hit, &format!("Volume {}%", (level * 100.0).round()));
    }

    #[allow(clippy::too_many_arguments)]
    fn mode_button(&mut self, pen: &mut Pen, hit_box: Rect, glyph: Icon, active: bool, index: usize, action: Action, tip: &str) {
        let s = pen.scale;
        let hot = self.hover("transport", index, hit_box);
        let down = self.press("transport", index, hit_box);
        let on = self.motion.latch(motion::key("transport-mode", index), active, motion::FADE, motion::FADE, motion::EASE_OUT);
        let (cx, cy) = (hit_box.x + hit_box.w / 2.0, hit_box.y + hit_box.h / 2.0);
        let button = pen.layer.mark();
        pen.icon(glyph, cx, cy, 21.0, [1.0, 1.0, 1.0, 0.5 + 0.45 * on + 0.15 * hot - 0.15 * down]);
        if on > 0.01 {
            let d = 4.0 * s * (0.4 + 0.6 * on);
            pen.panel(Rect::new(cx - d / 2.0, cy + 15.0 * s, d, d), &Panel::flat([1.0, 1.0, 1.0, 0.9 * on], d / 2.0));
        }
        pen.layer.transform(button, (cx, cy), 1.0 + 0.08 * hot - 0.14 * down, (0.0, 0.0));
        self.hits.push((hit_box, Hit::Action(action)));
        self.tip(hit_box, tip);
    }

    fn transport(&mut self, pen: &mut Pen, app: &App, r: Rect, compact: bool) {
        self.avoid.push(r);
        let s = pen.scale;
        let playing = app.snapshot.as_ref().is_some_and(|x| x.status == Status::Playing);
        let big = if compact { 44.0 * s } else { 58.0 * s };
        let small = if compact { 36.0 * s } else { 44.0 * s };
        let gap = if compact { 8.0 * s } else { (r.w * 0.09).max(22.0 * s) };
        let total = big + small * 2.0 + gap * 2.0;
        let x0 = if compact { r.x } else { r.x + (r.w - total) / 2.0 };
        let cy = r.y + r.h / 2.0;
        let buttons = [
            (Rect::new(x0, cy - small / 2.0, small, small), Action::Previous),
            (Rect::new(x0 + small + gap, cy - big / 2.0, big, big), Action::PlayPause),
            (Rect::new(x0 + small + gap * 2.0 + big, cy - small / 2.0, small, small), Action::Next),
        ];
        let modes = app.snapshot.as_ref().filter(|_| !compact && self.parts.modes).map(|x| (x.shuffle, x.repeat));
        let edge = 40.0 * s;
        if let Some((Some(on), _)) = modes {
            let hit_box = Rect::new(r.x - (edge - 24.0 * s) / 2.0, cy - edge / 2.0, edge, edge);
            self.mode_button(pen, hit_box, Icon::SHUFFLE, on, 3, Action::Shuffle, if on { "Shuffle is on" } else { "Shuffle" });
        }
        if let Some((_, Some(mode))) = modes {
            let hit_box = Rect::new(r.right() - edge + (edge - 24.0 * s) / 2.0, cy - edge / 2.0, edge, edge);
            let (glyph, tip) = match mode {
                Repeat::Off => (Icon::REPEAT, "Repeat"),
                Repeat::Playlist => (Icon::REPEAT, "Repeating all"),
                Repeat::Track => (Icon::REPEAT_ONE, "Repeating this song"),
            };
            self.mode_button(pen, hit_box, glyph, mode != Repeat::Off, 4, Action::Repeat, tip);
        }
        if !self.parts.buttons {
            return;
        }
        for (i, (hit_box, action)) in buttons.into_iter().enumerate() {
            let hot = self.hover("transport", i, hit_box);
            let down = self.press("transport", i, hit_box);
            let b = hit_box;
            let main = action == Action::PlayPause;
            let color = [1.0, 1.0, 1.0, 0.8 + 0.2 * hot - 0.15 * down];
            let glyph_h = b.h * if main { 0.62 } else { 0.48 };
            let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
            let button = pen.layer.mark();
            match action {
                Action::PlayPause => {
                    let p = self.motion.latch(motion::key("transport-playing", 0), playing, motion::FADE, motion::FADE, motion::EASE_OUT);
                    for (pause, k) in [(true, p), (false, 1.0 - p)] {
                        if k <= 0.01 {
                            continue;
                        }
                        let mark = pen.layer.mark();
                        let radius = glyph_h * 0.09;
                        if pause {
                            let bar = glyph_h * 0.3;
                            let gap = glyph_h * 0.24;
                            pen.fill(Rect::new(cx - gap / 2.0 - bar, cy - glyph_h / 2.0, bar, glyph_h), color, radius);
                            pen.fill(Rect::new(cx + gap / 2.0, cy - glyph_h / 2.0, bar, glyph_h), color, radius);
                        } else {
                            let w = glyph_h * 0.88;
                            pen.triangle(Rect::new(cx - w * 0.42, cy - glyph_h / 2.0, w, glyph_h), color, radius, false);
                        }
                        pen.layer.fade(mark, k);
                        pen.layer.transform(mark, (cx, cy), 0.6 + 0.4 * k, (0.0, 0.0));
                    }
                }
                _ => {
                    let left = action == Action::Previous;
                    let w = glyph_h * 0.86;
                    let x = cx - w;
                    let radius = glyph_h * 0.08;
                    for j in 0..2 {
                        pen.triangle(Rect::new(x + w * j as f32, cy - glyph_h / 2.0, w, glyph_h), color, radius, left);
                    }
                }
            }
            pen.layer.transform(button, (cx, cy), 1.0 + 0.08 * hot - 0.14 * down, (0.0, 0.0));
            self.hits.push((hit_box, Hit::Action(action)));
            let tip = match action {
                Action::PlayPause if playing => "Pause",
                Action::PlayPause => "Play",
                Action::Previous => "Previous track",
                _ => "Next track",
            };
            self.tip(hit_box, tip);
        }
    }

    fn draw_message(&mut self, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, ctx: &Ctx) -> bool {
        let s = pen.scale;
        let idle_text = self.embed.as_ref().and_then(|e| e.idle_text.clone()).filter(|_| !matches!(app.lyrics, LyricsState::Ready { .. } | LyricsState::Loading));
        if idle_text.is_none() && !self.parts.messages {
            return false;
        }
        let (title, hint, busy) = match &app.lyrics {
            _ if let Some(text) = &idle_text => (text.clone(), String::new(), false),
            LyricsState::NotFound if app.demo_shown() => {
                let shaped = pen.shape("The demo lyrics couldn't load right now. Everything else still works.", 16.0, 500, Some(r.w.min(520.0 * s)), TextAlign::Center);
                let x = r.x + (r.w - shaped.width.max(r.w.min(520.0 * s))) / 2.0;
                pen.shaped(&shaped, x, r.y + (r.h - shaped.height) / 2.0, ink.t(0.55));
                return false;
            }
            LyricsState::NoPlayer => (
                "No music player found".to_string(),
                app.player_error.clone().unwrap_or_else(|| crate::player::words::START.into()),
                false,
            ),
            LyricsState::NoTrack => ("Nothing is playing".to_string(), "Play a song and its lyrics show up here.".to_string(), false),
            LyricsState::Unsupported(what) => (what.to_string(), "There are no lyrics for this.".to_string(), false),
            LyricsState::Waiting | LyricsState::Loading => ("Looking for lyrics".to_string(), String::new(), true),
            LyricsState::NotFound if self.embed.is_some() => ("No lyrics for this song".to_string(), String::new(), false),
            LyricsState::NotFound => ("No lyrics for this song".to_string(), "Syncs searches every provider, and the Library adds your own.".to_string(), false),
            LyricsState::Ready { .. } => return false,
        };
        let cx = r.x + r.w / 2.0;
        let size = if busy { 18.0 } else { (app.cfg.desktop.text_size * 0.8).clamp(22.0, 48.0) };
        let shaped = pen.shape(&title, size, if busy { 600 } else { 700 }, Some(r.w), TextAlign::Center);
        let hint_w = r.w.min(620.0 * s);
        let hint_shaped = (!hint.is_empty())
            .then(|| pen.shape(&hint, 16.0, 500, Some(hint_w), TextAlign::Center))
            .filter(|h| self.embed.is_none() || shaped.height + h.height + 12.0 * s <= r.h);
        let with_logo = idle_text.is_none() && matches!(app.lyrics, LyricsState::NoPlayer | LyricsState::NoTrack);
        let mark = size * 2.6 * s;
        let spinner = 40.0 * s;
        let lead = if busy && self.embed.is_some() && spinner + 22.0 * s + shaped.height > r.h {
            0.0
        } else if busy {
            spinner + 22.0 * s
        } else if with_logo && mark + 20.0 * s < r.h * 0.5 {
            mark + 20.0 * s
        } else {
            0.0
        };
        let hint_h = hint_shaped.as_ref().map_or(0.0, |h| h.height + 12.0 * s);
        let block = lead + shaped.height + hint_h;
        let top = r.y + ((r.h - block) / 2.0).max(0.0);
        if busy && lead > 0.0 {
            self.spinner(pen, cx, top + spinner / 2.0, spinner, ink, ctx.wall);
        } else if lead > 0.0 {
            self.logo(pen, Rect::new(cx - mark / 2.0, top, mark, mark), 1.0);
        }
        let y = top + lead;
        pen.shaped(&shaped, r.x, y, ink.t(if busy { 0.72 } else { 0.9 }));
        if let Some(h) = &hint_shaped {
            pen.shaped(h, cx - hint_w / 2.0, y + shaped.height + 12.0 * s, ink.t(0.6));
        }
        busy
    }

    fn spinner(&self, pen: &mut Pen, cx: f32, cy: f32, size: f32, ink: &Ink, wall: f64) {
        use std::f32::consts::{PI, TAU};
        let thick = size * 0.1;
        let ring = size / 2.0 - thick / 2.0;
        let breathe = 0.5 - 0.5 * (wall * 2.4).cos() as f32;
        let span = 0.16 * PI + 0.58 * PI * breathe;
        let turn = ((wall * 1.25).fract() as f32 * TAU + breathe * 0.9).rem_euclid(TAU);
        pen.arc(cx, cy, ring, thick, 0.0, PI, ink.t(0.12));
        pen.arc(cx, cy, ring, thick, turn, span, ink.t(0.85));
    }

    fn draw_status(&mut self, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, ctx: &Ctx) {
        let s = pen.scale;
        let a = self.status_in;
        let pill_h = STATUS_PILL * s;
        let margin = STATUS_MARGIN * s;
        let cy = r.y + STATUS_H * s - margin - pill_h / 2.0;
        let left = match &app.snapshot {
            Some(snap) => {
                let mode = if app.cfg.player.mode == crate::config::PlayerMode::Auto { "auto" } else { "fixed" };
                format!("{} · {mode}", snap.player.display_name())
            }
            None => "No player".into(),
        };
        let playing = app.snapshot.as_ref().is_some_and(|x| x.status == Status::Playing);
        let player_color = if playing { ink.a(0.85 * a) } else { ink.t(0.5 * a) };
        let icon = match app.snapshot.as_ref().map(|x| x.status) {
            Some(Status::Playing) => Icon::PLAY,
            Some(Status::Paused) => Icon::PAUSE,
            _ => Icon::PLAYER,
        };
        let chip_w = |pen: &mut Pen, label: &str, icon: bool| {
            if label.is_empty() {
                return pill_h;
            }
            let iw = if icon { (STATUS_ICON + STATUS_ICON_GAP) * s } else { 0.0 };
            STATUS_PAD * s * 2.0 + iw + pen.measure(label, STATUS_TEXT, 600)
        };
        let mark = pill_h + 4.0 * s;
        self.logo(pen, Rect::new(r.x + margin, cy - mark / 2.0, mark, mark), a);
        let player_chip = Rect::new(r.x + margin + mark + STATUS_GAP * s + 2.0 * s, cy - pill_h / 2.0, chip_w(pen, &left, true), pill_h);
        let hot = self.hover("status-player", 0, player_chip);
        let down = self.press("status-player", 0, player_chip);
        if self.popover.k <= 0.0 {
            pen.panel(player_chip.scale_about_center(1.0 - 0.03 * down), &ink.bar_chip(pill_h / 2.0, s, hot, down).faded(a));
            self.status_content(pen, player_chip, Some(icon), &left, player_color);
        }
        self.hits.push((player_chip, Hit::Action(Action::Players)));
        if !self.popover.open {
            self.tip(player_chip, "Choose a player");
        }
        self.popover.face = Some(super::player_menu::Face {
            rect: player_chip,
            icon,
            label: left.clone(),
            color: player_color,
            hot,
            down,
            alpha: a,
        });
        let mut parts: Vec<StatusPart> = Vec::new();
        let offset = app.cfg.sync.offset_ms + app.track_offset_ms();
        if offset != 0 {
            parts.push((format!("offset {offset:+} ms"), Some(Icon::TIMER), None, None));
        }
        if app.follow.manual {
            parts.push(("Follow the song".into(), Some(Icon::SCROLL), Some(Action::Follow), None));
        }
        if let Some(hint) = app.update_hint() {
            parts.push((hint, Some(Icon::UPDATE), Some(Action::Updates), None));
        }
        parts.push(("Syncs".into(), Some(Icon::SYNCS), Some(Action::Syncs), None));
        parts.push(("Library".into(), Some(Icon::LIBRARY), Some(Action::Library), None));
        parts.push(("Settings".into(), Some(Icon::SETTINGS), Some(Action::Settings), None));
        let (glyph, tip) = if ctx.fullscreen { (Icon::MINIMIZE, "Exit fullscreen") } else { (Icon::MAXIMIZE, "Fullscreen") };
        parts.push((String::new(), Some(glyph), Some(Action::Fullscreen), Some(tip)));
        let mut x = r.right() - margin;
        for (label, icon, action, tip) in parts.iter().rev() {
            let w = chip_w(pen, label, icon.is_some());
            if x - w < player_chip.right() + margin * 2.0 {
                break;
            }
            x -= w;
            let n = motion::key(&action.map(|a| format!("{a:?}")).unwrap_or_else(|| "offset".into()), 0) as usize;
            let from_right = self.motion.glide(motion::key("status-x", n), r.right() - x, false);
            let appear = self.motion.toward(motion::key("status-in", n), true, motion::OPEN, motion::CLOSE, motion::EASE_OUT);
            let chip = Rect::new(r.right() - from_right, cy - pill_h / 2.0, w, pill_h);
            let mark = pen.layer.mark();
            let hot = if action.is_some() { self.hover("status", n, chip) } else { 0.0 };
            let down = if action.is_some() { self.press("status", n, chip) } else { 0.0 };
            if action.is_some() {
                pen.panel(chip.scale_about_center(1.0 - 0.03 * down), &ink.bar_chip(pill_h / 2.0, s, hot, down).faded(a));
            }
            let alpha = if action.is_some() { 0.74 + 0.24 * hot } else { 0.75 };
            self.status_content(pen, chip, *icon, label, ink.t(alpha * a));
            pen.layer.fade(mark, appear);
            pen.layer.transform(mark, (chip.x + chip.w / 2.0, chip.y + chip.h / 2.0), 0.9 + 0.1 * appear, (0.0, 0.0));
            if let Some(act) = action {
                self.hits.push((chip, Hit::Action(*act)));
            }
            if let Some(t) = tip {
                self.tip(chip, t);
            }
            x -= STATUS_GAP * s;
        }
        self.status_view(pen, app, (player_chip.right() + margin * 2.0, x - margin), r.x + r.w / 2.0, cy, ink, a);
    }

    #[allow(clippy::too_many_arguments)]
    fn status_view(&mut self, pen: &mut Pen, app: &App, (lo, hi): (f32, f32), mid: f32, cy: f32, ink: &Ink, a: f32) {
        let LyricsState::Ready { prepared, .. } = &app.lyrics else { return };
        let s = pen.scale;
        let pill_h = STATUS_PILL * s;
        let lyrics = &prepared.lyrics;
        let mut toggles: Vec<(Icon, Action, bool, &str)> = Vec::new();
        if lyrics.has_translation() {
            let on = app.cfg.lyrics.translation;
            toggles.push((Icon::TRANSLATION, Action::ToggleTranslation, on, if on { "Hide translation" } else { "Show translation" }));
        }
        if lyrics.has_romanization() {
            let on = app.cfg.lyrics.romanization;
            toggles.push((Icon::ROMANIZATION, Action::ToggleRomanization, on, if on { "Hide romanization" } else { "Show romanization" }));
        }
        if app.cfg.desktop.status_vocals && lyrics.lines.iter().any(|l| !l.background.is_empty()) {
            let on = app.cfg.lyrics.background_vocals;
            toggles.push((Icon::VOCALS, Action::ToggleBackgroundVocals, on, if on { "Hide background vocals" } else { "Show background vocals" }));
        }
        let show_styles = app.cfg.desktop.status_style;
        let styles = [
            ("Rise", VisualStyle::Rise, "Words rise and glow as they are sung"),
            ("Flow", VisualStyle::Flow, "A soft edge sweeps through each line"),
        ];
        let inset = 3.0 * s;
        let widths: Vec<f32> = styles.iter().map(|(l, ..)| pen.measure(l, STATUS_TEXT, 600) + 24.0 * s).collect();
        let seg_w = if show_styles { widths.iter().sum::<f32>() + inset * 2.0 } else { 0.0 };
        let gap = if show_styles && !toggles.is_empty() { 4.0 * s + STATUS_GAP * s } else { 0.0 };
        let total = seg_w + gap + toggles.len() as f32 * (pill_h + STATUS_GAP * s) - if toggles.is_empty() { 0.0 } else { STATUS_GAP * s };
        if total <= 0.0 || hi - lo < total {
            return;
        }
        let x0 = (mid - total / 2.0).min(hi - total).max(lo);
        let seg = Rect::new(x0, cy - pill_h / 2.0, seg_w, pill_h);
        let mut x = seg.right() + gap;
        if show_styles {
            self.status_styles(pen, app, seg, &styles, &widths, inset, ink, a);
        }
        for (j, (icon, action, on, tip)) in toggles.into_iter().enumerate() {
            let b = Rect::new(x, cy - pill_h / 2.0, pill_h, pill_h);
            let hot = self.hover("status-toggle", j, b);
            let down = self.press("status-toggle", j, b);
            let lit = self.motion.latch(motion::key("status-toggle-on", j), on, motion::FADE, motion::FADE, motion::EASE);
            let chip = ink.bar_chip(pill_h / 2.0, s, hot, down);
            pen.panel(b.scale_about_center(1.0 - 0.04 * down), &Panel {
                fill: mix_color(chip.fill, rgba(ink.bright(), 0.42), lit),
                ..chip
            }.faded(a));
            let alpha = 0.66 + 0.2 * hot + 0.34 * lit;
            pen.icon(icon, b.x + b.w / 2.0, cy, STATUS_ICON + 1.0, ink.t(alpha.min(1.0) * a));
            self.hits.push((b, Hit::Action(action)));
            self.tip(b, tip);
            x += pill_h + STATUS_GAP * s;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn status_styles(&mut self, pen: &mut Pen, app: &App, seg: Rect, styles: &[(&str, VisualStyle, &str)], widths: &[f32], inset: f32, ink: &Ink, a: f32) {
        let s = pen.scale;
        let pill_h = seg.h;
        let cy = seg.y + seg.h / 2.0;
        pen.panel(seg, &ink.bar_chip(pill_h / 2.0, s, 0.0, 0.0).faded(a));
        let cur = styles.iter().position(|(_, v, _)| *v == app.cfg.appearance.style).unwrap_or(0);
        let mut sx = seg.x + inset;
        let mut spans = Vec::with_capacity(styles.len());
        for w in widths {
            spans.push((sx, *w));
            sx += w;
        }
        let (cx, cw) = spans[cur];
        let px = self.motion.glide(motion::key("status-style", 0), cx - seg.x, false);
        let pw = self.motion.glide(motion::key("status-style", 1), cw, false);
        let knob_h = pill_h - inset * 2.0;
        let knob = Panel { border: 0.0, stroke: [0.0; 4], shadow: 0.0, shadow_alpha: 0.0, rim: 0.0, sheen: 0.0, cap: 0.0, inset: 0.0, ..ink.lens(knob_h / 2.0, s) };
        pen.panel(Rect::new(seg.x + px, seg.y + inset, pw, knob_h), &knob.faded(a));
        for (j, ((label, _, tip), (x, w))) in styles.iter().zip(spans).enumerate() {
            let b = Rect::new(x, seg.y, w, seg.h);
            let on = j == cur;
            let hot = self.hover("status-style", 10 + j, b);
            let lit = self.motion.latch(motion::key("status-style-on", j), on, motion::FADE, motion::FADE, motion::EASE);
            let color = ink.t((0.5 + 0.4 * hot * (1.0 - lit) + 0.46 * lit) * a);
            pen.label_mid_center(label, x + w / 2.0, cy, STATUS_TEXT, 600, color);
            if !on {
                self.hits.push((b, Hit::Action(Action::ToggleStyle)));
                self.tip(b, tip);
            }
        }
    }

    pub fn status_content(&self, pen: &mut Pen, chip: Rect, icon: Option<Icon>, label: &str, color: Color) {
        let s = pen.scale;
        let cy = chip.y + chip.h / 2.0;
        if label.is_empty() {
            if let Some(i) = icon {
                pen.icon(i, chip.x + chip.w / 2.0, cy, STATUS_ICON, color);
            }
            return;
        }
        let mut x = chip.x + STATUS_PAD * s;
        if let Some(i) = icon {
            pen.icon(i, x + STATUS_ICON * s / 2.0, cy, STATUS_ICON, color);
            x += (STATUS_ICON + STATUS_ICON_GAP) * s;
        }
        pen.label_mid(label, x, cy, STATUS_TEXT, 600, color);
    }

    fn lyric_target(&self, app: &App, ctx: &Ctx) -> Option<(f64, Rect)> {
        if app.cfg.desktop.hover_highlight == HoverHighlight::Off || app.cfg.scroll.click_seek == ClickSeek::Off {
            return None;
        }
        if !app.can_control() || ctx.cursor_hidden {
            return None;
        }
        let (x, y) = ctx.cursor?;
        if !(matches!(app.overlay, Overlay::None) || self.beside_dock(app, x, y)) || self.menu.as_ref().is_some_and(|m| m.open) || self.popover.open {
            return None;
        }
        if self.placed_fields.iter().any(|p| p.area.contains(x, y)) {
            return None;
        }
        match self.hits.iter().rev().find(|(r, _)| r.contains(x, y))? {
            (r, Hit::Lyric(time)) => Some((*time, self.lyric_box(*time, lyric_group(&self.hits, *r, *time)))),
            _ => None,
        }
    }

    fn lyric_box(&self, time: f64, group: Rect) -> Rect {
        let near = Rect::new(group.x - 1.0, group.y - 1.0, group.w + 2.0, group.h + 2.0);
        self.lyric_marks
            .iter()
            .filter(|(r, t)| *t == time && r.intersect(&near).is_some())
            .map(|(r, _)| *r)
            .reduce(|a, b| {
                let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
            })
            .unwrap_or(group)
    }

    fn locate_lyric(&self, time: f64, last: Rect) -> Option<Rect> {
        let center = |r: &Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let (lx, ly) = center(&last);
        self.hits
            .iter()
            .filter(|(_, h)| matches!(h, Hit::Lyric(t) if *t == time))
            .map(|(r, _)| *r)
            .min_by(|a, b| {
                let d = |r: &Rect| {
                    let (x, y) = center(r);
                    (x - lx).abs() + (y - ly).abs()
                };
                d(a).total_cmp(&d(b))
            })
            .map(|r| self.lyric_box(time, lyric_group(&self.hits, r, time)))
    }

    fn draw_lyric_hover(&mut self, frame: &mut Frame, app: &App, ink: &Ink, ctx: &Ctx) {
        let target = self.lyric_target(app, ctx);
        if let Some((time, r)) = target
            && !self.lyric_hover.iter().any(|(t, _, _)| *t == time)
        {
            self.lyric_hover.push((time, 0.0, r));
        }
        let pressed = self.pressed.is_some();
        let tint = app.cfg.desktop.hover_highlight == HoverHighlight::Colored;
        let flow = app.cfg.appearance.style == VisualStyle::Flow;
        let (fade_in, fade_out, curve) = if tint { (motion::TINT_IN, motion::TINT_OUT, motion::EASE) } else { (motion::POP_IN, motion::POP_OUT, motion::EASE_OUT) };
        let mut hover = std::mem::take(&mut self.lyric_hover);
        for (time, k, r) in &mut hover {
            let on = target.is_some_and(|(t, _)| t == *time);
            let key = motion::key("lyric-hover", time.to_bits() as usize);
            *k = if flow {
                self.motion.spring(key, on, bloom::HIGHLIGHT_SPRING, bloom::RELEASE_SPRING)
            } else {
                self.motion.toward(key, on, fade_in, fade_out, curve)
            };
            if let Some(found) = if on { target.map(|(_, r)| r) } else { self.locate_lyric(*time, *r) } {
                *r = found;
            }
        }
        hover.retain(|(time, k, _)| *k > 0.001 || target.is_some_and(|(t, _)| t == *time));
        let excess = hover.len().saturating_sub(if tint { LYRIC_TINTS } else { LYRIC_BOXES });
        hover.drain(..excess);
        self.lyric_hover = hover;
        let down = if flow {
            let held = target.is_some() && pressed;
            let down = self.motion.spring(motion::key("lyric-press", 0), held, bloom::HIGHLIGHT_SPRING, bloom::RELEASE_SPRING);
            let time = target.filter(|_| held).map(|(t, _)| t).or(self.lyric_press.map(|(t, _)| t));
            self.lyric_press = time.filter(|_| down.abs() > 0.001).map(|t| (t, down));
            down
        } else {
            self.lyric_press = None;
            self.motion.press(motion::key("lyric-hover", 0), target.is_some() && pressed)
        };
        let Some((slot, area, edge)) = self.lyric_slot else { return };
        if app.cfg.desktop.hover_highlight != HoverHighlight::Box {
            return;
        }
        let s = ctx.scale;
        let ch = lyrics::row_height(&app.cfg, s);
        let words = app.cfg.scroll.click_seek == ClickSeek::Words;
        let pad = if words { ch * 0.3 } else { ch * 0.45 };
        let (px, py) = (pad + ch * 0.26, pad);
        if flow {
            let em = (app.cfg.desktop.text_size * s).max(8.0);
            let margin = em * bloom::HIGHLIGHT_MARGIN as f32;
            let radius = em * bloom::HIGHLIGHT_RADIUS as f32;
            for (i, (time, k, r)) in self.lyric_hover.iter().enumerate() {
                let squeeze = match self.lyric_press {
                    Some((t, p)) if t == *time => 1.0 + (bloom::TOUCH_DOWN_SCALE - 1.0) * p,
                    _ => 1.0,
                };
                let (w, h) = ((r.w + margin * 2.0) * squeeze, (r.h + margin * 2.0) * squeeze);
                let b = Rect::new(r.x + r.w / 2.0 - w / 2.0, r.y + r.h / 2.0 - h / 2.0, w, h);
                let Some(q) = frame.scene.quads.get_mut(slot + i) else { continue };
                *q = super::renderer::Quad {
                    rect: [b.x, b.y, b.w, b.h],
                    shape: [(radius * squeeze).min(b.h * 0.5), 0.0, 0.0, 0.0],
                    fill: ink.t(bloom::HIGHLIGHT_FILL * k.max(0.0)),
                    clip: area.clip(),
                    edge,
                    ..Default::default()
                };
            }
            return;
        }
        for (i, (time, k, r)) in self.lyric_hover.iter().enumerate() {
            let on = target.is_some_and(|(t, _)| t == *time);
            let grow = 0.94 + 0.06 * k;
            let (w, h) = ((r.w + px * 2.0) * grow, (r.h + py * 2.0) * grow);
            let b = Rect::new(r.x + r.w / 2.0 - w / 2.0, r.y + r.h / 2.0 - h / 2.0, w, h);
            let radius = if words { b.h * 0.5 } else { (b.h * 0.5).min(ch * 0.75) };
            let press = if on { down } else { 0.0 };
            let Some(q) = frame.scene.quads.get_mut(slot + i) else { continue };
            *q = super::renderer::Quad {
                rect: [b.x, b.y, b.w, b.h],
                shape: [radius, s.max(1.0), 0.0, 0.0],
                fill: ink.t((0.07 + 0.04 * press) * k),
                stroke: ink.rim(0.07 * k),
                clip: area.clip(),
                edge,
                ..Default::default()
            };
        }
    }

    fn corner_button(&mut self, pen: &mut Pen, ink: &Ink, ctx: &Ctx, (w, h): (f32, f32), blocked: bool) {
        let s = pen.scale;
        let size = STATUS_PILL * s;
        let margin = STATUS_MARGIN * s;
        let r = Rect::new(w - margin - size, h - margin - size, size, size);
        let shown = ctx.fullscreen && !blocked;
        self.corner = shown.then_some(r);
        let near = match ctx.cursor.filter(|_| shown && !ctx.cursor_hidden) {
            Some((x, y)) => {
                let dx = (r.x - x).max(x - r.right()).max(0.0);
                let dy = (r.y - y).max(y - r.bottom()).max(0.0);
                let d = (dx * dx + dy * dy).sqrt();
                1.0 - ((d - CORNER_NEAR * s) / ((CORNER_FAR - CORNER_NEAR) * s)).clamp(0.0, 1.0)
            }
            None => 0.0,
        };
        let a = (self.motion.glide(motion::key("corner-fullscreen", 0), near * 100.0, false) / 100.0).clamp(0.0, 1.0);
        if a <= 0.005 {
            return;
        }
        let a = a * a * (3.0 - 2.0 * a);
        let hot = self.hover("corner-fullscreen", 0, r);
        let down = self.press("corner-fullscreen", 0, r);
        pen.panel(r.scale_about_center(1.0 - 0.03 * down), &ink.bar_chip(size / 2.0, s, hot, down).faded(a));
        self.status_content(pen, r, Some(Icon::MINIMIZE), "", ink.t((0.74 + 0.24 * hot) * a));
        if near >= 0.999 {
            self.hits.push((r, Hit::Action(Action::Fullscreen)));
            self.tip(r, "Exit fullscreen");
        }
    }

    fn draw_toast(&mut self, pen: &mut Pen, app: &App, r: Rect, ink: &Ink) -> bool {
        let s = pen.scale;
        if let Some((msg, _)) = &app.toast {
            self.toast_text = msg.clone();
        }
        let k = self.motion.toward(motion::key("toast", 0), app.toast.is_some(), motion::OPEN, motion::CLOSE, motion::EASE_OUT);
        if k <= 0.0 {
            return false;
        }
        let place = app.cfg.desktop.toast_position;
        let corner = !matches!(place, ToastPosition::Top | ToastPosition::Bottom);
        let max_w = (r.w - 80.0 * s).min(if corner { 420.0 } else { 680.0 } * s);
        let pad = 22.0 * s;
        let natural = pen.measure(&self.toast_text, 14.5, 600).ceil() + 2.0;
        let tw = natural.min(max_w - pad * 2.0);
        let shaped = pen.shape(&self.toast_text, 14.5, 600, Some(tw), TextAlign::Center);
        let fresh = app.toast.is_some() && k < 0.25;
        let box_w = self.motion.glide(motion::key("toast-w", 0), tw + pad * 2.0, fresh);
        let box_h = self.motion.glide(motion::key("toast-h", 0), shaped.height + 22.0 * s, fresh);
        let (x, y) = self.toast_spot(r, place, box_w, box_h, s);
        let x = self.motion.glide(motion::key("toast-x", 0), x, fresh);
        let y = self.motion.glide(motion::key("toast-y", 0), y, fresh);
        let alpha = k.min(1.0);
        let away = (1.0 - alpha) * 18.0 * s * if place.top() { -1.0 } else { 1.0 };
        let radius = if shaped.lines > 1 { 18.0 * s } else { box_h / 2.0 };
        let mark = pen.layer.mark();
        let b = Rect::new(x, y, box_w, box_h);
        pen.panel(b, &ink.panel(radius.min(box_h / 2.0), s).faded(alpha));
        pen.shaped(&shaped, x + (box_w - tw) / 2.0, y + (box_h - shaped.height) / 2.0, ink.t(0.95 * alpha));
        pen.layer.transform(mark, (b.x + b.w / 2.0, b.y + b.h / 2.0), 0.96 + 0.04 * alpha, (0.0, away));
        false
    }

    fn toast_spot(&self, r: Rect, place: ToastPosition, w: f32, h: f32, s: f32) -> (f32, f32) {
        let margin = 22.0 * s;
        let gap = 12.0 * s;
        let x = match place {
            ToastPosition::TopLeft | ToastPosition::BottomLeft => r.x + margin,
            ToastPosition::TopRight | ToastPosition::BottomRight => r.right() - margin - w,
            _ => r.x + (r.w - w) / 2.0,
        };
        let top = place.top();
        let mut y = if top { r.y + margin } else { r.bottom() - margin - h };
        for _ in 0..8 {
            let probe = Rect::new(x - gap, y - gap, w + gap * 2.0, h + gap * 2.0);
            let Some(hit) = self.avoid.iter().find(|a| probe.intersect(a).is_some_and(|i| i.w > 0.5 && i.h > 0.5)) else { break };
            y = if top { hit.bottom() + gap } else { hit.y - gap - h };
        }
        (x, y.clamp(r.y + gap, (r.bottom() - gap - h).max(r.y + gap)))
    }
}

fn stacked_cover(r: Rect, shown: bool, s: f32) -> Rect {
    let art = r.h.min(84.0 * s);
    let y = r.y + (r.h - art) / 2.0;
    if shown { Rect::new(r.x, y, art, art) } else { Rect::new(r.x - 18.0 * s, y, 0.0, art) }
}

fn song_half(body: Rect, split: f32, app: &App, view: Rect) -> Rect {
    let song_w = body.w * split * 1.14;
    let x = if app.cfg.desktop.song_side == SongSide::Right { body.right() - song_w } else { body.x };
    Rect::new(x, view.y, song_w, view.h)
}

fn reflow_rect(area: Rect, goal: Rect, left: f32) -> Rect {
    let x = (area.x + (area.w - goal.w) / 2.0).max(left);
    Rect::new(x, area.y, goal.w, area.h)
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}

fn areas(body: Rect, side: bool, header: bool, split: f32, foot: bool, app: &App, ctx: &Ctx) -> (Rect, Option<(Rect, bool)>) {
    let s = ctx.scale;
    if side && header {
        let song_w = body.w * split;
        let lyrics_w = body.w - song_w;
        let pad = if ctx.fullscreen { 72.0 } else { 40.0 } * s;
        let song_right = app.cfg.desktop.song_side == SongSide::Right;
        let (song_x, lyrics_x) = if song_right { (body.x + lyrics_w, body.x) } else { (body.x, body.x + song_w) };
        let margin = (song_w * 0.12).max(pad);
        let col = (song_w - margin * 2.0).max(240.0 * s).min(song_w);
        (
            Rect::new(lyrics_x + pad, body.y, lyrics_w - pad * 2.0, body.h),
            Some((Rect::new(song_x + (song_w - col) / 2.0, body.y + pad, col, body.h - pad * 2.0), true)),
        )
    } else if header {
        let top = 112.0 * s;
        let bottom = if foot { 64.0 } else { 16.0 } * s;
        (
            Rect::new(body.x + 36.0 * s, body.y + top, body.w - 72.0 * s, body.h - top - bottom),
            Some((Rect::new(body.x + 24.0 * s, body.y + 20.0 * s, body.w - 48.0 * s, top - 28.0 * s), false)),
        )
    } else {
        (Rect::new(body.x + 56.0 * s, body.y, body.w - 112.0 * s, body.h - 56.0 * s), None)
    }
}

fn lyric_group(hits: &[(Rect, Hit)], seed: Rect, time: f64) -> Rect {
    let mut group = seed;
    let mut grown = true;
    while grown {
        grown = false;
        for (r, _) in hits.iter().filter(|(_, h)| matches!(h, Hit::Lyric(t) if *t == time)) {
            let touches = r.y <= group.bottom() + 1.0 && r.bottom() >= group.y - 1.0 && r.x < group.right() && r.right() > group.x;
            let inside = r.x >= group.x && r.right() <= group.right() && r.y >= group.y && r.bottom() <= group.bottom();
            if touches && !inside {
                let (x, y) = (group.x.min(r.x), group.y.min(r.y));
                group = Rect::new(x, y, group.right().max(r.right()) - x, group.bottom().max(r.bottom()) - y);
                grown = true;
            }
        }
    }
    group
}
