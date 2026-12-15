use super::motion::{self, Sequence, Track};
use super::paint::{Panel, Pen, Rect, TextAlign, rgba};
use super::ui::{BRAND, Hit, Ink, Ui};
use crate::app::App;
use crate::config::WindowLayout;
use crate::ui::onboarding::{self, Step};

const LYRICS: usize = 0;
const SONG: usize = 1;
const PANEL: usize = 2;
const SIDE: usize = 3;
const CARD: usize = 4;
const LIGHT: usize = 5;
const BAR: usize = 6;
const HERO: usize = 7;
const CHANNELS: usize = 8;
const KINDS: [Track; CHANNELS] = [
    Track::Presence,
    Track::Presence,
    Track::Presence,
    Track::Position,
    Track::Position,
    Track::Position,
    Track::Presence,
    Track::Position,
];
const CARD_LIGHT: f32 = 0.45;
const BUTTON_H: f32 = 42.0;
const MARGIN: f32 = 16.0;
const HERO_LOGO: f32 = 112.0;

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Hero,
    Side { right: bool },
    Card,
}

fn place(step: Step) -> Place {
    match step {
        Step::Welcome => Place::Hero,
        Step::Customize => Place::Side { right: false },
        _ => Place::Card,
    }
}

pub fn demo_step(step: Step) -> bool {
    matches!(place(step), Place::Side { .. })
}

