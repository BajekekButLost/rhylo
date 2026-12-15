use crossterm::event::KeyCode;

use super::icons::Icon;
use super::motion::{self, EASE_OUT};
use super::paint::{NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color};
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, LyricsState};
use crate::config::{PlayerMode, Preset};
use crate::migrate::Parts;
use crate::providers::{ordered_ids, provider_name};
use crate::ui::draw::Target;
use crate::ui::onboarding::{self, Row, Step, Tone};
use crate::ui::settings::{self, Kind};

const ROW_H: f32 = 52.0;
const TALL_ROW_H: f32 = 62.0;
const BUTTON_H: f32 = 42.0;
const EDIT_HINT: &str = "Type or paste, then press Enter or click the check mark to save.";

struct Nav {
    primary: Option<usize>,
    secondary: Option<usize>,
    skip: Option<usize>,
}

impl Nav {
    fn of(rows: &[Row]) -> Self {
        Self {
            primary: rows.iter().position(|r| matches!(r, Row::Next | Row::ImportNow)),
            secondary: rows.iter().position(|r| matches!(r, Row::Back | Row::Fresh)),
            skip: rows.iter().position(|r| matches!(r, Row::Skip)),
        }
    }
}

fn is_nav(row: &Row) -> bool {
    matches!(row, Row::Next | Row::ImportNow | Row::Back | Row::Fresh | Row::Skip)
}

enum Ctl {
    Radio(bool),
    Switch(bool),
    Stepper(String),
    Field { text: String, placeholder: String, secret: bool, editing: bool },
    Provider { on: bool, pos: usize, count: usize },
}

struct Opt {
    label: String,
    sub: Option<String>,
    tag: Option<&'static str>,
    desc: Option<String>,
    ctl: Ctl,
}

struct Ctx<'a> {
    step: Step,
    editing: Option<&'a crate::ui::textedit::TextEdit>,
    stores: Option<bool>,
    import: Parts,
}

fn option(app: &App, row: &Row, cx: &Ctx, selected: bool) -> Opt {
    let cfg = &app.cfg;
    let plain = |label: String, ctl: Ctl| Opt {
        label,
        sub: None,
        tag: None,
        desc: None,
        ctl,
    };
    match row {
        Row::Auto => Opt {
            label: "Automatic".into(),
            sub: Some("Follow whichever player is playing".into()),
            tag: None,
            desc: None,
            ctl: Ctl::Radio(cfg.player.mode == PlayerMode::Auto),
        },
        Row::Player(i) => {
            let Some(p) = app.players.get(*i) else { return plain(String::new(), Ctl::Radio(false)) };
            let following = app.snapshot.as_ref().is_some_and(|s| s.player.bus == p.bus);
            let fixed = cfg.player.mode == PlayerMode::Fixed && p.matches(&cfg.player.target);
            Opt {
                label: p.display_name(),
                sub: p.now_playing.clone().filter(|n| !n.trim().is_empty()),
                tag: following.then_some("Following"),
                desc: None,
                ctl: Ctl::Radio(fixed),
            }
        }
        Row::Setting(it) => {
            let ctl = match &it.kind {
                Kind::Toggle { get, .. } => Ctl::Switch(get(cfg)),
                Kind::Text { get, placeholder, secret, .. } => Ctl::Field {
                    text: if get(cfg).is_empty() { String::new() } else { settings::value_text(cfg, &it.kind) },
                    placeholder: placeholder.to_string(),
                    secret: *secret,
                    editing: cx.editing.is_some() && selected,
                },
                kind => Ctl::Stepper(settings::value_text(cfg, kind)),
            };
            let desc = matches!(ctl, Ctl::Field { .. }).then(|| it.desc.clone());
            Opt { desc, ..plain(it.label.clone(), ctl) }
        }
        Row::Provider(id) => {
            let ids = ordered_ids(cfg);
            let pos = ids.iter().position(|p| p == id).unwrap_or(0);
            plain(provider_name(id).to_string(), Ctl::Provider {
                on: cfg.providers.is_enabled(id),
                pos,
                count: ids.len(),
            })
        }
        Row::Answer(b) => plain(onboarding::row_label(row, cx.step, app), Ctl::Radio(cx.stores == Some(*b))),
        Row::Import(p) => plain(onboarding::row_label(row, cx.step, app), Ctl::Switch(p.get(&cx.import))),
        _ => plain(onboarding::row_label(row, cx.step, app), Ctl::Radio(false)),
    }
}

