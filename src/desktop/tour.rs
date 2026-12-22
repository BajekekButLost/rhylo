use super::animated::Availability;
use super::motion::{self, Sequence, Track};
use super::paint::{Panel, Pen, Rect, TextAlign, rgba};
use super::ui::{BRAND, Hit, Ink, Ui};
use crate::app::App;
use super::icons::Icon;
use crate::config::{PlayerMode, WindowLayout};
use crate::providers::{ordered_ids, provider_name};
use crate::ui::onboarding::{self, Row, Step};
use crate::ui::settings::{Direct, Item, Kind};

const SIDE: usize = 0;
const CARD: usize = 1;
const FOLD: usize = 2;
const LIGHT: usize = 3;
const BOXED: usize = 4;
const HERO: usize = 5;
const CARD_W: usize = 6;
const CARD_H: usize = 7;
const GONE: usize = 8;
const CHANNELS: usize = 9;
const KINDS: [Track; CHANNELS] = [
    Track::Position,
    Track::Position,
    Track::Position,
    Track::Position,
    Track::Position,
    Track::Position,
    Track::Position,
    Track::Position,
    Track::Presence,
];
const PACE: [f32; 3] = [0.38, 0.9, 0.55];
const FADE_IN: f32 = 0.62;
const FADE_OUT: f32 = 0.3;
const DRIFT: f32 = 22.0;
const ENTRY_POP: f32 = 0.7;
const OVERSHOOT: f32 = 0.3;
const RISE: f32 = 1.7;

fn risen(rise: f32, i: usize) -> f32 {
    motion::EASE_OUT.ease(((rise - i as f32 * 0.13) / 0.48).clamp(0.0, 1.0))
}
const RIGHT_INSET: f32 = 24.0;
const LINEAR: motion::Bezier = motion::Bezier::new(0.0, 0.0, 1.0, 1.0);
const BAR_H: f32 = 34.0;
const BUTTON_H: f32 = 42.0;
const PAD: f32 = 30.0;
const MARGIN: f32 = 16.0;
const HERO_LOGO: f32 = 112.0;
const PANEL_LOGO: f32 = 40.0;

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Hero,
    Side { right: bool },
    Card,
}

fn place(step: Step) -> Place {
    match step {
        Step::Welcome => Place::Hero,
        Step::Style | Step::Lyrics => Place::Side { right: false },
        Step::Covers | Step::Scenery => Place::Side { right: true },
        _ => Place::Card,
    }
}

pub fn demo_step(step: Step) -> bool {
    matches!(place(step), Place::Side { .. })
}

#[derive(Clone, Copy, PartialEq)]
struct View {
    step: Step,
    collapsed: bool,
    leaving: bool,
}

impl View {
    fn chrome(view: Option<View>) -> bool {
        view.is_some_and(|v| place(v.step) != Place::Hero && !v.collapsed && !v.leaving)
    }

    fn logo(view: Option<View>) -> bool {
        view.is_some_and(|v| !v.collapsed)
    }
}

type Ghost = (Vec<super::renderer::Quad>, Vec<super::renderer::GlyphInst>);

pub struct State {
    seq: Sequence<CHANNELS>,
    started: bool,
    content_h: f32,
    dropped: bool,
    narrow: bool,
    shown: Option<View>,
    measure: Option<View>,
    content_on: bool,
    chrome_on: bool,
    logo_on: bool,
    drift: (f32, f32),
    ghost: Option<Ghost>,
    entering: bool,
    rising: bool,
    pub drop: bool,
    pub done: Option<bool>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            seq: Sequence::new([0.0; CHANNELS], KINDS).paced(PACE),
            started: false,
            content_h: 0.0,
            dropped: false,
            narrow: false,
            shown: None,
            measure: None,
            content_on: false,
            chrome_on: false,
            logo_on: false,
            drift: (0.0, 1.0),
            ghost: None,
            entering: false,
            rising: false,
            drop: false,
            done: None,
        }
    }
}

const CARD_CHROME: f32 = PAD * 2.0 + BAR_H + PANEL_LOGO + 18.0 + BUTTON_H + 20.0;

#[derive(Clone, Copy)]
pub struct Stage {
    pub panel: Rect,
    pub top: Rect,
    pub narrow: bool,
    pub lyrics_dx: f32,
    pub song_dx: f32,
    pub lyrics_on: bool,
    pub song_on: bool,
    pub header_k: f32,
    pub light: f32,
    pub gone: f32,
    pub world: f32,
    entry: Option<f32>,
    rise: Option<f32>,
    pub full: Rect,
    seam: f32,
    frame: Rect,
    rest: Option<(Rect, f32)>,
    want_w: f32,
    narrow_k: f32,
    fold: f32,
    card: f32,
    hero: f32,
    content: f32,
    chrome: f32,
    logo: f32,
}

fn goals(v: View, was: [f32; CHANNELS], content_h: f32) -> [f32; CHANNELS] {
    let mut g = [0.0; CHANNELS];
    g[GONE] = 1.0;
    g[CARD_W] = was[CARD_W];
    g[CARD_H] = was[CARD_H];
    match place(v.step) {
        Place::Hero => {
            g[CARD] = 1.0;
            g[HERO] = 1.0;
            g[SIDE] = was[SIDE];
        }
        Place::Side { right } => {
            g[BOXED] = 1.0;
            g[SIDE] = if right { 1.0 } else { 0.0 };
            g[LIGHT] = 1.0;
            g[FOLD] = if v.collapsed { 1.0 } else { 0.0 };
        }
        Place::Card => {
            g[SIDE] = was[SIDE];
            g[CARD] = 1.0;
            g[BOXED] = 1.0;
            g[LIGHT] = 1.0;
            g[CARD_W] = card_width(v.step);
            g[CARD_H] = content_h.max(280.0) + CARD_CHROME;
        }
    }
    if v.leaving {
        g[GONE] = 0.0;
        g[LIGHT] = 0.0;
        g[HERO] = 0.0;
    }
    g
}

fn closed(v: View, content_h: f32) -> [f32; CHANNELS] {
    let mut g = goals(View { collapsed: true, ..v }, [0.0; CHANNELS], content_h);
    g[CARD] = 0.0;
    g[BOXED] = 1.0;
    g[FOLD] = 1.0;
    g[LIGHT] = 1.0;
    g[HERO] = 0.0;
    g
}

struct Geo {
    panel: Rect,
    frame: Rect,
    top: Rect,
    song_dx: f32,
    lyrics_dx: f32,
    header_k: f32,
}

struct Space {
    w: f32,
    h: f32,
    s: f32,
    split: f32,
    narrow_k: f32,
    lyric_left: f32,
}

fn geometry(sp: &Space, v: &[f32; CHANNELS]) -> Geo {
    let (w, h, s) = (sp.w, sp.h, sp.s);
    let margin = MARGIN * s;
    let cw = (w - margin * 6.0).min(v[CARD_W] * s).max(0.0);
    let ch = (h - margin * 6.0).min(v[CARD_H] * s).max(0.0);
    let card_rect = Rect::new((w - cw) / 2.0, (h - ch) / 2.0, cw, ch);
    let (side, card, fold, boxed) = (v[SIDE], v[CARD], v[FOLD], v[BOXED]);
    let song_w = w * sp.split;
    let lyrics_w = w - song_w;
    let side_w = song_w + (lyrics_w - song_w) * side;
    let open_w = side_w + (w - side_w) * card;
    let pw = open_w * (1.0 - fold);
    let pull = 1.0 - side * (1.0 - card);
    let x0 = -song_w * pull * (1.0 - fold);
    let strip = Rect::new(x0 + song_w, 0.0, pw, h);
    let lead = (sp.lyric_left - song_w - pad_of(0.0, 0.0, s)).max(margin);
    let inset_l = margin + (lead - margin) * side;
    let inset_r = margin + (RIGHT_INSET * s - margin) * side;
    let side_frame = Rect::new(strip.x + inset_l, margin, side_w * (1.0 - card) + w * card - inset_l - inset_r, h - margin * 2.0);
    let full = Rect::new(0.0, 0.0, w, h);
    let centered = full.lerp(&card_rect, boxed);
    let wide_frame = side_frame.lerp(&centered, card);
    let wide_song_dx = x0 - song_w * OVERSHOOT * pull * (1.0 - fold);
    let wide_lyrics_dx = x0 + song_w + pw - song_w;

    let ph = narrow_panel_h(h, s);
    let rest = (1.0 - card) * (1.0 - fold);
    let bottom = Rect::new(margin, h - ph - margin + (ph + margin * 2.0) * fold * (1.0 - card), w - margin * 2.0, ph);
    let narrow_frame = bottom.lerp(&full, card);
    let narrow_panel = narrow_frame;
    let top_h = (h - (ph + margin) * rest) * (1.0 - card);
    let narrow_song_dx = -w * (1.0 - side) * (1.0 - fold);
    let narrow_lyrics_dx = w * side * (1.0 - fold);

    let n = sp.narrow_k;
    let mix = |a: f32, b: f32| a + (b - a) * n;
    Geo {
        panel: strip.lerp(&narrow_panel, n),
        frame: wide_frame.lerp(&narrow_frame, n),
        top: Rect::new(0.0, 0.0, w, (h + (top_h - h) * n).max(1.0)),
        song_dx: mix(wide_song_dx, narrow_song_dx),
        lyrics_dx: mix(wide_lyrics_dx, narrow_lyrics_dx),
        header_k: fold.max(1.0 - n),
    }
}

