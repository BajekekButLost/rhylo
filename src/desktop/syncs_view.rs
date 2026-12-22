use crossterm::event::KeyCode;

use super::dialogs::modal;
use super::icons::Icon;
use super::motion::{self, EASE_OUT};
use super::paint::{Color, NO_CLIP, Panel, Pen, Rect, mix_color};
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, LyricsState, Overlay, SyncRow};
use crate::providers::{Candidate, ordered_ids, provider_name};
use crate::ui::draw::{self, Target};

const AUTO: f32 = 78.0;
const HEAD: f32 = 46.0;
const ROW: f32 = 62.0;
const GAP: f32 = 14.0;
const STRIP: f32 = 66.0;
const FOOT: f32 = 40.0;

struct Group {
    provider: String,
    status: Option<String>,
    rows: Vec<usize>,
    top: f32,
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Syncs(picker) = &app.overlay else { return false };
    let picker = picker.clone();
    let size = ((full.w - 48.0 * s).min(1000.0 * s), (full.h - 48.0 * s).min(780.0 * s));
    let f = modal(ui, pen, full, size, "Choose a sync", ink, open);
    let fade = f.fade;
    let wall = app.wall();
    let order = ordered_ids(&app.cfg);
    let rows = picker.rows(&order);
    let current = match &app.lyrics {
        LyricsState::Ready { resolution, .. } => Some((resolution.candidate.provider.clone(), resolution.candidate.id.clone(), resolution.manual)),
        _ => None,
    };
    let auto_on = current.as_ref().is_none_or(|c| !c.2);
    let track_len = app.track.as_ref().and_then(|t| t.length);
    let selected = picker.selected.min(rows.len().saturating_sub(1));
    let keyboard = ui.keyboard;

    strip(ui, pen, app, f.inner, selected, ink, fade);

    let list = Rect::new(f.inner.x - 6.0 * s, f.inner.y + STRIP * s, f.inner.w + 12.0 * s, f.inner.h - (STRIP + FOOT) * s);
    let mut groups: Vec<Group> = Vec::new();
    let mut y = (AUTO + GAP + 8.0) * s;
    for (i, r) in rows.iter().enumerate() {
        match r {
            SyncRow::Auto => {}
            SyncRow::Header { provider, status } => {
                if let Some(g) = groups.last()
                    && !g.rows.is_empty()
                {
                    y += GAP * s;
                }
                groups.push(Group {
                    provider: provider.clone(),
                    status: status.clone(),
                    rows: Vec::new(),
                    top: y,
                });
                y += HEAD * s;
            }
            SyncRow::Candidate(_) => {
                if let Some(g) = groups.last_mut() {
                    g.rows.push(i);
                }
                y += ROW * s;
            }
        }
    }
    let total = y + 8.0 * s;
    let target = |i: usize| -> (f32, f32) {
        if i == 0 {
            return (0.0, AUTO * s);
        }
        for g in &groups {
            if let Some(j) = g.rows.iter().position(|r| *r == i) {
                return (g.top + (HEAD + j as f32 * ROW) * s, ROW * s);
            }
        }
        (0.0, AUTO * s)
    };
    let key = motion::key("syncs-list", 0);
    if keyboard {
        let (top, h) = target(selected);
        ui.scroll.reveal(key, top, top + h, list.h);
    }
    let off = ui.scroll.view(key, list, total);
    let keep = ui.hits.len();
    let origin = list.y - off;
    let clip = [list.x - 2.0 * s, list.y, list.right() + 2.0 * s, list.bottom()];
    pen.clip = clip;
    let edges = ui.scroll.edges(key, 28.0 * s);
    pen.edge = edges;
    let card_edge = |c: Option<Rect>| match c {
        Some(c) => [if c.y < list.y + 0.5 { edges[0] } else { 0.0 }, if c.bottom() > list.bottom() - 0.5 { edges[1] } else { 0.0 }],
        None => edges,
    };

    let auto = Rect::new(list.x, origin, list.w, AUTO * s);
    let auto_hot = ui.hover("sync-auto", 0, auto);
    let auto_down = ui.press("sync-auto", 0, auto);
    let lift = Panel {
        shadow: (10.0 * auto_hot - 6.0 * auto_down).max(0.0) * s,
        shadow_alpha: 0.16,
        inset: 0.4 * auto_down,
        ..ink.pane(18.0 * s, s, auto_hot)
    };
    pen.panel(auto.scale_about_center(1.0 - 0.01 * auto_down), &lift.faded(fade));