fn step_icon(step: Step) -> Icon {
    match step {
        Step::Welcome | Step::Style | Step::Covers | Step::Scenery | Step::Lyrics | Step::Music => Icon::SPARKLES,
        Step::Lyrminal => Icon::DATABASE,
        Step::Terminal => Icon::WINDOW,
        Step::Player => Icon::PLAYER,
        Step::Providers => Icon::LAYERS,
        Step::Library => Icon::LIBRARY,
        Step::Song => Icon::MUSIC,
        Step::Customize => Icon::PALETTE,
        Step::Done => Icon::SPARKLES,
    }
}

fn tip_icon(label: &str) -> Icon {
    match label {
        "Syncs" => Icon::SYNCS,
        "Library" => Icon::LIBRARY,
        "Settings" => Icon::SETTINGS,
        "Double-click" => Icon::MAXIMIZE,
        _ => Icon::CONTROLS,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Good,
    Bad,
    Warn,
    Busy,
    Track(Icon),
    Note,
}

fn mark(tone: &Tone, text: &str) -> (Mark, String) {
    let mut chars = text.chars();
    let first = chars.next().unwrap_or(' ');
    let rest = chars.as_str().trim_start().to_string();
    match first {
        '✓' => (Mark::Good, rest),
        '✗' => (Mark::Bad, rest),
        '\u{2800}'..='\u{28ff}' => (Mark::Busy, rest),
        '▶' => (Mark::Track(Icon::PLAY), rest),
        '⏸' => (Mark::Track(Icon::PAUSE), rest),
        '■' => (Mark::Track(Icon::MUSIC), rest),
        _ => (
            match tone {
                Tone::Good => Mark::Good,
                Tone::Bad => Mark::Warn,
                Tone::Wait => Mark::Busy,
                Tone::Note => Mark::Note,
            },
            text.to_string(),
        ),
    }
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn focus_of(ui: &Ui, i: usize, selected: usize) -> f32 {
    if ui.keyboard && i == selected { ui.focus } else { 0.0 }
}

fn over(ui: &Ui, r: Rect) -> bool {
    ui.cursor.is_some_and(|(x, y)| r.contains(x, y))
}

fn ring(pen: &mut Pen, r: Rect, k: f32, ink: &Ink) {
    ring_round(pen, r, r.h / 2.0, k, ink);
}

fn ring_round(pen: &mut Pen, r: Rect, radius: f32, k: f32, ink: &Ink) {
    if k <= 0.0 {
        return;
    }
    let s = pen.scale;
    let g = 3.0 * s;
    let r = Rect::new(r.x - g, r.y - g, r.w + g * 2.0, r.h + g * 2.0);
    pen.panel(r, &Panel {
        border: 2.0 * s,
        stroke: ink.a(0.9 * k),
        ..Panel::flat([0.0; 4], radius + g)
    });
}

fn preset_tagline(p: Preset) -> &'static str {
    match p {
        Preset::SpicyLyrics => "Glowing words and a page that glides as one",
        Preset::Rhylo => "The default look, with rising words and a staggered scroll",
    }
}

#[allow(clippy::too_many_arguments)]
fn presets(ui: &mut Ui, pen: &mut Pen, current: Option<Preset>, x: f32, y: f32, w: f32, row: usize, focus: f32, ink: &Ink) -> (f32, bool) {
    let s = pen.scale;
    let head = 30.0 * s;
    pen.label_mid("Preset", x + 6.0 * s, y + 10.0 * s, 13.0, 600, ink.t(0.6));
    let gap = 10.0 * s;
    let n = Preset::ALL.len() as f32;
    let cw = (w - gap * (n - 1.0)) / n;
    let text_w = cw - 32.0 * s;
    let ch = Preset::ALL
        .iter()
        .map(|p| pen.shape(preset_tagline(*p), 12.5, 500, Some(text_w), TextAlign::Left).height)
        .fold(0.0, f32::max)
        + 58.0 * s;
    let top = y + head;
    let radius = 16.0 * s;
    let mut hovered = false;
    for (j, p) in Preset::ALL.into_iter().enumerate() {
        let r = Rect::new(x + j as f32 * (cw + gap), top, cw, ch);
        let on = current == Some(p);
        let t = ui.motion.latch(motion::key("guide-preset", j), on, motion::FADE, motion::FADE, EASE_OUT);
        let hot = ui.hover("guide-preset", j, r);
        let down = ui.press("guide-preset", j, r);
        let card = r.scale_about_center(1.0 - 0.015 * down);
        pen.panel(card, &Panel {
            inset: 0.35 * down,
            ..ink.pane(radius, s, hot)
        });
        if t > 0.0 {
            pen.panel(card, &ink.tinted(radius, s, hot).faded(t));
        }
        if on || (current.is_none() && j == 0) {
            ring_round(pen, r, radius, focus, ink);
        }
        let lx = r.x + 16.0 * s;
        let name_cy = r.y + 24.0 * s;
        radio(ui, pen, r.right() - 24.0 * s, name_cy, on, motion::key("guide-preset-radio", j), ink);
        pen.fitted_mid(p.label(), lx, name_cy, cw - 64.0 * s, 15.0, 600, ink.t(0.88 + 0.12 * t));
        pen.paragraph(preset_tagline(p), Rect::new(lx, r.y + 44.0 * s, text_w, 0.0), 12.5, 500, ink.t(0.55 + 0.2 * t), TextAlign::Left);
        ui.hits.push((r, Hit::GuidePreset(row, p)));
        hovered |= over(ui, r);
    }
    (head + ch, hovered)
}

fn dots(pen: &mut Pen, cx: f32, cy: f32, wall: f64, ink: &Ink) {
    let s = pen.scale;
    let d = 4.0 * s;
    for j in 0..3 {
        let phase = (wall * 5.0 - j as f64 * 0.8).sin() as f32 * 0.5 + 0.5;
        let x = cx + (j as f32 - 1.0) * 6.5 * s;
        pen.fill(Rect::new(x - d / 2.0, cy - d / 2.0 - 1.5 * s * phase, d, d), ink.a(0.35 + 0.65 * phase), d / 2.0);
    }
}

fn status(pen: &mut Pen, x: f32, y: f32, w: f32, (m, text): &(Mark, String), wall: f64, ink: &Ink) -> f32 {
    let s = pen.scale;
    let chip = matches!(m, Mark::Good | Mark::Bad | Mark::Warn | Mark::Busy);
    let weight = if matches!(m, Mark::Good | Mark::Bad) { 600 } else { 500 };
    let pad = if chip { 14.0 * s } else { 0.0 };
    let tx = x + pad + 28.0 * s;
    let shaped = pen.shape(text, 13.5, weight, Some(x + w - pad - tx), TextAlign::Left);
    let (h, ty) = if chip {
        let h = (shaped.height + 22.0 * s).max(44.0 * s);
        let look = match m {
            Mark::Good => ink.tinted(14.0 * s, s, 0.0),
            _ => ink.pane(14.0 * s, s, 0.0),
        };
        pen.panel(Rect::new(x, y, w, h), &look);
        (h, y + (h - shaped.height) / 2.0)
    } else {
        (shaped.height, y)
    };
    let cy = ty + shaped.line_height / 2.0;
    let ix = x + pad + 9.0 * s;
    match m {
        Mark::Good => pen.icon(Icon::CHECK, ix, cy, 17.0, ink.a(1.0)),
        Mark::Bad => pen.icon(Icon::CLOSE, ix, cy, 17.0, ink.a(1.0)),
        Mark::Warn => pen.icon(Icon::INFO, ix, cy, 17.0, ink.a(1.0)),
        Mark::Busy => dots(pen, ix, cy, wall, ink),
        Mark::Track(icon) => pen.icon(*icon, ix, cy, 15.0, ink.t(0.6)),
        Mark::Note => pen.icon(Icon::INFO, ix, cy, 15.0, ink.t(0.5)),
    }
    let color = match m {
        Mark::Good | Mark::Bad => ink.t(0.96),
        Mark::Warn | Mark::Busy => ink.t(0.85),
        Mark::Track(_) | Mark::Note => ink.t(0.6),
    };
    pen.shaped(&shaped, tx, ty, color);
    h
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, r: Rect, ink: &Ink) -> bool {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return false };
    let step = g.step;
    let steps = g.steps().len();
    let index = g.index();
    let rows = g.rows(app);
    let selected = g.selected.min(rows.len().saturating_sub(1));
    let editing = g.editing.clone();
    let found_at = g.found_at;
    let pixel = g.pixel;
    let cx = Ctx {
        step,
        editing: editing.as_ref(),
        stores: g.stores_syncs,
        import: g.import,
    };
    let wall = app.wall();
    let nav = Nav::of(&rows);
    let mut hovered: Option<usize> = None;

    let open_mark = pen.layer.mark();
    let open = ui.motion.toward(motion::key("guide-open", 0), true, motion::OPEN * 1.6, motion::CLOSE, EASE_OUT);
    let panel = r.inset(14.0 * s);
    pen.panel(panel, &ink.panel(24.0 * s, s));
    let pad = 28.0 * s;
    let inner = Rect::new(panel.x + pad, panel.y + 22.0 * s, panel.w - pad * 2.0, panel.h - 44.0 * s);

    let head_cy = inner.y + 15.0 * s;
    let w = pen.label_mid("Welcome to Rhylo", inner.x, head_cy, 13.0, 700, ink.a(1.0));
    pen.label_mid(&format!("{} of {}", index + 1, steps), inner.x + w + 10.0 * s, head_cy, 12.5, 600, ink.t(0.45));
    if let Some(i) = nav.skip {
        let focus = focus_of(ui, i, selected);
        let lw = pen.measure("Skip tour", 12.5, 600);
        let b = Rect::new(inner.right() - lw - 26.0 * s + 6.0 * s, head_cy - 15.0 * s, lw + 26.0 * s, 30.0 * s);
        let hot = ui.hover("guide-skip", 0, b);
        let down = ui.press("guide-skip", 0, b);
        pen.panel(b.scale_about_center(1.0 - 0.04 * down), &ink.chip(b.h / 2.0, s, hot, down));
        ring(pen, b, focus, ink);
        pen.label_mid_center("Skip tour", b.x + b.w / 2.0, head_cy, 12.5, 600, ink.t(0.62 + 0.34 * hot.max(focus)));
        ui.hits.push((b, Hit::Guide(Target::Row(i))));
        if over(ui, b) {
            hovered = Some(i);
        }
    }

    let bar_y = inner.y + 42.0 * s;
    let gap = 6.0 * s;
    let seg_w = (inner.w - gap * (steps as f32 - 1.0)) / steps as f32;
    let progress = ui.motion.glide(motion::key("guide-progress", 0), (index + 1) as f32, false);
    for i in 0..steps {
        let seg = Rect::new(inner.x + i as f32 * (seg_w + gap), bar_y, seg_w, 4.0 * s);
        pen.fill(seg, ink.t(0.12), seg.h / 2.0);
        let k = (progress - i as f32).clamp(0.0, 1.0);
        if k > 0.0 {
            let lit = ui.motion.latch(motion::key("guide-seg", i), i == index, motion::FADE, motion::FADE, motion::EASE);
            pen.fill(Rect::new(seg.x, seg.y, seg.w * k, seg.h), ink.a(0.5 + 0.5 * lit), seg.h / 2.0);
        }
    }

    let foot = Rect::new(inner.x, inner.bottom() - BUTTON_H * s, inner.w, BUTTON_H * s);
    let descs: Vec<String> = rows.iter().map(|rw| onboarding::row_desc(rw, step, app)).collect();
    let mut hint_h = descs
        .iter()
        .zip(&rows)
        .filter(|(_, rw)| !rw.is_text())
        .map(|(d, _)| d)
        .chain(editing.is_some().then(|| EDIT_HINT.to_string()).iter())
        .map(|d| pen.shape(d, 13.0, 500, Some(inner.w), TextAlign::Left).height)
        .fold(0.0, f32::max);
    hint_h = hint_h.max(36.0 * s);
    let hint = Rect::new(inner.x, foot.y - 18.0 * s - hint_h, inner.w, hint_h);
    let sep_y = hint.y - 16.0 * s;
    pen.fill(Rect::new(inner.x, sep_y, inner.w, s.max(1.0)), ink.t(0.08), 0.0);

    let top = bar_y + 18.0 * s;
    let view = Rect::new(panel.x + 4.0 * s, top, panel.w - 8.0 * s, (sep_y - 4.0 * s - top).max(40.0 * s));
    let key = motion::key(step.title(), 41);
    let off = ui.scroll.offset(key, view);
    let keep = ui.hits.len();
    pen.clip = view.clip();
    pen.edge = ui.scroll.edges(key, 28.0 * s);
    let mark_at = pen.layer.mark();
    let (step_in, step_dir) = ui.motion.enter(motion::key("guide-step", 0), index as i64, motion::OPEN * 1.3);
    let origin = view.y - off;
    let mut y = origin + 14.0 * s;

    if index == 0 {
        let size = 64.0 * s;
        ui.logo(pen, Rect::new(inner.x - size * 0.03, y, size, size), 1.0);
        y += size + 20.0 * s;
    } else {
        let b = Rect::new(inner.x, y, 52.0 * s, 52.0 * s);
        pen.panel(b, &Panel {
            shadow: 12.0 * s,
            shadow_alpha: 0.22,
            ..ink.tinted(16.0 * s, s, 0.0)
        });
        pen.icon(step_icon(step), b.x + b.w / 2.0, b.y + b.h / 2.0, 24.0, ink.t(0.95));
        y += b.h + 20.0 * s;
    }
    y += pen.paragraph(step.title(), Rect::new(inner.x, y, inner.w, 0.0), 26.0, 700, ink.t(0.97), TextAlign::Left) + 8.0 * s;
    let intro = onboarding::intro(step, app, true);
    y += pen.paragraph(&intro, Rect::new(inner.x, y, inner.w, 0.0), 14.5, 500, ink.t(0.7), TextAlign::Left) + 20.0 * s;

    let mut waiting = false;
    let lines: Vec<(Mark, String)> = onboarding::status(step, app, found_at).iter().map(|(t, x)| mark(t, x)).collect();
    for line in &lines {
        waiting |= line.0 == Mark::Busy;
        y += status(pen, inner.x, y, inner.w, line, wall, ink) + 8.0 * s;
    }
    if !lines.is_empty() {
        y += 12.0 * s;
    }

    if step == Step::Done {
        let tips = onboarding::done_keys(pixel);
        let row_h = 58.0 * s;
        let card = Rect::new(inner.x, y, inner.w, row_h * tips.len() as f32);
        pen.panel(card, &ink.pane(18.0 * s, s, 0.0));
        for (j, (k, d)) in tips.iter().enumerate() {
            let rr = Rect::new(card.x, card.y + j as f32 * row_h, card.w, row_h);
            if j > 0 {
                pen.fill(Rect::new(rr.x + 16.0 * s, rr.y, rr.w - 32.0 * s, s.max(1.0)), ink.t(0.06), 0.0);
            }
            let c = Rect::new(rr.x + 14.0 * s, rr.y + (row_h - 34.0 * s) / 2.0, 34.0 * s, 34.0 * s);
            pen.panel(c, &ink.button(c.w / 2.0, s, 0.0, 0.0));
            pen.icon(tip_icon(k), c.x + c.w / 2.0, c.y + c.h / 2.0, 16.0, ink.a(1.0));
            let tx = c.right() + 14.0 * s;
            let tw = rr.right() - tx - 14.0 * s;
            pen.fitted_mid(k, tx, rr.y + row_h / 2.0 - 9.0 * s, tw, 14.0, 600, ink.t(0.95));
            pen.fitted_mid(&capitalized(d), tx, rr.y + row_h / 2.0 + 11.0 * s, tw, 12.5, 500, ink.t(0.58));
        }
        y += card.h + 16.0 * s;
    }

    let mut sel_span = None;
    let preset_row = rows.iter().position(|rw| matches!(rw.kind(), Some(Kind::Preset { .. })));
    if let Some(i) = preset_row
        && let Some(Kind::Preset { pixel }) = rows[i].kind()
    {
        let current = Preset::detect(&app.cfg, *pixel);
        let focus = focus_of(ui, i, selected);
        let (h, hot) = presets(ui, pen, current, inner.x - 6.0 * s, y, inner.w + 12.0 * s, i, focus, ink);
        if i == selected {
            sel_span = Some((y - origin, y + h - origin));
        }
        if hot {
            hovered = Some(i);
        }
        y += h + 16.0 * s;
    }

    let list: Vec<usize> = (0..rows.len()).filter(|&i| !is_nav(&rows[i]) && Some(i) != preset_row).collect();
    if !list.is_empty() {
        let opts: Vec<Opt> = list.iter().map(|&i| option(app, &rows[i], &cx, i == selected)).collect();
        let card_w = inner.w + 12.0 * s;
        let desc_hs: Vec<f32> = opts
            .iter()
            .map(|o| o.desc.as_ref().map_or(0.0, |d| pen.shape(d, 12.5, 500, Some(card_w - 36.0 * s), TextAlign::Left).height))
            .collect();
        let heights: Vec<f32> = opts
            .iter()
            .zip(&desc_hs)
            .map(|(o, dh)| match (&o.desc, &o.sub) {
                (Some(_), _) => 40.0 * s + dh + 10.0 * s + 34.0 * s + 16.0 * s,
                (None, Some(_)) => TALL_ROW_H * s,
                (None, None) => ROW_H * s,
            })
            .collect();
        let card = Rect::new(inner.x - 6.0 * s, y, card_w, heights.iter().sum());
        pen.panel(card, &ink.pane(18.0 * s, s, 0.0));
        let mut ry = card.y;
        for (n, (&i, o)) in list.iter().zip(&opts).enumerate() {
            let h = heights[n];
            let rr = Rect::new(card.x, ry, card.w, h);
            ry += h;
            if i == selected {
                sel_span = Some((rr.y - origin, rr.bottom() - origin));
            }
            if rr.bottom() < view.y || rr.y > view.bottom() {
                continue;
            }
            if n > 0 {
                pen.fill(Rect::new(rr.x + 16.0 * s, rr.y, rr.w - 32.0 * s, s.max(1.0)), ink.t(0.06), 0.0);
            }
            let visible = rr.intersect(&view).unwrap_or(rr);
            let hot = ui.hover("guide-row", i, visible);
            let down = ui.press("guide-row", i, visible);
            let focus = focus_of(ui, i, selected);
            let pane = rr.inset(4.0 * s);
            if hot > 0.0 && focus < 1.0 {
                pen.panel(pane.scale_about_center(1.0 - 0.006 * down), &Panel { inset: 0.35 * down, ..ink.pane(14.0 * s, s, 0.0) }.faded(hot * (1.0 - focus)));
            }
            if focus > 0.0 {
                pen.panel(pane, &ink.tinted(14.0 * s, s, 0.0).faded(focus));
            }
            ui.hits.push((visible, Hit::Guide(Target::Row(i))));
            if let Some(desc) = &o.desc {
                let lx = rr.x + 18.0 * s;
                let w = rr.w - 36.0 * s;
                pen.fitted(&o.label, lx, rr.y + 14.0 * s, w, 15.0, 600, ink.t(if focus > 0.5 { 1.0 } else { 0.9 }));
                pen.paragraph(desc, Rect::new(lx, rr.y + 40.0 * s, w, desc_hs[n]), 12.5, 500, ink.t(0.55), TextAlign::Left);
                if let Ctl::Field { text, placeholder, secret, editing } = &o.ctl {
                    let fy = rr.y + 40.0 * s + desc_hs[n] + 10.0 * s;
                    let edit = cx.editing.filter(|_| *editing);
                    field(ui, pen, Rect::new(lx, fy, w, 34.0 * s), text, placeholder, *secret, edit, i, ink);
                }
                continue;
            }
            if over(ui, visible) {
                hovered = Some(i);
            }
            let cy = rr.y + h / 2.0;
            let mut lx = rr.x + 18.0 * s;
            let right = rr.right() - 16.0 * s;
            let left = match &o.ctl {
                Ctl::Radio(on) => {
                    radio(ui, pen, lx + 10.0 * s, cy, *on, motion::key(step.title(), 300 + i), ink);
                    lx += 34.0 * s;
                    right
                }
                Ctl::Switch(on) => {
                    let sw = Rect::new(right - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
                    super::settings_view::switch(ui, pen, sw, *on, motion::key(&o.label, 31), ink, 1.0);
                    ui.hits.push((sw, Hit::GuideKey(i, KeyCode::Enter)));
                    sw.x
                }
                Ctl::Stepper(value) => stepper(ui, pen, Rect::new(rr.x, rr.y, right - rr.x, h), cy, value, i, ink, (rr.w * 0.5).max(150.0 * s)),
                Ctl::Field { text, placeholder, secret, editing } => {
                    let w = (rr.w * 0.55).min(250.0 * s);
                    let edit = cx.editing.filter(|_| *editing);
                    field(ui, pen, Rect::new(right - w, cy - 17.0 * s, w, 34.0 * s), text, placeholder, *secret, edit, i, ink)
                }
                Ctl::Provider { on, pos, count } => provider(ui, pen, right, cy, *on, *pos, *count, i, &o.label, ink),
            };
            let mut label_max = left - lx - 12.0 * s;
            if let Some(tag) = o.tag {
                let tw = pen.measure(tag, 11.5, 600) + 16.0 * s;
                let t = Rect::new(left - 10.0 * s - tw, cy - 11.0 * s, tw, 22.0 * s);
                pen.panel(t, &ink.tinted(11.0 * s, s, 0.0));
                pen.label_mid_center(tag, t.x + t.w / 2.0, cy, 11.5, 600, ink.t(0.9));
                label_max = t.x - lx - 10.0 * s;
            }
            let label_color = ink.t(if focus > 0.5 { 1.0 } else { 0.9 });
            match &o.sub {
                Some(sub) => {
                    pen.fitted_mid(&o.label, lx, cy - 10.0 * s, label_max, 15.0, 600, label_color);
                    pen.fitted_mid(sub, lx, cy + 11.0 * s, label_max, 12.5, 500, ink.t(0.55));
                }
                None => {
                    pen.fitted_mid(&o.label, lx, cy, label_max, 15.0, if matches!(o.ctl, Ctl::Radio(true)) { 600 } else { 500 }, label_color);
                }
            }
        }
        y = ry + 8.0 * s;
    }

    let content = y - origin + 10.0 * s;
    ui.scroll.extent(key, view.h, content);
    if ui.keyboard
        && let Some((a, b)) = sel_span
    {
        ui.scroll.reveal(key, a - 8.0 * s, b + 8.0 * s, view.h);
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    pen.layer.fade(mark_at, step_in);
    pen.layer.slide(mark_at, ((1.0 - step_in) * step_dir * 32.0 * s, 0.0));
    ui.clip_hits(keep, view);
    ui.scroll.indicator(pen, key, view, panel.right() - 12.0 * s, ink, 1.0);

    let secondary_w = nav.secondary.map_or(0.0, |i| {
        let icon_w = if matches!(rows[i], Row::Back) { 22.0 * s } else { 0.0 };
        pen.measure(&onboarding::row_label(&rows[i], step, app), 14.0, 600) + icon_w + 40.0 * s + 12.0 * s
    });
    if let Some(i) = nav.primary {
        let label = onboarding::row_label(&rows[i], step, app);
        let last = matches!(rows[i], Row::Next) && step == Step::Done;
        let lw = pen.measure(&label, 14.0, 600);
        let target = (lw + 64.0 * s).max(136.0 * s).min(foot.w - secondary_w).max(96.0 * s);
        let bw = ui.motion.glide(motion::key("guide-primary-w", 0), target, false);
        let b = Rect::new(foot.right() - bw, foot.y, bw, foot.h);
        let hot = ui.hover("guide-primary", 0, b);
        let down = ui.press("guide-primary", 0, b);
        pen.panel(b.scale_about_center(1.0 - 0.03 * down), &Panel {
            shadow: (10.0 + 6.0 * hot - 6.0 * down) * s,
            shadow_alpha: 0.28,
            inset: down,
            ..ink.gloss(ink.a(0.84 + 0.12 * hot), b.h / 2.0, s)
        });
        ring(pen, b, focus_of(ui, i, selected), ink);
        let (k, _) = ui.motion.enter(motion::key("guide-primary-label", 0), (motion::key(&label, 0) >> 2) as i64, motion::FADE);
        let shown = pen.fit(&label, 14.0, 600, b.w - 52.0 * s);
        let sw = pen.measure(&shown, 14.0, 600);
        let lx = b.x + (b.w - sw - 24.0 * s) / 2.0;
        let cy = b.y + b.h / 2.0;
        pen.label_mid(&shown, lx, cy, 14.0, 600, ink.on_accent(k));
        let nudge = 2.0 * s * hot;
        pen.icon(if last { Icon::CHECK } else { Icon::CHEVRON_RIGHT }, lx + sw + 14.0 * s + nudge, cy, 17.0, ink.on_accent(k));
        ui.hits.push((b, Hit::Guide(Target::Row(i))));
        if over(ui, b) {
            hovered = Some(i);
        }
    }
    if let Some(i) = nav.secondary {
        let back = matches!(rows[i], Row::Back);
        let label = onboarding::row_label(&rows[i], step, app);
        let lw = pen.measure(&label, 14.0, 600);
        let icon_w = if back { 22.0 * s } else { 0.0 };
        let b = Rect::new(foot.x, foot.y, lw + icon_w + 40.0 * s, foot.h);
        let hot = ui.hover("guide-secondary", 0, b);
        let down = ui.press("guide-secondary", 0, b);
        pen.panel(b.scale_about_center(1.0 - 0.03 * down), &ink.button(b.h / 2.0, s, hot, down));
        ring(pen, b, focus_of(ui, i, selected), ink);
        let cy = b.y + b.h / 2.0;
        let lx = b.x + 20.0 * s + icon_w;
        if back {
            pen.icon(Icon::CHEVRON_LEFT, lx - 12.0 * s - 2.0 * s * hot, cy, 17.0, ink.t(0.75 + 0.2 * hot));
        }
        pen.label_mid(&label, lx, cy, 14.0, 600, ink.t(0.78 + 0.2 * hot));
        ui.hits.push((b, Hit::Guide(Target::Row(i))));
        if over(ui, b) {
            hovered = Some(i);
        }
    }

    let hint_text = if editing.is_some() {
        EDIT_HINT.to_string()
    } else {
        hovered
            .or(ui.keyboard.then_some(selected).filter(|&i| !rows[i].is_text()))
            .or(nav.primary)
            .and_then(|i| descs.get(i).cloned())
            .unwrap_or_default()
    };
    let (k, _) = ui.motion.enter(motion::key("guide-hint", 0), (motion::key(&hint_text, 1) >> 2) as i64, motion::FADE);
    let hint_mark = pen.layer.mark();
    let color = if editing.is_some() { ink.a(0.95) } else { ink.t(0.6) };
    pen.paragraph(&hint_text, hint, 13.0, 500, color, TextAlign::Left);
    pen.layer.fade(hint_mark, k);
    pen.layer.slide(hint_mark, (0.0, (1.0 - k) * 4.0 * s));
    pen.layer.fade(open_mark, open);
    pen.layer.transform(open_mark, (panel.x, panel.y + panel.h / 2.0), 0.97 + 0.03 * open, (-(1.0 - open) * 20.0 * s, 0.0));

    waiting || found_at.is_some() || matches!(app.lyrics, LyricsState::Loading | LyricsState::Waiting) || app.snapshot.is_none()
}

fn radio(ui: &mut Ui, pen: &mut Pen, cx: f32, cy: f32, on: bool, key: u64, ink: &Ink) {
    let s = pen.scale;
    let t = ui.motion.latch(key, on, motion::FADE, motion::FADE, EASE_OUT);
    let d = 20.0 * s;
    let r = Rect::new(cx - d / 2.0, cy - d / 2.0, d, d);
    let well = ink.well(d / 2.0, s);
    pen.panel(r, &Panel {
        fill: mix_color(well.fill, ink.a(0.92), t),
        stroke: ink.rim(well.stroke[3] + 0.3 * t),
        ..well
    });
    if t > 0.01 {
        let k = 8.0 * s * (0.5 + 0.5 * t);
        pen.panel(Rect::new(cx - k / 2.0, cy - k / 2.0, k, k), &ink.knob(k / 2.0, s).faded(t));
    }
}

#[allow(clippy::too_many_arguments)]
fn stepper(ui: &mut Ui, pen: &mut Pen, area: Rect, cy: f32, value: &str, row: usize, ink: &Ink, max: f32) -> f32 {
    let s = pen.scale;
    let w = (pen.measure(value, 13.0, 600) + 84.0 * s).clamp(150.0 * s, max);
    let r = Rect::new(area.right() - w, cy - 17.0 * s, w, 34.0 * s);
    pen.panel(r, &ink.well(r.h / 2.0, s));
    let shown = pen.fit(value, 13.0, 600, w - 72.0 * s);
    pen.label_mid_center(&shown, r.x + r.w / 2.0, cy, 13.0, 600, ink.t(0.92));
    let left = Rect::new(r.x, r.y, 32.0 * s, r.h);
    let right = Rect::new(r.right() - 32.0 * s, r.y, 32.0 * s, r.h);
    for (j, (b, icon, code)) in [(left, Icon::CHEVRON_LEFT, KeyCode::Left), (right, Icon::CHEVRON_RIGHT, KeyCode::Right)].into_iter().enumerate() {
        let hot = ui.hover("guide-stepper", row * 2 + j, b);
        let down = ui.press("guide-stepper", row * 2 + j, b);
        if hot > 0.0 {
            let b = b.inset(3.0 * s).scale_about_center(1.0 - 0.08 * down);
            pen.panel(b, &ink.button(b.h / 2.0, s, 1.0, down).faded(hot));
        }
        pen.icon(icon, b.x + b.w / 2.0, cy, 16.0, ink.a(1.0));
        ui.hits.push((b, Hit::GuideKey(row, code)));
    }
    r.x
}

#[allow(clippy::too_many_arguments)]
fn field(ui: &mut Ui, pen: &mut Pen, r: Rect, text: &str, placeholder: &str, secret: bool, edit: Option<&crate::ui::textedit::TextEdit>, row: usize, ink: &Ink) -> f32 {
    super::field::draw(ui, pen, super::field::Field {
        rect: r,
        text,
        placeholder,
        edit,
        secret,
        id: motion::key("guide-field", row),
        alpha: 1.0,
        icon: None,
        save: Some(Hit::GuideSave),
    }, ink);
    r.x
}

#[allow(clippy::too_many_arguments)]
fn provider(ui: &mut Ui, pen: &mut Pen, right: f32, cy: f32, on: bool, pos: usize, count: usize, row: usize, label: &str, ink: &Ink) -> f32 {
    let s = pen.scale;
    let sw = Rect::new(right - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
    super::settings_view::switch(ui, pen, sw, on, motion::key(label, 31), ink, 1.0);
    ui.hits.push((sw, Hit::GuideKey(row, KeyCode::Char(' '))));
    let mut x = sw.x - 10.0 * s;
    for (j, (icon, code, usable)) in [(Icon::CHEVRON_DOWN, 'J', pos + 1 < count), (Icon::CHEVRON_UP, 'K', pos > 0)].into_iter().enumerate() {
        let b = Rect::new(x - 28.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s);
        x = b.x - 2.0 * s;
        let hot = ui.hover("guide-reorder", row * 2 + j, b);
        let down = ui.press("guide-reorder", row * 2 + j, b);
        if usable && hot > 0.0 {
            pen.panel(b.scale_about_center(1.0 - 0.08 * down), &ink.button(b.w / 2.0, s, 1.0, down).faded(hot));
        }
        pen.icon(icon, b.x + b.w / 2.0, cy, 16.0, ink.t(if usable { 0.45 + 0.5 * hot } else { 0.15 }));
        if usable {
            ui.hits.push((b, Hit::GuideKey(row, KeyCode::Char(code))));
            ui.tip(b, if code == 'K' { "Move up" } else { "Move down" });
        }
    }
    let badge = format!("#{}", pos + 1);
    let bw = pen.measure(&badge, 12.0, 700) + 16.0 * s;
    let b = Rect::new(x - 8.0 * s - bw, cy - 11.0 * s, bw, 22.0 * s);
    pen.panel(b, &ink.button(11.0 * s, s, 0.0, 0.0));
    pen.label_mid_center(&badge, b.x + b.w / 2.0, cy, 12.0, 700, ink.t(0.75));
    b.x
}