pub fn wide_layout(app: &App, w: f32, s: f32) -> bool {
    match app.cfg.desktop.layout {
        WindowLayout::Side => w > 620.0 * s,
        WindowLayout::Stacked => false,
        WindowLayout::Auto => w > 1080.0 * s,
    }
}

fn narrow_panel_h(h: f32, s: f32) -> f32 {
    (h * 0.5).clamp(270.0 * s, 470.0 * s).min((h - 150.0 * s).max(200.0 * s))
}

pub fn stage(ui: &mut Ui, app: &App, (w, h): (f32, f32), s: f32, (split, lyric_left): (f32, f32)) -> Option<Stage> {
    let g = app.guide.as_ref()?;
    let want = View {
        step: g.step,
        collapsed: g.collapsed && demo_step(g.step),
        leaving: g.leaving.is_some(),
    };
    let wide = wide_layout(app, w, s);
    let intro_on = ui.intro_on;
    let t = &mut ui.tour;
    if !t.started {
        t.started = true;
        if g.welcomed() || want.leaving {
            t.seq.snap(goals(want, [0.0; CHANNELS], 0.0));
            t.shown = Some(want);
            t.rising = intro_on && want.step == Step::Welcome;
        } else {
            t.seq.snap(closed(want, 0.0));
            t.entering = true;
        }
    }
    if let Some(v) = t.shown {
        let goal = goals(v, t.seq.goals(), t.content_h);
        if t.seq.get(CARD) * t.seq.get(BOXED) < 1e-3 {
            t.seq.jump(CARD_W, goal[CARD_W]);
            t.seq.jump(CARD_H, goal[CARD_H]);
        }
        t.seq.aim(goal);
    }
    ui.motion.sequence(&mut ui.tour.seq);
    let t = &mut ui.tour;
    let left = t.shown.is_some_and(|v| v.leaving);
    if left && t.seq.get(GONE) < 0.02 && !t.dropped {
        t.dropped = true;
        t.drop = true;
    }
    if left && !t.seq.moving() {
        t.done = g.leaving;
    }
    let shown = t.shown;
    let pending = shown != Some(want);
    let moving = t.seq.moving();
    if t.entering && shown.is_some() && !moving {
        t.entering = false;
    }
    let entering = t.entering;
    ui.motion.busy |= pending;
    let pop = ui.motion.toward(motion::key("tour-entry", 0), entering, ENTRY_POP, FADE_OUT, LINEAR);
    let rise = if ui.tour.rising {
        let r = ui.motion.toward(motion::key("tour-rise", 0), !intro_on, RISE, RISE, LINEAR);
        if r >= 1.0 || pending {
            ui.tour.rising = false;
        }
        Some(r)
    } else {
        None
    };
    let t = &mut ui.tour;
    t.content_on = !pending && !intro_on && (t.content_on || !moving);
    t.chrome_on = View::chrome(Some(want)) && View::chrome(shown) && (t.chrome_on || !moving);
    t.logo_on = View::logo(Some(want)) && View::logo(shown) && !intro_on && (t.logo_on || !moving || entering);
    let (content_on, chrome_on, logo_on) = (t.content_on, t.chrome_on, t.logo_on);
    let content = ui.motion.latch(motion::key("tour-content", 0), content_on, FADE_IN, FADE_OUT, LINEAR);
    let chrome = ui.motion.latch(motion::key("tour-chrome", 0), chrome_on, FADE_IN, FADE_OUT, LINEAR);
    let logo = ui.motion.latch(motion::key("tour-logo", 0), logo_on, FADE_IN, FADE_OUT, LINEAR);
    let t = &mut ui.tour;
    let seam_dir = if wide {
        if t.seq.goal(SIDE) < 0.5 { (1.0, 0.0) } else { (-1.0, 0.0) }
    } else {
        (0.0, 1.0)
    };
    let folding = shown.is_some_and(|v| v.collapsed != want.collapsed);
    if pending && content > 0.0 {
        t.drift = if folding { seam_dir } else { (0.0, -0.5) };
    }
    if pending && t.measure.is_none() && content <= 0.0 && (chrome_on || chrome <= 0.0) && (logo_on || logo <= 0.0) && (!entering || pop >= 1.0) {
        if shown.map(|v| v.step) == Some(want.step) {
            t.drift = if folding { seam_dir } else { (0.0, 1.0) };
            t.shown = Some(want);
        } else {
            t.measure = Some(want);
        }
    }
    let narrow_k = ui.motion.latch(motion::key("tour-narrow", 0), !wide, motion::MORPH_IN, motion::MORPH_OUT, motion::MORPH);
    ui.tour.narrow = !wide;
    let space = Space { w, h, s, split, narrow_k, lyric_left };
    let seq = &ui.tour.seq;
    let values: [f32; CHANNELS] = std::array::from_fn(|i| seq.get(i));
    let geo = geometry(&space, &values);
    let rest = ((seq.from(HERO) - seq.goal(HERO)).abs() > 1e-3 || entering).then(|| {
        let at: [f32; CHANNELS] = if seq.goal(HERO) > 0.5 { std::array::from_fn(|i| seq.from(i)) } else { seq.goals() };
        (geometry(&space, &at).frame, at[CARD])
    });
    let target = goals(want, seq.goals(), ui.tour.content_h);
    let want_w = geometry(&space, &target).frame.w - pad_of(narrow_k, target[CARD], s) * 2.0;
    let full = Rect::new(0.0, 0.0, w, h);
    let hush = if entering { 0.7 * motion::EASE_OUT.ease(pop) * values[FOLD] } else { 0.0 };
    let world = (1.0 - values[HERO]) * (1.0 - hush);
    let near = |dx: f32| dx.abs() < w * 0.5;
    let live = values[GONE] > 0.5 && world > 0.5;
    Some(Stage {
        panel: geo.panel,
        top: geo.top,
        narrow: !wide,
        lyrics_dx: geo.lyrics_dx,
        song_dx: geo.song_dx,
        lyrics_on: near(geo.lyrics_dx) && live,
        song_on: near(geo.song_dx) && live,
        header_k: geo.header_k,
        light: values[LIGHT],
        gone: values[GONE],
        world,
        entry: entering.then_some(pop),
        rise: rise.filter(|_| !pending),
        full,
        seam: w * split,
        frame: geo.frame,
        rest,
        want_w,
        narrow_k,
        fold: values[FOLD],
        card: values[CARD],
        hero: values[HERO],
        content,
        chrome,
        logo,
    })
}