    let mut placed: Vec<(usize, Rect, f32)> = Vec::new();
    let mut cards: Vec<(usize, Rect)> = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        let gkey = motion::key(&format!("sync-group:{}", g.provider), 0);
        let top = ui.motion.glide(gkey, g.top, false);
        let card_h = ui.motion.glide(gkey ^ 1, g.rows.len() as f32 * ROW * s, false);
        let card = Rect::new(list.x, origin + top + HEAD * s, list.w, card_h);
        cards.push((gi, card));
        for (j, i) in g.rows.iter().enumerate() {
            let c = match &rows[*i] {
                SyncRow::Candidate(c) => c,
                _ => continue,
            };
            let shown = ui.motion.toward(motion::key(&format!("sync-row:{}:{}", c.provider, c.id), 0), true, motion::OPEN, motion::CLOSE, EASE_OUT);
            let r = Rect::new(card.x, card.y + j as f32 * ROW * s, card.w, ROW * s);
            placed.push((*i, r, shown));
        }
    }

    for (gi, card) in &cards {
        if card.h < 1.0 || card.bottom() < list.y || card.y > list.bottom() {
            continue;
        }
        let g = &groups[*gi];
        let grow = ui.motion.toward(motion::key(&format!("sync-card:{}", g.provider), 0), true, motion::OPEN, motion::CLOSE, EASE_OUT);
        pen.panel(*card, &ink.pane(18.0 * s, s, 0.0).faded(fade * grow));
    }

    let mut hots = Vec::with_capacity(placed.len());
    for (i, r, shown) in &placed {
        let visible = visible_part(*r, list);
        let hot = ui.hover("sync-row", *i, visible);
        let down = ui.press("sync-row", *i, visible);
        hots.push(hot);
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        let card = cards.iter().find(|(_, c)| r.y >= c.y - 0.5 && r.y < c.bottom()).map(|(_, c)| *c);
        pen.clip = card.map(|c| intersect(clip, c)).unwrap_or(clip);
        pen.edge = card_edge(card);
        let first = card.is_some_and(|c| (r.y - c.y).abs() < 0.5);
        if !first {
            pen.fill(Rect::new(r.x + 18.0 * s, r.y, r.w - 36.0 * s, s.max(1.0)), ink.t(0.06 * fade * shown), 0.0);
        }
        let dim = if *i == selected { 1.0 - ui.focus } else { 1.0 };
        if hot > 0.0 && dim > 0.0 {
            let pane = r.inset(4.0 * s).scale_about_center(1.0 - 0.006 * down);
            pen.panel(pane, &Panel { inset: 0.35 * down, ..ink.pane(14.0 * s, s, 0.0) }.faded(hot * dim * fade * shown));
        }
        pen.clip = clip;
        pen.edge = edges;
    }

    if ui.focus > 0.0 && !rows.is_empty() {
        let (ty, th) = if selected == 0 {
            (auto.y, auto.h)
        } else {
            placed.iter().find(|(i, _, _)| *i == selected).map(|(_, r, _)| (r.y, r.h)).unwrap_or((auto.y, auto.h))
        };
        let gy = ui.motion.glide(motion::key("sync-sel-y", 0), ty - origin, false);
        let gh = ui.motion.glide(motion::key("sync-sel-h", 0), th, false);
        let r = Rect::new(list.x + 4.0 * s, origin + gy + 4.0 * s, list.w - 8.0 * s, gh - 8.0 * s);
        pen.panel(r, &ink.tinted(14.0 * s, s, 0.0).faded(ui.focus * fade));
    }

    auto_content(ui, pen, auto, auto_on, keyboard && selected == 0, ink, fade);
    ui.hits.push((visible_part(auto, list), Hit::Target(Target::Row(0))));

    for g in &groups {
        let gkey = motion::key(&format!("sync-group:{}", g.provider), 0);
        let top = origin + ui.motion.glide(gkey, g.top, false);
        let head = Rect::new(list.x, top, list.w, HEAD * s);
        if head.bottom() < list.y || head.y > list.bottom() {
            continue;
        }
        header(pen, head, g, wall, ink, fade);
    }

    for ((i, r, shown), hot) in placed.iter().zip(hots) {
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        let SyncRow::Candidate(c) = &rows[*i] else { continue };
        let card = cards.iter().find(|(_, cr)| r.y >= cr.y - 0.5 && r.y < cr.bottom()).map(|(_, cr)| *cr);
        pen.clip = card.map(|cr| intersect(clip, cr)).unwrap_or(clip);
        pen.edge = card_edge(card);
        let mark = pen.layer.mark();
        let chosen = current.as_ref().is_some_and(|(p, id, _)| *p == c.provider && *id == c.id);
        let loading = picker.applying.as_ref().is_some_and(|a| a.provider == c.provider && a.id == c.id);
        candidate(ui, pen, *r, c, track_len, (chosen, !auto_on, loading, keyboard && *i == selected, hot), wall, ink, fade);
        pen.layer.fade(mark, *shown);
        pen.layer.slide(mark, (0.0, (1.0 - shown) * 10.0 * s));
        ui.hits.push((visible_part(*r, list), Hit::Target(Target::Row(*i))));
        pen.clip = clip;
        pen.edge = edges;
    }

    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(keep, list);
    ui.scroll.indicator(pen, key, list, list.right() + 4.0 * s, ink, fade);

    footer(pen, &picker, Rect::new(f.inner.x, f.inner.bottom() - FOOT * s + 10.0 * s, f.inner.w, FOOT * s - 10.0 * s), wall, ink, fade);
    !picker.pending.is_empty() || picker.applying.is_some()
}