pub struct State {
    seq: Sequence<CHANNELS>,
    started: bool,
    pub done: Option<bool>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            seq: Sequence::new([0.0; CHANNELS], KINDS),
            started: false,
            done: None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Stage {
    pub panel: Rect,
    pub top: Rect,
    pub narrow: bool,
    pub lyrics: f32,
    pub song: f32,
    pub light: f32,
    shown: f32,
    hero: f32,
}

impl Stage {
    pub fn song_header(&self) -> bool {
        self.song > 0.001
    }
}

fn goals(step: Step, collapsed: bool, leaving: bool, side_was: f32) -> [f32; CHANNELS] {
    let mut g = [0.0; CHANNELS];
    match place(step) {
        Place::Hero => {
            g[PANEL] = 1.0;
            g[CARD] = 1.0;
            g[HERO] = 1.0;
        }
        Place::Side { right } => {
            g[PANEL] = 1.0;
            g[SIDE] = if right { 1.0 } else { 0.0 };
            g[LIGHT] = 1.0;
            g[BAR] = 1.0;
            g[LYRICS] = if right { 0.0 } else { 1.0 };
            g[SONG] = if right { 1.0 } else { 0.0 };
            if collapsed {
                g[PANEL] = 0.0;
                g[LYRICS] = 1.0;
                g[SONG] = 1.0;
            }
        }
        Place::Card => {
            g[PANEL] = 1.0;
            g[SIDE] = side_was;
            g[CARD] = 1.0;
            g[LIGHT] = CARD_LIGHT;
            g[BAR] = 1.0;
        }
    }
    if leaving {
        g = [0.0, 0.0, 0.0, g[SIDE], g[CARD], 0.0, 0.0, g[HERO]];
    }
    g
}

pub fn wide_layout(app: &App, w: f32, s: f32) -> bool {
    match app.cfg.desktop.layout {
        WindowLayout::Side => w > 620.0 * s,
        WindowLayout::Stacked => false,
        WindowLayout::Auto => w > 1080.0 * s,
    }
}

fn narrow_panel_h(h: f32, s: f32) -> f32 {
    (h * 0.46).clamp(250.0 * s, 430.0 * s).min((h - 150.0 * s).max(200.0 * s))
}

pub fn stage(ui: &mut Ui, app: &App,(w, h): (f32, f32), s: f32, split: f32) -> Option<Stage> {
    let g = app.guide.as_ref()?;
    let step = g.step;
    let collapsed = g.collapsed && demo_step(step);
    let leaving = g.leaving;
    let wide = wide_layout(app, w, s);
    let side_was = ui.tour.seq.goal(SIDE);
    let goal = goals(step, collapsed, leaving.is_some(), side_was);
    if ui.tour.started {
        ui.tour.seq.aim(goal);
    } else {
        ui.tour.seq.snap(goal);
        ui.tour.started = true;
    }
    ui.motion.sequence(&mut ui.tour.seq);
    let narrow_k = ui.motion.latch(motion::key("tour-narrow", 0), !wide, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
    if let Some(skipped) = leaving
        && !ui.tour.seq.moving()
    {
        ui.tour.done = Some(skipped);
    }
    let seq = &ui.tour.seq;
    let v = |i: usize| seq.get(i);
    let (shown, side, card, hero) = (v(PANEL), v(SIDE), v(CARD), v(HERO));
    let margin = MARGIN * s;

    let song_w = w * split;
    let left = Rect::new(margin, margin, song_w - margin * 1.5, h - margin * 2.0);
    let right = Rect::new(song_w + margin * 0.5, margin, w - song_w - margin * 1.5, h - margin * 2.0);
    let mut side_rect = left.lerp(&right, side);
    let out = 1.0 - shown;
    if out > 0.0 {
        let away = if side < 0.5 { -(side_rect.right() + margin) } else { w - side_rect.x + margin };
        side_rect.x += away * out * (1.0 - card);
    }
    let cw = (w - margin * 6.0).min(620.0 * s);
    let ch = (h - margin * 6.0).min(660.0 * s);
    let card_rect = Rect::new((w - cw) / 2.0, (h - ch) / 2.0, cw, ch);
    let hero_rect = Rect::new(0.0, 0.0, w, h);
    let center = card_rect.lerp(&hero_rect, hero);
    let wide_panel = side_rect.lerp(&center, card);

    let ph = narrow_panel_h(h, s);
    let bottom_y = h - ph - margin + (ph + margin * 2.0) * out * (1.0 - card);
    let bottom = Rect::new(margin, bottom_y, w - margin * 2.0, ph);
    let full = Rect::new(0.0, 0.0, w, h);
    let narrow_panel = bottom.lerp(&full, card);
    let panel = wide_panel.lerp(&narrow_panel, narrow_k);

    let top_h = h - (ph + margin) * shown * (1.0 - card) * narrow_k;
    let top = Rect::new(0.0, 0.0, w, top_h.max(1.0));

    Some(Stage {
        panel,
        top,
        narrow: !wide,
        lyrics: v(LYRICS),
        song: v(SONG),
        light: v(LIGHT),
        shown,
        hero,
    })
}

#[allow(clippy::too_many_arguments)]
fn button(ui: &mut Ui, pen: &mut Pen, b: Rect, label: &str, primary: bool, id: usize, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let hot = ui.hover("tour-button", id, b);
    let down = ui.press("tour-button", id, b);
    let r = b.scale_about_center(1.0 - 0.03 * down);
    if primary {
        pen.panel(r, &Panel {
            shadow: 14.0 * s,
            shadow_alpha: 0.28,
            ..ink.gloss(ink.a(0.9 + 0.1 * hot), r.h / 2.0, s)
        }.faded(alpha));
        pen.label_mid_center(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 14.5, 650, ink.on_accent(alpha));
    } else {
        pen.panel(r, &Panel { inset: down, ..ink.button(r.h / 2.0, s, hot, down) }.faded(alpha));
        pen.label_mid_center(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 14.0, 600, ink.t((0.8 + 0.2 * hot) * alpha));
    }
}

fn primary_width(pen: &mut Pen, label: &str) -> f32 {
    pen.measure(label, 14.5, 650) + 56.0 * pen.scale
}

fn glow(pen: &mut Pen, cx: f32, cy: f32, radius: f32, alpha: f32) {
    if alpha <= 0.001 {
        return;
    }
    const RINGS: usize = 18;
    for i in 0..RINGS {
        let t = i as f32 / (RINGS - 1) as f32;
        let r = radius * (1.35 - 0.8 * t);
        let a = alpha * 0.028 * (0.4 + t);
        pen.panel(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), &Panel::flat(rgba(BRAND, a), r));
    }
}

fn skip(ui: &mut Ui, pen: &mut Pen, x: f32, y: f32, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let label = "Skip onboarding";
    let b = Rect::new(x, y, pen.measure(label, 13.0, 600) + 28.0 * s, 32.0 * s);
    button(ui, pen, b, label, false, 90, ink, alpha);
    if alpha > 0.5 {
        ui.hits.push((b, Hit::GuideSkip));
    }
}

fn hero(ui: &mut Ui, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, k: f32) -> Rect {
    let s = pen.scale;
    let col_w = (r.w - 80.0 * s).min(540.0 * s);
    let x = r.x + (r.w - col_w) / 2.0;
    let title = "Welcome to Rhylo";
    let line = onboarding::intro(Step::Welcome, app, true);
    let title_shape = pen.shape(title, 34.0, 700, Some(col_w), TextAlign::Center);
    let line_shape = pen.shape(&line, 16.0, 500, Some(col_w), TextAlign::Center);
    let logo = HERO_LOGO * s;
    let block = logo + 30.0 * s + title_shape.height + 12.0 * s + line_shape.height + 40.0 * s + BUTTON_H * s;
    let top = r.y + ((r.h - block) * 0.46).max(24.0 * s);
    let logo_rect = Rect::new(r.x + (r.w - logo) / 2.0, top, logo, logo);
    let mark = pen.layer.mark();
    let mut y = top + logo + 30.0 * s;
    pen.shaped(&title_shape, x, y, ink.t(0.97 * k));
    y += title_shape.height + 12.0 * s;
    pen.shaped(&line_shape, x, y, ink.t(0.72 * k));
    y += line_shape.height + 40.0 * s;
    let label = "Continue";
    let bw = primary_width(pen, label);
    let b = Rect::new(x + col_w - bw, y, bw, BUTTON_H * s);
    button(ui, pen, b, label, true, 0, ink, k);
    if k > 0.5 {
        ui.hits.push((b, Hit::GuideNext));
    }
    pen.layer.slide(mark, (0.0, (1.0 - k) * 10.0 * s));
    skip(ui, pen, r.x + 24.0 * s, r.y + 20.0 * s, ink, k);
    logo_rect
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, st: &Stage, ink: &Ink) -> bool {
    let Some(step) = app.guide.as_ref().map(|g| g.step) else { return false };
    let r = st.panel;
    let alpha = st.shown;
    if alpha > 0.001 {
        ui.hits.push((r, Hit::GuideArea));
        ui.guide_rect = Some(r);
    }
    if st.hero > 0.001 {
        let k = st.hero.powf(1.6) * alpha;
        let logo = hero(ui, pen, app, r, ink, k);
        glow(pen, logo.x + logo.w / 2.0, logo.y + logo.h / 2.0, logo.w * 0.95, k);
        ui.logo(pen, logo, k);
    }
    let inner = 1.0 - st.hero;
    if step != Step::Welcome && inner > 0.001 && alpha > 0.001 {
        let mark = pen.layer.mark();
        super::legacy_tour::draw(ui, pen, app, r, ink);
        pen.layer.fade(mark, alpha * inner);
    }
    ui.motion.busy
}