fn pad_of(narrow_k: f32, card: f32, s: f32) -> f32 {
    let compact = narrow_k * (1.0 - card);
    (PAD - 12.0 * compact - 14.0 * (1.0 - narrow_k)) * s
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

fn hero_logo(pen: &mut Pen, app: &App, r: Rect) -> Rect {
    hero_layout(pen, app, r).0
}

fn greeting(app: &App) -> onboarding::Greeting {
    app.guide.as_ref().map_or(onboarding::Greeting::New, |g| g.greeting)
}

fn hero_layout(pen: &mut Pen, app: &App, r: Rect) -> (Rect, f32, f32, super::text::Shaped, super::text::Shaped) {
    let s = pen.scale;
    let col_w = (r.w - 80.0 * s).min(540.0 * s);
    let greeting = greeting(app);
    let title_shape = pen.shape(greeting.title(), 34.0, 700, Some(col_w), TextAlign::Center);
    let line_shape = pen.shape(greeting.line(), 16.0, 500, Some(col_w), TextAlign::Center);
    let logo = HERO_LOGO * s;
    let block = logo + 30.0 * s + title_shape.height + 12.0 * s + line_shape.height + 40.0 * s + BUTTON_H * s;
    let top = r.y + ((r.h - block) * 0.46).max(24.0 * s);
    (Rect::new(r.x + (r.w - logo) / 2.0, top, logo, logo), col_w, top, title_shape, line_shape)
}

fn stagger(p: f32, i: usize) -> f32 {
    motion::EASE_OUT.ease((p * 1.45 - i as f32 * 0.15).clamp(0.0, 1.0))
}

fn drifted(pen: &mut Pen, mark: (usize, usize), k: f32, drift: (f32, f32)) {
    let d = (1.0 - k) * DRIFT * pen.scale;
    pen.layer.slide(mark, (drift.0 * d, drift.1 * d));
}

#[allow(clippy::too_many_arguments)]
fn hero(ui: &mut Ui, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, p: f32, rise: Option<f32>, drift: (f32, f32)) {
    let s = pen.scale;
    let (logo_rect, col_w, top, title_shape, line_shape) = hero_layout(pen, app, r);
    let x = r.x + (r.w - col_w) / 2.0;
    let logo = logo_rect.w;
    let stagger = |p: f32, i: usize| match rise {
        Some(r) => risen(r, i + 1),
        None => stagger(p, i),
    };
    let mut y = top + logo + 30.0 * s;
    let k = stagger(p, 0);
    let mark = pen.layer.mark();
    pen.shaped(&title_shape, x, y, ink.t(0.97 * k));
    drifted(pen, mark, k, drift);
    y += title_shape.height + 12.0 * s;
    let k = stagger(p, 1);
    let mark = pen.layer.mark();
    pen.shaped(&line_shape, x, y, ink.t(0.72 * k));
    drifted(pen, mark, k, drift);
    y += line_shape.height + 40.0 * s;
    let label = "Continue";
    let bw = primary_width(pen, label);
    let again = greeting(app) == onboarding::Greeting::Again;
    let skip_label = "Skip tour";
    let sw = pen.measure(skip_label, 14.0, 600) + 40.0 * s;
    let gap = 12.0 * s;
    let row_w = if again { sw + gap + bw } else { bw };
    let start = r.x + (r.w - row_w) / 2.0;
    let b = Rect::new(start + row_w - bw, y, bw, BUTTON_H * s);
    let k = stagger(p, 2);
    let mark = pen.layer.mark();
    if again {
        let sb = Rect::new(start, y, sw, BUTTON_H * s);
        button(ui, pen, sb, skip_label, false, 90, ink, k);
        if k > 0.5 {
            ui.hits.push((sb, Hit::GuideSkip));
        }
    }
    button(ui, pen, b, label, true, 0, ink, k);
    drifted(pen, mark, k, drift);
    if k > 0.5 {
        ui.hits.push((b, Hit::GuideNext));
    }
    if !again {
        skip(ui, pen, r.x + 24.0 * s, r.y + 20.0 * s, ink, stagger(p, 3));
    }
}

fn progress(ui: &mut Ui, pen: &mut Pen, app: &App, r: Rect, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return };
    let steps: Vec<Step> = g.steps().iter().copied().filter(|st| *st != Step::Welcome).collect();
    let offset = g.steps().len() - steps.len();
    let n = steps.len().max(1);
    let gap = 6.0 * s;
    let seg_w = (r.w - gap * (n - 1) as f32) / n as f32;
    let current = g.index();
    for (i, st) in steps.iter().enumerate() {
        let index = i + offset;
        let x = r.x + i as f32 * (seg_w + gap);
        let zone = Rect::new(x, r.y, seg_w, r.h);
        let reachable = index <= g.seen && index != current;
        let hot = if reachable { ui.hover("tour-progress", i, zone) } else { 0.0 };
        let lit = ui.motion.latch(motion::key("tour-progress-lit", i), index <= current, motion::OPEN, motion::CLOSE, motion::EASE);
        let here = ui.motion.latch(motion::key("tour-progress-here", i), index == current, motion::OPEN, motion::CLOSE, motion::EASE);
        let bar = Rect::new(x, r.y + r.h / 2.0 - 2.5 * s, seg_w, 5.0 * s);
        pen.panel(bar, &ink.well(bar.h / 2.0, s).faded(alpha));
        if lit > 0.001 {
            let fill = Rect::new(bar.x, bar.y, bar.w * lit, bar.h);
            pen.panel(fill, &ink.gloss(rgba(ink.bright(), (0.55 + 0.35 * here + 0.1 * hot) * alpha), fill.h / 2.0, s));
        } else if hot > 0.0 {
            pen.panel(bar, &Panel::flat(ink.t(0.25 * hot * alpha), bar.h / 2.0));
        }
        if reachable && alpha > 0.5 {
            ui.hits.push((zone, Hit::GuideJump(index)));
        }
        ui.tip(zone, st.title());
    }
}

#[allow(clippy::too_many_arguments)]
fn footer(ui: &mut Ui, pen: &mut Pen, app: &App, step: Step, r: Rect, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return };
    let steps = g.steps();
    let at = steps.iter().position(|x| *x == step).unwrap_or(0);
    let label = match step {
        Step::Lyrminal => "Import and continue",
        _ if at + 1 >= steps.len() => "Start listening",
        _ => "Continue",
    };
    let bw = ui.motion.glide(motion::key("tour-next-w", 0), primary_width(pen, label), false);
    let y = r.bottom() - BUTTON_H * s;
    let next = Rect::new(r.right() - bw, y, bw, BUTTON_H * s);
    button(ui, pen, next, label, true, 0, ink, alpha);
    let live = alpha > 0.5;
    if live {
        ui.hits.push((next, Hit::GuideNext));
    }
    let back_k = ui.motion.toward(motion::key("tour-back", 0), at > 0, motion::OPEN * 2.0, motion::CLOSE * 2.0, motion::EASE_OUT);
    if back_k > 0.001 {
        let bl = "Back";
        let w = pen.measure(bl, 14.0, 600) + 40.0 * s;
        let back = Rect::new(next.x - 10.0 * s - w, y, w, BUTTON_H * s);
        button(ui, pen, back, bl, false, 1, ink, alpha * back_k);
        if live && back_k > 0.5 {
            ui.hits.push((back, Hit::GuideBack));
        }
    }
}

struct Choice<'a> {
    name: &'a str,
    line: &'a str,
    note: Option<&'a str>,
    on: bool,
    usable: bool,
}

fn card_choice(ui: &mut Ui, pen: &mut Pen, r: Rect, c: &Choice, id: usize, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let (name, line, on) = (c.name, c.line, c.on);
    let alpha = if c.usable { alpha } else { alpha * 0.55 };
    let hot = if c.usable { ui.hover("tour-choice", id, r) } else { 0.0 };
    let down = if c.usable { ui.press("tour-choice", id, r) } else { 0.0 };
    let lit = ui.motion.latch(motion::key("tour-choice-on", id), on, motion::FADE, motion::FADE, motion::EASE);
    let b = r.scale_about_center(1.0 - 0.015 * down);
    pen.panel(b, &ink.pane(16.0 * s, s, hot).faded(alpha));
    if lit > 0.001 {
        pen.panel(b, &Panel {
            border: 1.5 * s,
            stroke: ink.a(0.9 * lit * alpha),
            ..ink.tinted(16.0 * s, s, hot)
        }.faded(lit * alpha));
    }
    let pad = 16.0 * s;
    let dot = Rect::new(b.right() - pad - 18.0 * s, b.y + pad, 18.0 * s, 18.0 * s);
    pen.panel(dot, &ink.well(dot.h / 2.0, s).faded(alpha));
    if lit > 0.001 {
        let k = dot.inset(4.0 * s).scale_about_center(0.6 + 0.4 * lit);
        pen.panel(k, &ink.gloss(ink.a(lit * alpha), k.h / 2.0, s));
    }
    pen.fitted(name, b.x + pad, b.y + pad - 2.0 * s, b.w - pad * 3.0 - dot.w, 18.0, 700, ink.t(0.96 * alpha));
    let used = pen.paragraph(line, Rect::new(b.x + pad, b.y + pad + 30.0 * s, b.w - pad * 2.0, 0.0), 13.5, 500, ink.t(0.7 * alpha), TextAlign::Left);
    if let Some(note) = c.note {
        let y = b.y + pad + 30.0 * s + used + 8.0 * s;
        let w = pen.measure(note, 12.0, 600) + 18.0 * s;
        let chip = Rect::new(b.x + pad, y, w.min(b.w - pad * 2.0), 22.0 * s);
        pen.panel(chip, &ink.well(chip.h / 2.0, s).faded(alpha));
        pen.fitted_mid(note, chip.x + 9.0 * s, chip.y + chip.h / 2.0, chip.w - 18.0 * s, 12.0, 600, ink.t(0.85 * alpha));
    }
}