fn visible_part(r: Rect, view: Rect) -> Rect {
    let top = r.y.max(view.y);
    let bottom = r.bottom().min(view.bottom());
    Rect::new(r.x, top, r.w, (bottom - top).max(0.0))
}

fn intersect(clip: [f32; 4], r: Rect) -> [f32; 4] {
    [clip[0].max(r.x - 2.0), clip[1].max(r.y), clip[2].min(r.right() + 2.0), clip[3].min(r.bottom())]
}

fn strip(ui: &mut Ui, pen: &mut Pen, app: &App, inner: Rect, selected: usize, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = inner.y + 22.0 * s;
    let tile = Rect::new(inner.x, cy - 22.0 * s, 44.0 * s, 44.0 * s);
    pen.panel(tile, &ink.lens(14.0 * s, s).faded(fade));
    pen.icon(Icon::MUSIC, tile.x + tile.w / 2.0, cy, 20.0, ink.t(0.9 * fade));
    let label = "Search again";
    let bw = pen.measure(label, 13.0, 600) + 50.0 * s;
    let button = Rect::new(inner.right() - bw, cy - 17.0 * s, bw, 34.0 * s);
    let hot = ui.hover("sync-search", 0, button);
    let down = ui.press("sync-search", 0, button);
    let b = button.scale_about_center(1.0 - 0.03 * down);
    pen.panel(b, &Panel { inset: down, ..ink.button(b.h / 2.0, s, hot, down) }.faded(fade));
    let lx = b.x + 16.0 * s;
    pen.icon(Icon::RESET, lx + 7.0 * s, cy, 15.0, ink.t((0.7 + 0.25 * hot) * fade));
    pen.label_mid(label, lx + 22.0 * s, cy, 13.0, 600, ink.t(0.95 * fade));
    ui.hits.push((button, Hit::RowKey(selected, KeyCode::Char('r'))));
    ui.tip(button, "Ask every provider again");
    let tx = tile.right() + 14.0 * s;
    let tw = button.x - tx - 20.0 * s;
    let (title, artist) = match &app.track {
        Some(t) => {
            let q = t.query();
            let mut line = q.artist_line();
            if let Some(a) = &q.album {
                line = if line.is_empty() { a.clone() } else { format!("{line} · {a}") };
            }
            (crate::title::shown(&q.title, &app.cfg).into_owned(), line)
        }
        None => ("Nothing is playing".to_string(), String::new()),
    };
    pen.fitted_mid(&title, tx, cy - 10.0 * s, tw, 16.0, 600, ink.t(0.96 * fade));
    pen.fitted_mid(&artist, tx, cy + 12.0 * s, tw, 13.0, 500, ink.t(0.58 * fade));
}

fn auto_content(ui: &mut Ui, pen: &mut Pen, r: Rect, on: bool, focused: bool, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = r.y + r.h / 2.0;
    let lit = ui.motion.latch(motion::key("sync-auto-on", 0), on, motion::FADE, motion::FADE, EASE_OUT);
    let tile = Rect::new(r.x + 16.0 * s, cy - 22.0 * s, 44.0 * s, 44.0 * s);
    pen.panel(tile, &ink.lens(14.0 * s, s).faded(fade));
    pen.icon(Icon::SPARKLES, tile.x + tile.w / 2.0, cy, 20.0, mix_color(ink.t(0.85 * fade), ink.a(fade), lit));
    let tx = tile.right() + 16.0 * s;
    let pill_w = pill_width(pen, "In use");
    let tw = r.right() - tx - pill_w - 36.0 * s;
    pen.fitted_mid("Automatic", tx, cy - 11.0 * s, tw, 16.0, if on || focused { 700 } else { 600 }, ink.t(0.96 * fade));
    pen.fitted_mid("Picks the best match, following your provider order", tx, cy + 12.0 * s, tw, 13.0, 500, ink.t(0.58 * fade));
    if lit > 0.01 {
        pill(pen, r.right() - 18.0 * s, cy, "In use", true, ink, fade * lit);
    }
}