fn choice_height(pen: &mut Pen, items: &[Choice], w: f32) -> f32 {
    let s = pen.scale;
    let tallest = items
        .iter()
        .map(|c| pen.shape(c.line, 13.5, 500, Some(w - 32.0 * s), TextAlign::Left).height + if c.note.is_some() { 30.0 * s } else { 0.0 })
        .fold(0.0, f32::max);
    tallest + 62.0 * s
}

#[derive(Clone, Copy)]
struct Col {
    x: f32,
    y: f32,
    w: f32,
    alpha: f32,
}

fn choices(ui: &mut Ui, pen: &mut Pen, col: Col, items: &[Choice], hit: impl Fn(usize) -> Hit, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Col { x, y, w, alpha } = col;
    let gap = 12.0 * s;
    let n = items.len().max(1);
    let per_row = if w >= 210.0 * s * n as f32 { n } else { 1 };
    let cw = (w - gap * (per_row - 1) as f32) / per_row as f32;
    let ch = choice_height(pen, items, cw);
    for (j, c) in items.iter().enumerate() {
        let (cx, cy) = (j % per_row, j / per_row);
        let r = Rect::new(x + cx as f32 * (cw + gap), y + cy as f32 * (ch + gap), cw, ch);
        card_choice(ui, pen, r, c, 300 + j, ink, alpha);
        if alpha > 0.5 && c.usable {
            ui.hits.push((r, hit(j)));
        }
    }
    let rows = n.div_ceil(per_row) as f32;
    rows * ch + (rows - 1.0) * gap
}

fn footnote(pen: &mut Pen, text: &str, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    18.0 * s + pen.paragraph(text, Rect::new(col.x, col.y + 18.0 * s, col.w, 0.0), 13.0, 500, ink.t(0.5 * col.alpha), TextAlign::Left)
}

fn below(col: Col, used: f32) -> Col {
    Col { y: col.y + used, ..col }
}

fn style_step(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let Some(g) = app.guide.as_ref() else { return 0.0 };
    let rows = g.rows(app);
    let Some((row, it)) = rows.iter().enumerate().find_map(|(i, r)| match r {
        Row::Setting(it) if it.label == "Style" => Some((i, it)),
        _ => None,
    }) else {
        return 0.0;
    };
    let Kind::Choice { get, .. } = &it.kind else { return 0.0 };
    let current = get(&app.cfg);
    let items = [
        Choice {
            name: "Rise",
            line: "Each word lifts and glows as it's sung.",
            note: None,
            on: current == 0,
            usable: true,
        },
        Choice {
            name: "Flow",
            line: "A soft edge sweeps along the line, and the page ripples as it scrolls.",
            note: None,
            on: current == 1,
            usable: true,
        },
    ];
    let used = choices(ui, pen, col, &items, |j| Hit::GuideSet(row, Direct::Choose(j)), ink);
    used + footnote(pen, "You can switch any time from Settings.", below(col, used), ink)
}

struct Described<'a> {
    label: &'a str,
    title: &'a str,
    line: &'a str,
    note: Option<&'a str>,
    usable: bool,
}

fn described_row(ui: &mut Ui, pen: &mut Pen, app: &App, d: &Described, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Some((i, it)) = find_row(app, d.label) else { return 0.0 };
    let Col { x, y, w, alpha } = col;
    let a = if d.usable { alpha } else { alpha * 0.5 };
    let live = alpha > 0.5 && d.usable;
    let stacked = w < 560.0 * s;
    let text_w = if stacked { w } else { w * 0.5 };
    pen.label(d.title, x, y, 15.0, 700, ink.t(0.95 * a));
    let line_h = pen.paragraph(d.line, Rect::new(x, y + 24.0 * s, text_w, 0.0), 13.0, 500, ink.t(0.62 * a), TextAlign::Left);
    let mut text_h = 24.0 * s + line_h;
    if let Some(note) = d.note {
        let nw = pen.measure(note, 12.0, 600) + 18.0 * s;
        let chip = Rect::new(x, y + text_h + 8.0 * s, nw, 22.0 * s);
        pen.panel(chip, &ink.well(chip.h / 2.0, s).faded(alpha));
        pen.label_mid(note, chip.x + 9.0 * s, chip.y + chip.h / 2.0, 12.0, 600, ink.t(0.85 * alpha));
        text_h += 30.0 * s;
    }
    let ctl_y = if stacked { y + text_h + 12.0 * s } else { y };
    let ctl_h = 34.0 * s;
    let cy = if stacked { ctl_y + ctl_h / 2.0 } else { y + (text_h.max(ctl_h)) / 2.0 };
    let keep = ui.hits.len();
    match &it.kind {
        Kind::Toggle { get, .. } => {
            let on = get(&app.cfg);
            let r = Rect::new(if stacked { x } else { x + w - 44.0 * s }, cy - 13.0 * s, 44.0 * s, 26.0 * s);
            super::settings_view::switch(ui, pen, r, on, motion::key(d.label, 7), ink, a);
            ui.hits.push((r, Hit::GuideSet(i, Direct::Choose(if on { 0 } else { 1 }))));
        }
        Kind::Choice { options, get, .. } => {
            let shown: Vec<&str> = options
                .iter()
                .map(|o| match *o {
                    "Off" => "Never",
                    "On" => "Always",
                    other => other,
                })
                .collect();
            let widths: Vec<f32> = shown.iter().map(|o| pen.measure(o, 13.0, 600) + 26.0 * s).collect();
            let total: f32 = widths.iter().sum::<f32>() + 8.0 * s;
            let ctl = if stacked { Rect::new(x, ctl_y, total, ctl_h) } else { Rect::new(x + w - total, y, total, ctl_h) };
            super::settings_view::segmented(ui, pen, ctl, cy, &shown, &widths, total, get(&app.cfg), &|j| Hit::GuideSet(i, Direct::Choose(j)), d.label, ink, a);
        }
        _ => {}
    }
    if !live {
        ui.hits.truncate(keep);
    }
    if stacked { text_h + 12.0 * s + ctl_h } else { text_h.max(ctl_h) }
}

fn covers_step(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let note = match ui.covers {
        Availability::NoFfmpeg => Some("Needs ffmpeg"),
        Availability::Missing => Some("Not available right now"),
        Availability::Loading => Some("Getting the motion cover…"),
        Availability::Ready => None,
    };
    let usable = !matches!(ui.covers, Availability::NoFfmpeg | Availability::Missing);
    let narrow = ui.tour.narrow;
    let rows = [
        Described {
            label: "Animated covers",
            title: "Animated covers",
            line: "Play the album's motion artwork when it has one.",
            note,
            usable,
        },
        Described {
            label: "Immersive album cover",
            title: if narrow { "Immersive album cover" } else { "Fill the side" },
            line: if narrow {
                "The cover fills the top of the window and the song details rest on it. When it's off, the cover is a small header."
            } else {
                "The cover fills its side of the window and the song details rest on it."
            },
            note: None,
            usable: true,
        },
        Described {
            label: "Expand immersive cover",
            title: "Extended",
            line: if narrow {
                "While it's immersive, the cover reaches further down the window."
            } else {
                "While it fills the side, the cover gets half the window instead of 40%."
            },
            note: None,
            usable: true,
        },
    ];
    let mut y = col.y;
    for (n, d) in rows.iter().enumerate() {
        if n > 0 {
            pen.fill(Rect::new(col.x, y + 10.0 * s, col.w, s.max(1.0)), ink.t(0.08 * col.alpha), 0.0);
            y += 21.0 * s;
        }
        y += described_row(ui, pen, app, d, Col { y, ..col }, ink);
    }
    let used = y - col.y;
    let note = "\u{201c}Animated only\u{201d} applies to songs that have motion artwork. The rest keep the still cover.";
    used + footnote(pen, note, below(col, used), ink)
}

fn find_row(app: &App, label: &str) -> Option<(usize, Item)> {
    let rows = app.guide.as_ref()?.rows(app);
    rows.into_iter().enumerate().find_map(|(i, r)| match r {
        Row::Setting(it) if it.label == label => Some((i, it)),
        _ => None,
    })
}

const SETTING_H: f32 = 52.0;

fn setting_row(ui: &mut Ui, pen: &mut Pen, app: &App, label: &str, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Some((i, it)) = find_row(app, label) else { return 0.0 };
    let Col { x, y, w, alpha } = col;
    let h = SETTING_H * s;
    let cy = y + h / 2.0;
    let ctl = Rect::new(x + w * 0.38, y, w * 0.62, h);
    pen.fitted_mid(&it.label, x, cy, w * 0.36, 14.5, 600, ink.t(0.9 * alpha));
    let live = alpha > 0.5;
    let keep = ui.hits.len();
    match &it.kind {
        Kind::Number { .. } => {
            let track_w = (ctl.w - 74.0 * s - 12.0 * s).max(60.0 * s);
            let track = Rect::new(ctl.x + 10.0 * s, cy - 2.0 * s, track_w, 4.0 * s);
            super::settings_view::slider(ui, pen, &app.cfg, &it, i, track, false, ink, alpha, Hit::GuideSlider(i, track));
        }
        Kind::Toggle { get, .. } => {
            let on = get(&app.cfg);
            let r = Rect::new(ctl.right() - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
            super::settings_view::switch(ui, pen, r, on, motion::key(&it.label, 7), ink, alpha);
            ui.hits.push((r, Hit::GuideSet(i, Direct::Choose(if on { 0 } else { 1 }))));
        }
        Kind::Choice { options, get, .. } => {
            let widths: Vec<f32> = options.iter().map(|o| pen.measure(o, 13.0, 600) + 26.0 * s).collect();
            let total: f32 = widths.iter().sum::<f32>() + 8.0 * s;
            super::settings_view::segmented(ui, pen, ctl, cy, options, &widths, total, get(&app.cfg), &|j| Hit::GuideSet(i, Direct::Choose(j)), &it.label, ink, alpha);
        }
        Kind::Text { get, .. } => {
            let current = get(&app.cfg);
            let mut names = fonts(pen);
            if !current.is_empty() && !names.contains(&current) {
                names.push(current.clone());
            }
            let mut shown: Vec<String> = vec!["Default".into()];
            shown.extend(names.iter().cloned());
            let mut widths: Vec<f32> = shown.iter().map(|o| pen.measure(o, 13.0, 600) + 26.0 * s).collect();
            while widths.iter().sum::<f32>() + 8.0 * s > ctl.w && shown.len() > 2 {
                let drop = shown.iter().rposition(|n| *n != current && n != "Default").unwrap_or(shown.len() - 1);
                shown.remove(drop);
                widths.remove(drop);
            }
            let total: f32 = widths.iter().sum::<f32>() + 8.0 * s;
            let cur = shown.iter().position(|n| *n == current).unwrap_or(0);
            let labels: Vec<&str> = shown.iter().map(String::as_str).collect();
            let picks: Vec<String> = shown.iter().map(|n| if n == "Default" { String::new() } else { n.clone() }).collect();
            super::settings_view::segmented(ui, pen, ctl, cy, &labels, &widths, total, cur, &|j| Hit::GuideFont(picks[j].clone()), &it.label, ink, alpha);
        }
        _ => {}
    }
    if !live {
        ui.hits.truncate(keep);
    }
    h
}

fn settings_group(ui: &mut Ui, pen: &mut Pen, app: &App, labels: &[&str], col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let pad = 16.0 * s;
    let present: Vec<&str> = labels.iter().copied().filter(|l| find_row(app, l).is_some()).collect();
    if present.is_empty() {
        return 0.0;
    }
    let total = present.len() as f32 * SETTING_H * s + 8.0 * s;
    pen.panel(Rect::new(col.x, col.y, col.w, total), &ink.pane(16.0 * s, s, 0.0).faded(col.alpha));
    let inner = Col { x: col.x + pad, w: col.w - pad * 2.0, ..col };
    let mut y = col.y + 4.0 * s;
    for (n, label) in present.iter().enumerate() {
        if n > 0 {
            pen.fill(Rect::new(inner.x, y, inner.w, s.max(1.0)), ink.t(0.07 * col.alpha), 0.0);
        }
        y += setting_row(ui, pen, app, label, Col { y, ..inner }, ink);
    }
    total
}

fn scenery_step(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Some((row, it)) = find_row(app, "Background") else { return 0.0 };
    let Kind::Choice { get, .. } = &it.kind else { return 0.0 };
    let current = get(&app.cfg);
    let lines = [
        ("Drift", "The colours float slowly behind everything."),
        ("Still", "A calm gradient of the same colours."),
        ("Solid", "One colour taken from the cover."),
    ];
    let items: Vec<Choice> = lines
        .iter()
        .enumerate()
        .map(|(j, (name, line))| Choice {
            name,
            line,
            note: None,
            on: current == j,
            usable: true,
        })
        .collect();
    let used = choices(ui, pen, col, &items, |j| Hit::GuideSet(row, Direct::Choose(j)), ink);
    let y = used + 18.0 * s;
    y + settings_group(ui, pen, app, &["Motion", "Vibrance", "Dim"], below(col, y), ink)
}

const SANS: [&str; 12] = ["Manrope", "Outfit", "Figtree", "Geist", "Plus Jakarta Sans", "Lexend", "Montserrat", "Nunito", "Rubik", "Work Sans", "Raleway", "Inter"];
const SERIF: [&str; 10] = [
    "Fraunces",
    "Playfair Display",
    "DM Serif Display",
    "Noto Serif Display",
    "Cormorant Garamond",
    "Lora",
    "EB Garamond",
    "Libre Baskerville",
    "Source Serif 4",
    "Merriweather",
];

fn fonts(pen: &mut Pen) -> Vec<String> {
    let installed: std::collections::HashSet<String> = pen.text.system.db().faces().flat_map(|f| f.families.iter().map(|(n, _)| n.clone())).collect();
    let default = pen.text.system.db().family_name(&cosmic_text::fontdb::Family::SansSerif).to_string();
    let mut out = vec!["Poppins".to_string()];
    for group in [&SANS[..], &SERIF[..]] {
        if let Some(f) = group.iter().find(|f| installed.contains(**f) && **f != default) {
            out.push(f.to_string());
        }
    }
    out
}

fn lyrics_step(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let used = settings_group(ui, pen, app, &["Lyrics size", "Lyrics font", "Alignment", "Glow", "Depth of field"], col, ink);
    used + footnote(pen, "Everything else, from line spacing to translations, lives in Settings.", below(col, used), ink)
}

fn section(pen: &mut Pen, title: &str, line: &str, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let mut y = col.y;
    pen.label(title, col.x, y, 15.5, 700, ink.t(0.95 * col.alpha));
    y += 24.0 * s;
    y += pen.paragraph(line, Rect::new(col.x, y, col.w, 0.0), 13.0, 500, ink.t(0.62 * col.alpha), TextAlign::Left);
    y - col.y + 10.0 * s
}

fn radio_dot(pen: &mut Pen, cx: f32, cy: f32, on: f32, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let dot = Rect::new(cx - 9.0 * s, cy - 9.0 * s, 18.0 * s, 18.0 * s);
    pen.panel(dot, &ink.well(dot.h / 2.0, s).faded(alpha));
    if on > 0.001 {
        let k = dot.inset(4.0 * s).scale_about_center(0.6 + 0.4 * on);
        pen.panel(k, &ink.gloss(ink.a(on * alpha), k.h / 2.0, s));
    }
}

fn list_row(ui: &mut Ui, pen: &mut Pen, r: Rect, id: usize, ink: &Ink, alpha: f32) -> f32 {
    let s = pen.scale;
    let hot = ui.hover("tour-row", id, r);
    if hot > 0.001 {
        pen.panel(r, &ink.pane(12.0 * s, s, hot).faded(hot * alpha));
    }
    hot
}

fn players(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return 0.0 };
    let rows = g.rows(app);
    let mut y = col.y + section(pen, "Players", "Rhylo shows lyrics for one music player at a time.", col, ink);
    let held = app.demo.as_ref().and_then(|d| d.held.as_ref()).map(|h| h.player.bus.clone());
    let row_h = 48.0 * s;
    let live = col.alpha > 0.5;
    for (i, row) in rows.iter().enumerate() {
        let (name, detail, on) = match row {
            onboarding::Row::Auto => ("Whatever is playing".to_string(), "Any player".to_string(), app.cfg.player.mode == PlayerMode::Auto),
            onboarding::Row::Player(p) => {
                let Some(info) = app.players.get(*p) else { continue };
                let status = match info.status {
                    crate::player::Status::Playing => "Playing",
                    crate::player::Status::Paused => "Paused",
                    crate::player::Status::Stopped => "Stopped",
                };
                let following = held.as_deref() == Some(info.bus.as_str());
                let detail = if following { format!("{status} · following now") } else { status.to_string() };
                (format!("Only {}", info.display_name()), detail, app.cfg.player.mode == PlayerMode::Fixed && info.matches(&app.cfg.player.target))
            }
            _ => continue,
        };
        let r = Rect::new(col.x - 8.0 * s, y, col.w + 16.0 * s, row_h);
        list_row(ui, pen, r, i, ink, col.alpha);
        let lit = ui.motion.latch(motion::key("tour-player-on", i), on, motion::FADE, motion::FADE, motion::EASE);
        radio_dot(pen, col.x + 9.0 * s, y + row_h / 2.0, lit, ink, col.alpha);
        pen.fitted_mid(&name, col.x + 30.0 * s, y + row_h / 2.0, col.w * 0.6, 14.5, 600, ink.t(0.92 * col.alpha));
        let detail = pen.fit(&detail, 12.5, 500, col.w * 0.38);
        pen.label_mid_right(&detail, col.x + col.w, y + row_h / 2.0, 12.5, 500, ink.t(0.55 * col.alpha));
        if live {
            ui.hits.push((r, Hit::Guide(crate::ui::draw::Target::Row(i))));
        }
        y += row_h;
    }
    if app.players.is_empty() {
        y += 6.0 * s;
        y += pen.paragraph("No players found yet. Open your music app and it shows up here.", Rect::new(col.x, y, col.w, 0.0), 13.0, 500, ink.t(0.55 * col.alpha), TextAlign::Left);
    }
    y - col.y
}