fn header(pen: &mut Pen, r: Rect, g: &Group, wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = r.bottom() - 18.0 * s;
    let x = r.x + 10.0 * s;
    let w = pen.label_mid(provider_name(&g.provider), x, cy, 14.0, 700, ink.t(0.92 * fade));
    let mut after = x + w + 10.0 * s;
    if !g.rows.is_empty() {
        let n = g.rows.len();
        let text = if n == 1 { "1 result".to_string() } else { format!("{n} results") };
        after += pen.label_mid(&text, after, cy, 12.5, 500, ink.t(0.46 * fade)) + 10.0 * s;
    }
    let right = r.right() - 10.0 * s;
    match g.status.as_deref() {
        Some("searching…") => {
            let tw = pen.label_mid_right("Searching", right, cy, 12.5, 500, ink.t(0.55 * fade));
            dots(pen, right - tw - 10.0 * s, cy, ink.a(fade), wall, true);
        }
        Some("no results") => {
            pen.label_mid_right("No results", right, cy, 12.5, 500, ink.t(0.42 * fade));
        }
        Some(e) => {
            let max = (right - after - 24.0 * s).max(60.0 * s);
            let shown = pen.fit(e, 12.5, 500, max);
            let tw = pen.label_mid_right(&shown, right, cy, 12.5, 500, ink.t(0.55 * fade));
            pen.icon(Icon::INFO, right - tw - 12.0 * s, cy, 14.0, ink.a(0.9 * fade));
        }
        None => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn candidate(ui: &mut Ui, pen: &mut Pen, r: Rect, c: &Candidate, track_len: Option<f64>, (chosen, manual, loading, focused, hot): (bool, bool, bool, bool, f32), wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = r.y + r.h / 2.0;
    let lx = r.x + 20.0 * s;
    let mut right = r.right() - 18.0 * s;
    let key = motion::key(&format!("sync-chosen:{}:{}", c.provider, c.id), 0);
    let lit = ui.motion.latch(key, chosen, motion::FADE, motion::FADE, EASE_OUT);
    if loading {
        right -= loading_pill(pen, right, cy, wall, ink, fade) + 12.0 * s;
    } else if lit > 0.01 {
        let label = if manual { "In use" } else { "Auto pick" };
        right -= pill_width(pen, label) * lit + 12.0 * s;
        pill(pen, r.right() - 18.0 * s, cy, label, manual, ink, fade * lit);
    }
    let floor = lx + (r.w * 0.42).max(220.0 * s);
    for text in chips(c, track_len) {
        let w = pen.measure(&text, 12.0, 600) + 20.0 * s;
        if right - w < floor {
            break;
        }
        let chip = Rect::new(right - w, cy - 12.0 * s, w, 24.0 * s);
        pen.panel(chip, &ink.chip(12.0 * s, s, hot * 0.5, 0.0).faded(fade));
        pen.label_mid_center(&text, chip.x + chip.w / 2.0, cy, 12.0, 600, ink.t((0.7 + 0.15 * hot) * fade));
        right = chip.x - 8.0 * s;
    }
    let tw = right - lx - 12.0 * s;
    let weight = if chosen || focused { 700 } else { 600 };
    let title_color = mix_color(ink.t((0.88 + 0.1 * hot) * fade), ink.t(fade), lit);
    pen.fitted_mid(&c.title, lx, cy - 10.0 * s, tw, 15.0, weight, title_color);
    let mut sub = c.artists.join(", ");
    if let Some(a) = &c.album {
        sub = if sub.is_empty() { a.clone() } else { format!("{sub} · {a}") };
    }
    if sub.is_empty() {
        sub = "Unknown artist".into();
    }
    pen.fitted_mid(&sub, lx, cy + 12.0 * s, tw, 12.5, 500, ink.t(0.56 * fade));
}

fn chips(c: &Candidate, track_len: Option<f64>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(d) = c.duration {
        let mut t = draw::fmt_time(d);
        if let Some(l) = track_len {
            let diff = d - l;
            if diff.abs() >= 1.0 {
                t.push_str(&format!("  {diff:+.0}s"));
            }
        }
        out.push(t);
    }
    if let Some(k) = c.kind_hint {
        out.push(k.label().to_string());
    }
    if let Some(t) = c.tier {
        out.push(t.label().to_string());
    }
    if let Some(n) = &c.note {
        out.push(n.clone());
    }
    out
}

fn pill_width(pen: &mut Pen, text: &str) -> f32 {
    pen.measure(text, 12.5, 700) + 40.0 * pen.scale
}

fn pill(pen: &mut Pen, right: f32, cy: f32, label: &str, solid: bool, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let w = pill_width(pen, label);
    let r = Rect::new(right - w, cy - 13.0 * s, w, 26.0 * s);
    let on = if solid {
        pen.panel(r, &Panel { shadow: 6.0 * s, shadow_alpha: 0.22 * alpha, ..ink.gloss(ink.a(0.9 * alpha), r.h / 2.0, s) });
        ink.on_accent(alpha)
    } else {
        pen.panel(r, &Panel { stroke: ink.a(0.7), ..ink.pane(r.h / 2.0, s, 0.0) }.faded(alpha));
        ink.a(alpha)
    };
    pen.icon(Icon::CHECK, r.x + 17.0 * s, cy, 14.0, on);
    pen.label_mid(label, r.x + 28.0 * s, cy, 12.5, 700, on);
}

fn loading_pill(pen: &mut Pen, right: f32, cy: f32, wall: f64, ink: &Ink, fade: f32) -> f32 {
    let s = pen.scale;
    let w = pen.measure("Loading", 12.5, 600) + 52.0 * s;
    let r = Rect::new(right - w, cy - 13.0 * s, w, 26.0 * s);
    pen.panel(r, &ink.tinted(r.h / 2.0, s, 0.0).faded(fade));
    dots(pen, r.x + 14.0 * s, cy, ink.t(fade), wall, false);
    pen.label_mid("Loading", r.x + 38.0 * s, cy, 12.5, 600, ink.t(0.95 * fade));
    w
}

pub(super) fn dots(pen: &mut Pen, x: f32, cy: f32, color: Color, wall: f64, from_right: bool) {
    let s = pen.scale;
    let d = 5.0 * s;
    let step = 7.5 * s;
    for k in 0..3 {
        let phase = (wall * 5.0 - k as f64 * 0.9).sin() as f32 * 0.5 + 0.5;
        let a = 0.25 + 0.75 * phase;
        let cx = if from_right { x - (2 - k) as f32 * step } else { x + k as f32 * step };
        let lift = phase * 1.5 * s;
        let mut c = color;
        c[3] *= a;
        pen.fill(Rect::new(cx - d / 2.0, cy - d / 2.0 - lift, d, d), c, d / 2.0);
    }
}

fn footer(pen: &mut Pen, picker: &crate::app::SyncPicker, r: Rect, wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = r.y + r.h / 2.0;
    if let Some(c) = &picker.applying {
        dots(pen, r.x + 2.0 * s, cy, ink.a(fade), wall, false);
        let text = format!("Loading “{}” from {}", c.title, provider_name(&c.provider));
        pen.fitted_mid(&text, r.x + 28.0 * s, cy, r.w - 28.0 * s, 13.0, 600, ink.t(0.8 * fade));
    } else if let Some(e) = &picker.error {
        pen.icon(Icon::INFO, r.x + 8.0 * s, cy, 15.0, ink.a(fade));
        let text = format!("Could not load that sync: {e}");
        pen.fitted_mid(&text, r.x + 26.0 * s, cy, r.w - 26.0 * s, 13.0, 600, ink.t(0.85 * fade));
    } else if !picker.pending.is_empty() {
        let n = picker.pending.len();
        let text = if n == 1 { "Waiting for 1 provider".to_string() } else { format!("Waiting for {n} providers") };
        pen.fitted_mid(&text, r.x, cy, r.w, 13.0, 500, ink.t(0.5 * fade));
    } else {
        let found: usize = picker.results.iter().map(|(_, r)| r.as_ref().map(|c| c.len()).unwrap_or(0)).sum();
        let text = match found {
            0 => "No provider found this song. Try Search again, or add your own lyrics in the Library.".to_string(),
            1 => "1 sync found. Click it to use it for this song.".to_string(),
            n => format!("{n} syncs found. Click one to use it for this song."),
        };
        pen.fitted_mid(&text, r.x, cy, r.w, 13.0, 500, ink.t(0.5 * fade));
    }
}