fn providers(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return 0.0 };
    let rows = g.rows(app);
    let cfg = &app.cfg;
    let mut y = col.y + section(pen, "Lyrics providers", "Lyrics come from the first one in this list that has them.", col, ink);
    let ids = ordered_ids(cfg);
    let count = ids.len();
    let row_h = 48.0 * s;
    let live = col.alpha > 0.5;
    let a = col.alpha;
    for (i, row) in rows.iter().enumerate() {
        let onboarding::Row::Provider(id) = row else { continue };
        let pos = ids.iter().position(|p| p == id).map(|p| p + 1).unwrap_or(0);
        let cy = y + row_h / 2.0;
        let r = Rect::new(col.x - 8.0 * s, y, col.w + 16.0 * s, row_h);
        list_row(ui, pen, r, 100 + i, ink, a);
        let badge = format!("#{pos}");
        let bw = pen.measure(&badge, 12.0, 700) + 16.0 * s;
        let b = Rect::new(col.x, cy - 11.0 * s, bw, 22.0 * s);
        pen.panel(b, &ink.button(11.0 * s, s, 0.0, 0.0).faded(a));
        pen.label_mid_center(&badge, b.x + b.w / 2.0, cy, 12.0, 700, ink.t(0.75 * a));
        pen.fitted_mid(provider_name(id), b.right() + 12.0 * s, cy, col.w * 0.5, 14.5, 600, ink.t(0.92 * a));
        let on = cfg.providers.is_enabled(id);
        let sw = Rect::new(col.x + col.w - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
        super::settings_view::switch(ui, pen, sw, on, motion::key(id, 17), ink, a);
        if live {
            ui.hits.push((sw, Hit::GuideKey(i, crossterm::event::KeyCode::Char(' '))));
        }
        let mut x = sw.x - 10.0 * s;
        for (j, (icon, code, usable)) in [(Icon::CHEVRON_DOWN, 'J', pos < count), (Icon::CHEVRON_UP, 'K', pos > 1)].into_iter().enumerate() {
            let bt = Rect::new(x - 28.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s);
            x = bt.x - 2.0 * s;
            let hot = ui.hover("tour-reorder", i * 2 + j, bt);
            let down = ui.press("tour-reorder", i * 2 + j, bt);
            if usable && hot > 0.0 {
                pen.panel(bt.scale_about_center(1.0 - 0.08 * down), &ink.button(bt.w / 2.0, s, 1.0, down).faded(hot * a));
            }
            pen.icon(icon, bt.x + bt.w / 2.0, cy, 16.0, ink.t(if usable { 0.45 + 0.5 * hot } else { 0.15 } * a));
            if usable && live {
                ui.hits.push((bt, Hit::GuideKey(i, crossterm::event::KeyCode::Char(code))));
                ui.tip(bt, if code == 'K' { "Move up" } else { "Move down" });
            }
        }
        y += row_h;
    }
    y - col.y
}

fn own_syncs(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return 0.0 };
    let rows = g.rows(app);
    let a = col.alpha;
    let live = a > 0.5;
    let mut y = col.y;
    for (i, row) in rows.iter().enumerate() {
        match row {
            onboarding::Row::OwnSyncs => {
                let on = g.stores_syncs == Some(true);
                let row_h = 52.0 * s;
                let cy = y + row_h / 2.0;
                pen.fitted_mid(&onboarding::row_label(row, g.step, app), col.x, cy, col.w - 60.0 * s, 15.5, 700, ink.t(0.95 * a));
                let sw = Rect::new(col.x + col.w - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
                super::settings_view::switch(ui, pen, sw, on, motion::key("own-syncs", 7), ink, a);
                if live {
                    ui.hits.push((sw, Hit::Guide(crate::ui::draw::Target::Row(i))));
                }
                y += row_h;
                y += pen.paragraph("LRC, TTML or SRT files in a folder of your own.", Rect::new(col.x, y, col.w - 60.0 * s, 0.0), 13.0, 500, ink.t(0.62 * a), TextAlign::Left) + 10.0 * s;
            }
            onboarding::Row::Setting(it) if row.is_folder() => {
                let Kind::Text { get, placeholder, .. } = &it.kind else { continue };
                let edit = g.editing.as_ref().filter(|_| g.selected == i);
                let value = get(&app.cfg);
                let r = Rect::new(col.x, y, col.w, 38.0 * s);
                if edit.is_none() && live {
                    ui.hits.push((r, Hit::GuideKey(i, crossterm::event::KeyCode::Enter)));
                }
                super::field::draw(ui, pen, super::field::Field {
                    rect: r,
                    text: &value,
                    placeholder,
                    edit,
                    secret: false,
                    id: motion::key("tour-folder", 13),
                    alpha: a,
                    icon: None,
                    save: Some(Hit::GuideSave),
                    clear: None,
                }, ink);
                y += r.h + 8.0 * s;
            }
            _ => {}
        }
    }
    y - col.y
}

fn music_step(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let gap = 26.0 * s;
    let used = if col.w >= 760.0 * s {
        let half = (col.w - 40.0 * s) / 2.0;
        let left = Col { w: half, ..col };
        let right = Col { x: col.x + half + 40.0 * s, w: half, ..col };
        let mut l = players(ui, pen, app, left, ink) + gap;
        l += own_syncs(ui, pen, app, below(left, l), ink);
        let r = providers(ui, pen, app, right, ink);
        l.max(r)
    } else {
        let mut used = players(ui, pen, app, col, ink) + gap;
        used += providers(ui, pen, app, below(col, used), ink) + gap;
        used + own_syncs(ui, pen, app, below(col, used), ink)
    };
    used + footnote(pen, "You can change all of this later in Settings.", below(col, used), ink)
}

fn summary(app: &App) -> Vec<(&'static str, String)> {
    let cfg = &app.cfg;
    let pick = |label: &str| find_any(app, label).map(|it| crate::ui::settings::value_text(cfg, &it.kind)).unwrap_or_default();
    let d = &cfg.desktop;
    let mut cover = if d.animated_covers.enabled { "Animated" } else { "Still" }.to_string();
    if d.immersive_cover != crate::config::ImmersiveCover::Off {
        cover.push_str(" · fills the side");
    }
    if d.expand_immersive_cover != crate::config::ImmersiveCover::Off {
        cover.push_str(" · extended");
    }
    let font = if cfg.desktop.font_family.trim().is_empty() { "Default font".to_string() } else { cfg.desktop.font_family.clone() };
    let player = match cfg.player.mode {
        PlayerMode::Auto => "Whatever is playing".to_string(),
        PlayerMode::Fixed => format!("Only {}", cfg.player.target),
    };
    let ids = ordered_ids(cfg);
    let on: Vec<&String> = ids.iter().filter(|id| cfg.providers.is_enabled(id)).collect();
    let providers = match on.first() {
        Some(first) => format!("{} on, {} first", on.len(), provider_name(first)),
        None => "All off".to_string(),
    };
    let own = cfg.providers.local_library.default_dir.trim();
    let mut rows = vec![
        ("Style", pick("Style")),
        ("Cover", cover),
        ("Background", pick("Background")),
        ("Lyrics", format!("{} · {font} · {}", pick("Lyrics size"), pick("Alignment"))),
        ("Player", player),
        ("Providers", providers),
    ];
    if !own.is_empty() {
        rows.push(("Your syncs", own.to_string()));
    }
    rows
}

fn find_any(app: &App, label: &str) -> Option<Item> {
    crate::ui::settings::sections(&app.cfg, true).into_iter().flat_map(|s| s.items).find(|i| i.label == label)
}

fn done_step(pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let a = col.alpha;
    let row_h = 40.0 * s;
    let rows = summary(app);
    let total = rows.len() as f32 * row_h + 8.0 * s;
    pen.panel(Rect::new(col.x, col.y, col.w, total), &ink.pane(16.0 * s, s, 0.0).faded(a));
    let pad = 16.0 * s;
    let mut y = col.y + 4.0 * s;
    for (n, (label, value)) in rows.iter().enumerate() {
        if n > 0 {
            pen.fill(Rect::new(col.x + pad, y, col.w - pad * 2.0, s.max(1.0)), ink.t(0.07 * a), 0.0);
        }
        let cy = y + row_h / 2.0;
        pen.label_mid(label, col.x + pad, cy, 14.0, 600, ink.t(0.62 * a));
        let shown = pen.fit(value, 14.0, 600, col.w * 0.62);
        pen.label_mid_right(&shown, col.x + col.w - pad, cy, 14.0, 600, ink.t(0.95 * a));
        y += row_h;
    }
    total + footnote(pen, "Everything here and much more lives in Settings.", below(col, total), ink)
}

fn lyrminal_step(ui: &mut Ui, pen: &mut Pen, app: &App, col: Col, ink: &Ink) -> f32 {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return 0.0 };
    let rows = g.rows(app);
    let a = col.alpha;
    let live = a > 0.5;
    let row_h = 52.0 * s;
    let parts: Vec<(usize, onboarding::Part)> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| match r {
            onboarding::Row::Import(p) => Some((i, *p)),
            _ => None,
        })
        .collect();
    let total = parts.len() as f32 * row_h + 8.0 * s;
    let mut used = 0.0;
    if !parts.is_empty() {
        pen.panel(Rect::new(col.x, col.y, col.w, total), &ink.pane(16.0 * s, s, 0.0).faded(a));
        let pad = 16.0 * s;
        let mut y = col.y + 4.0 * s;
        for (n, (i, p)) in parts.iter().enumerate() {
            if n > 0 {
                pen.fill(Rect::new(col.x + pad, y, col.w - pad * 2.0, s.max(1.0)), ink.t(0.07 * a), 0.0);
            }
            let cy = y + row_h / 2.0;
            let label = onboarding::row_label(&rows[*i], g.step, app);
            pen.fitted_mid(&label, col.x + pad, cy, col.w - pad * 2.0 - 60.0 * s, 14.5, 600, ink.t(0.9 * a));
            let sw = Rect::new(col.x + col.w - pad - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
            super::settings_view::switch(ui, pen, sw, p.get(&g.import), motion::key("lyrminal-part", *i), ink, a);
            if live {
                ui.hits.push((sw, Hit::Guide(crate::ui::draw::Target::Row(*i))));
            }
            y += row_h;
        }
        used = total;
    }
    if let Some(i) = rows.iter().position(|r| matches!(r, onboarding::Row::Fresh)) {
        let label = onboarding::row_label(&rows[i], g.step, app);
        let b = Rect::new(col.x, col.y + used + 18.0 * s, pen.measure(&label, 14.0, 600) + 40.0 * s, BUTTON_H * s);
        button(ui, pen, b, &label, false, 92, ink, a);
        if live {
            ui.hits.push((b, Hit::Guide(crate::ui::draw::Target::Row(i))));
        }
        used += 18.0 * s + b.h;
    }
    used + footnote(pen, "Lyrminal's own files stay where they are either way.", below(col, used), ink)
}

pub fn card_width(step: Step) -> f32 {
    match step {
        Step::Music => 980.0,
        _ => 620.0,
    }
}

fn step_body(ui: &mut Ui, pen: &mut Pen, app: &App, step: Step, col: Col, ink: &Ink) -> f32 {
    match step {
        Step::Style => style_step(ui, pen, app, col, ink),
        Step::Covers => covers_step(ui, pen, app, col, ink),
        Step::Scenery => scenery_step(ui, pen, app, col, ink),
        Step::Lyrics => lyrics_step(ui, pen, app, col, ink),
        Step::Music => music_step(ui, pen, app, col, ink),
        Step::Done => done_step(pen, app, col, ink),
        Step::Lyrminal => lyrminal_step(ui, pen, app, col, ink),
        _ => 0.0,
    }
}

#[allow(clippy::too_many_arguments)]
fn column(ui: &mut Ui, pen: &mut Pen, app: &App, step: Step, (x, y, w): (f32, f32, f32), ks: [f32; 3], drift: (f32, f32), ink: &Ink, side: bool) -> f32 {
    let s = pen.scale;
    let start = y;
    let mut y = y;
    let mark = pen.layer.mark();
    y += pen.paragraph(step.title(), Rect::new(x, y, w, 0.0), 26.0, 700, ink.t(0.97 * ks[0]), TextAlign::Left) + 8.0 * s;
    drifted(pen, mark, ks[0], drift);
    let intro = onboarding::intro(step, app, side);
    let mark = pen.layer.mark();
    y += pen.paragraph(&intro, Rect::new(x, y, w, 0.0), 15.0, 500, ink.t(0.72 * ks[1]), TextAlign::Left) + 22.0 * s;
    drifted(pen, mark, ks[1], drift);
    let mark = pen.layer.mark();
    y += step_body(ui, pen, app, step, Col { x, y, w, alpha: ks[2] }, ink);
    drifted(pen, mark, ks[2], drift);
    y - start + 8.0 * s
}

fn panel(ui: &mut Ui, pen: &mut Pen, app: &App, st: &Stage, ink: &Ink, hero_spot: Rect) {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return };
    let step = ui.tour.shown.map_or(g.step, |v| v.step);
    let drift = ui.tour.drift;
    let compact_of = |card: f32| st.narrow_k * (1.0 - card);
    let compact = compact_of(st.card);
    let pad = pad_of(st.narrow_k, st.card, s);
    let lay = st.frame;
    let content = lay.inset(pad);
    let strip = st.panel;
    let base_clip = Rect::new(strip.x, 0.0, strip.w, st.full.h);
    let small_of = |c: f32| 28.0 * s * c + PANEL_LOGO * s * (1.0 - c);
    let logo_at = |frame: Rect, card: f32| {
        let c = compact_of(card);
        let inner = frame.inset(pad_of(st.narrow_k, card, s));
        let small = small_of(c);
        let top = inner.y + BAR_H * s * (1.0 - c);
        Rect::new(inner.x, top + (inner.y + 9.0 * s - small / 2.0 - top) * c, small, small)
    };
    let panel_logo = match st.rest {
        Some((frame, card)) => logo_at(frame, card),
        None => logo_at(lay, st.card),
    };
    let (logo, logo_k, shine) = match st.entry {
        Some(pop) => {
            let k = motion::EASE_OUT.ease(pop);
            let at = panel_logo.lerp(&hero_spot, st.fold).scale_about_center(0.72 + 0.28 * k);
            (at, k.max(motion::EASE_OUT.ease(st.logo)), st.fold * k)
        }
        None => {
            let k = st.rise.map_or(motion::EASE_OUT.ease(st.logo), |r| risen(r, 0));
            (panel_logo.lerp(&hero_spot, st.hero), k, st.hero * k)
        }
    };
    if logo_k * st.gone > 0.001 {
        let mark = pen.layer.mark();
        glow(pen, logo.x + logo.w / 2.0, logo.y + logo.h / 2.0, logo.w * 0.95, shine * st.gone);
        ui.logo(pen, logo, logo_k * st.gone);
        drifted(pen, mark, logo_k, drift);
    }

    let small = small_of(compact);
    let skip_label = "Skip tour";
    let sw = pen.measure(skip_label, 13.0, 600) + 28.0 * s;
    let last = g.steps().last() == Some(&step);
    let skip_k = ui.motion.toward(motion::key("tour-skip", 0), !last, motion::OPEN * 2.0, motion::CLOSE * 2.0, motion::EASE_OUT);
    let fold_k = ui.motion.toward(motion::key("tour-fold-shown", 0), demo_step(step), motion::OPEN * 2.0, motion::CLOSE * 2.0, motion::EASE_OUT);
    let buttons_w = sw * skip_k + 40.0 * s * fold_k;
    let bar_y = content.y;
    let bar_x = content.x + compact * (small + 12.0 * s);
    let bar_w = (content.right() - bar_x - compact * (buttons_w + 14.0 * s)).max(40.0 * s);
    let top = content.y + BAR_H * s * (1.0 - compact);
    let row_y = top + (PANEL_LOGO * s - 32.0 * s) / 2.0;
    let compact_y = bar_y + 9.0 * s - 16.0 * s;
    let button_y = row_y + (compact_y - row_y) * compact;
    let logo_row = (PANEL_LOGO + 18.0) * s * (1.0 - compact) + (BAR_H + 6.0) * s * compact;
    let foot_h = BUTTON_H * s;
    let view_top = top + logo_row;
    let view = Rect::new(lay.x, view_top, lay.w, content.bottom() - foot_h - 16.0 * s - view_top);

    let chrome_k = motion::EASE_OUT.ease(st.chrome);
    let chrome = chrome_k * st.gone;
    pen.clip = base_clip.clip();
    if chrome > 0.001 {
        let mark = pen.layer.mark();
        progress(ui, pen, app, Rect::new(bar_x, bar_y, bar_w, 18.0 * s), ink, chrome);
        if skip_k > 0.001 {
            let sb = Rect::new(content.right() - sw, button_y, sw, 32.0 * s);
            button(ui, pen, sb, skip_label, false, 91, ink, skip_k * chrome);
            if skip_k * chrome > 0.5 {
                ui.hits.push((sb, Hit::GuideSkip));
            }
        }
        if fold_k > 0.001 {
            let a = fold_k * chrome;
            let fb = Rect::new(content.right() - sw * skip_k - 8.0 * s - 32.0 * s, button_y, 32.0 * s, 32.0 * s);
            let hot = ui.hover("tour-fold", 0, fb);
            let down = ui.press("tour-fold", 0, fb);
            pen.panel(fb.scale_about_center(1.0 - 0.06 * down), &ink.button(fb.h / 2.0, s, hot, down).faded(a));
            let icon = if compact > 0.5 { Icon::CHEVRON_DOWN } else { Icon::COLLAPSE };
            pen.icon(icon, fb.x + fb.w / 2.0, fb.y + fb.h / 2.0, 16.0, ink.t((0.7 + 0.3 * hot) * a));
            if a > 0.5 {
                ui.hits.push((fb, Hit::GuideFold(true)));
                ui.tip(fb, "Hide the tour for a moment");
            }
        }
        footer(ui, pen, app, step, Rect::new(content.x, view.bottom() + 16.0 * s, content.w, foot_h), ink, chrome);
        drifted(pen, mark, chrome_k, drift);
    }

    let p = st.content;
    if p > 0.0 && step != Step::Welcome {
        let clip = view.intersect(&base_clip).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        if step == g.step {
            let key = motion::key("tour-scroll", step as usize);
            let off = ui.scroll.offset(key, view);
            let keep = ui.hits.len();
            pen.clip = clip.clip();
            pen.edge = ui.scroll.edges(key, 24.0 * s);
            let whole = pen.layer.mark();
            let ks = [stagger(p, 0) * st.gone, stagger(p, 1) * st.gone, stagger(p, 2) * st.gone];
            let total = column(ui, pen, app, step, (content.x, view.y - off, content.w), ks, drift, ink, !st.narrow);
            pen.edge = [0.0; 2];
            ui.scroll.extent(key, view.h, total);
            ui.clip_hits(keep, clip);
            ui.tour.ghost = Some(pen.layer.since(whole));
            if p >= 1.0 && (total / s - ui.tour.content_h).abs() > 2.0 {
                ui.tour.content_h = total / s;
            }
        } else if let Some(ghost) = ui.tour.ghost.as_ref() {
            let mark = pen.layer.mark();
            pen.layer.replay(ghost);
            let k = motion::EASE.ease(p);
            pen.layer.fade(mark, k);
            drifted(pen, mark, k, drift);
        }
    }
    pen.clip = super::paint::NO_CLIP;
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, st: &Stage, ink: &Ink) -> bool {
    if app.guide.is_none() {
        return false;
    }
    let s = pen.scale;
    if let Some(v) = ui.tour.measure.take() {
        let marks = ui.marks();
        let mark = pen.layer.mark();
        let total = column(ui, pen, app, v.step, (0.0, 0.0, st.want_w), [0.0; 3], (0.0, 0.0), ink, !st.narrow);
        pen.layer.rewind(mark);
        ui.rewind(marks);
        ui.tour.content_h = total / s;
        ui.tour.drift = (0.0, 1.0);
        ui.tour.shown = Some(v);
        ui.tour.ghost = None;
        ui.motion.busy = true;
    }
    let r = st.panel;
    let present = (1.0 - st.fold) * st.gone;
    if present > 0.5 && r.w > 1.0 {
        ui.hits.push((r, Hit::GuideArea));
        ui.guide_rect = Some(r);
    }
    let hero_spot = hero_logo(pen, app, st.full);
    if ui.tour.shown.is_some_and(|v| v.step == Step::Welcome) && (st.content > 0.0 || st.rise.is_some()) {
        let p = st.content * st.gone;
        hero(ui, pen, app, st.full, ink, p, st.rise, ui.tour.drift);
    }
    panel(ui, pen, app, st, ink, hero_spot);
    pill(ui, pen, app, st, ink);
    ui.motion.busy
}

fn pill(ui: &mut Ui, pen: &mut Pen, app: &App, st: &Stage, ink: &Ink) {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return };
    let folded = g.collapsed && demo_step(g.step) && g.leaving.is_none() && ui.tour.shown.is_some_and(|v| v.collapsed);
    let k = ui.motion.toward(motion::key("tour-pill-shown", 0), folded && st.fold > 0.97, motion::OPEN * 2.2, motion::CLOSE, motion::EASE_OUT);
    if k <= 0.001 {
        return;
    }
    let label = "Continue tour";
    let pw = pen.measure(label, 13.5, 650) + 50.0 * s;
    let ph = 38.0 * s;
    let (w, h) = (st.full.w, st.full.h);
    let margin = MARGIN * s;
    let n = st.narrow_k;
    let wide_spot = (st.seam - pw / 2.0, margin + 6.0 * s);
    let narrow_spot = ((w - pw) / 2.0, h - margin - ph - 64.0 * s);
    let x = wide_spot.0 + (narrow_spot.0 - wide_spot.0) * n;
    let y = wide_spot.1 + (narrow_spot.1 - wide_spot.1) * n;
    let r = Rect::new(x, y, pw, ph);
    let hot = ui.hover("tour-pill", 0, r);
    let down = ui.press("tour-pill", 0, r);
    let mark = pen.layer.mark();
    pen.panel(r.scale_about_center(1.0 - 0.03 * down), &Panel {
        shadow: 16.0 * s,
        shadow_alpha: 0.3,
        ..ink.control(ph / 2.0, s, hot, down)
    });
    pen.icon(Icon::EXPAND, r.x + 21.0 * s, r.y + ph / 2.0, 15.0, ink.t(0.9));
    pen.label_mid(label, r.x + 36.0 * s, r.y + ph / 2.0, 13.5, 650, ink.t(0.95));
    pen.layer.fade(mark, k);
    pen.layer.transform(mark, (r.x + r.w / 2.0, r.y + r.h / 2.0), 0.92 + 0.08 * k, (0.0, 0.0));
    if folded && k > 0.3 {
        ui.hits.push((r, Hit::GuideFold(false)));
    }
}
