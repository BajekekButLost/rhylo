use crossterm::event::KeyCode;

use super::dialogs::modal;
use super::icons::Icon;
use super::motion::{self, Bezier, EASE_OUT};
use super::paint::{Color, NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color};
use super::settings_view::switch;
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, LyricsState, Overlay};
use crate::library::{Entry, Source};
use crate::lyrics::formats::Format;
use crate::ui::draw::{self, Target};
use crate::ui::library::{LibraryDialog, Row, SourceKind, View};

const FILE: Icon = Icon('\u{e0cc}');
const CLIPBOARD: Icon = Icon('\u{e085}');
const LINK: Icon = Icon('\u{e102}');
const DROP: Icon = Icon('\u{e0c5}');
const ALERT: Icon = Icon('\u{e077}');
const DONE: Icon = Icon('\u{e226}');
const IMPORT: Icon = Icon('\u{e22f}');
const WATCH: Icon = Icon('\u{e145}');

const CARD_MIN: f32 = 280.0;
const CARD_H: f32 = 88.0;
const GAP: f32 = 14.0;
const HERO_H: f32 = 104.0;
const FOOT_H: f32 = 44.0;
const LINEAR: Bezier = Bezier::new(0.0, 0.0, 1.0, 1.0);

struct RowBox {
    y: f32,
    h: f32,
    desc_h: f32,
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    let s = pen.scale;
    let size = ((full.w - 48.0 * s).min(1060.0 * s), (full.h - 48.0 * s).min(780.0 * s));
    let f = modal(ui, pen, full, size, "Library", ink, open);
    let fade = f.fade;
    let foot = Rect::new(f.inner.x, f.inner.bottom() - FOOT_H * s, f.inner.w, FOOT_H * s);
    let body = Rect::new(f.inner.x, f.inner.y + 6.0 * s, f.inner.w, foot.y - f.inner.y - 18.0 * s);
    let cols = (((body.w + GAP * s) / ((CARD_MIN + GAP) * s)).floor() as usize).max(1);
    app.ui.columns = cols;
    let app: &App = app;
    let Overlay::Library(d) = &app.overlay else { return false };
    let mark = pen.layer.mark();
    let (view_in, view_dir) = ui.motion.enter(motion::key("library-view", 0), matches!(d.view, View::Import) as i64, motion::OPEN);
    let busy = match d.view {
        View::Library => library_page(ui, pen, app, d, body, foot, cols, ink, fade),
        View::Import => import_page(ui, pen, app, d, body, foot, ink, fade),
    };
    pen.layer.fade(mark, view_in);
    pen.layer.slide(mark, ((1.0 - view_in) * view_dir * 28.0 * s, 0.0));
    busy || d.busy.is_some()
}

#[allow(clippy::too_many_arguments)]
fn library_page(ui: &mut Ui, pen: &mut Pen, app: &App, d: &LibraryDialog, body: Rect, foot: Rect, cols: usize, ink: &Ink, fade: f32) -> bool {
    let s = pen.scale;
    let hero = Rect::new(body.x, body.y, body.w, HERO_H * s);
    now_playing(ui, pen, app, d, hero, ink, fade);
    let n = d.entries.len();
    let head = hero.bottom() + 34.0 * s;
    let w = pen.label_mid("Saved syncs", body.x + 2.0 * s, head, 17.0, 700, ink.t(0.96 * fade));
    let count = n.to_string();
    let bw = pen.measure(&count, 12.0, 700) + 16.0 * s;
    let badge = Rect::new(body.x + 2.0 * s + w + 10.0 * s, head - 11.0 * s, bw.max(24.0 * s), 22.0 * s);
    pen.panel(badge, &ink.button(badge.h / 2.0, s, 0.0, 0.0).faded(fade));
    pen.label_mid_center(&count, badge.x + badge.w / 2.0, head, 12.0, 700, ink.t(0.78 * fade));
    let grid = Rect::new(body.x - 8.0 * s, head + 20.0 * s, body.w + 16.0 * s, body.bottom() - head - 20.0 * s);
    if !status(pen, app, d, foot, foot.w, ink, fade) {
        let cy = foot.y + foot.h / 2.0;
        pen.icon(DROP, foot.x + 9.0 * s, cy, 15.0, ink.t(0.38 * fade));
        pen.fitted_mid("Drop a lyrics file anywhere on the window to import it", foot.x + 26.0 * s, cy, foot.w - 26.0 * s, 12.5, 500, ink.t(0.45 * fade));
    }
    if n == 0 {
        empty(pen, grid, ink, fade);
        return false;
    }
    let pad = 8.0 * s;
    let card_h = CARD_H * s;
    let gap = GAP * s;
    let cw = (grid.w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    let rows = n.div_ceil(cols);
    let key = motion::key("library-grid", 0);
    if ui.keyboard
        && let Some(c) = d.selected.checked_sub(1)
    {
        let top = (c / cols) as f32 * (card_h + gap);
        ui.scroll.reveal(key, top, top + card_h + pad * 2.0, grid.h);
    }
    let off = ui.scroll.view(key, grid, rows as f32 * (card_h + gap) - gap + pad * 2.0);
    let shown = match &app.lyrics {
        LyricsState::Ready { resolution, .. } if resolution.candidate.provider == crate::providers::local::ID => Some(resolution.candidate.id.as_str()),
        _ => None,
    };
    let this_song = d.track_entry().map(|e| e.id.as_str());
    let span = 0.26 + 0.04 * n.min(12) as f32;
    let elapsed = ui.motion.toward(motion::key("library-cards-in", 0), true, span, 0.1, LINEAR) * span;
    let keep = ui.hits.len();
    pen.clip = grid.clip();
    for (i, e) in d.entries.iter().enumerate() {
        let base = Rect::new(grid.x + pad + (i % cols) as f32 * (cw + gap), grid.y + pad - off + (i / cols) as f32 * (card_h + gap), cw, card_h);
        if base.bottom() < grid.y || base.y > grid.bottom() {
            continue;
        }
        let k = EASE_OUT.ease(((elapsed - 0.04 * i.min(12) as f32) / 0.26).clamp(0.0, 1.0));
        let mark = pen.layer.mark();
        let look = CardLook {
            selected: d.selected == i + 1 && ui.keyboard,
            shown: shown == Some(e.id.as_str()),
            this_song: this_song == Some(e.id.as_str()),
            confirming: d.confirm_remove.as_deref() == Some(e.id.as_str()),
        };
        card(ui, pen, e, i, base, look, ink, fade);
        pen.layer.fade(mark, k);
        pen.layer.slide(mark, (0.0, (1.0 - k) * 14.0 * s));
    }
    pen.clip = NO_CLIP;
    ui.clip_hits(keep, grid);
    ui.scroll.indicator(pen, key, grid, grid.right() + 2.0 * s, ink, fade);
    elapsed < span
}

struct CardLook {
    selected: bool,
    shown: bool,
    this_song: bool,
    confirming: bool,
}

#[allow(clippy::too_many_arguments)]
fn card(ui: &mut Ui, pen: &mut Pen, e: &Entry, i: usize, base: Rect, look: CardLook, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let hot = ui.hover("lib-card", i, base);
    let down = ui.press("lib-card", i, base);
    let lift = hot * (1.0 - down);
    let r = Rect::new(base.x, base.y - 2.0 * s * lift, base.w, base.h).scale_about_center(1.0 - 0.012 * down);
    let mut panel = Panel {
        shadow: (4.0 + 12.0 * lift) * s,
        shadow_alpha: 0.1 + 0.12 * lift,
        inset: 0.4 * down,
        ..ink.pane(16.0 * s, s, hot)
    };
    if look.confirming {
        panel = Panel { fill: ink.a(0.18 + 0.06 * hot), stroke: ink.a(0.75), ..panel };
    } else if look.selected {
        panel = Panel { fill: ink.a(0.14 + 0.06 * hot), stroke: ink.a(0.8), border: 1.5 * s, ..panel };
    } else if look.shown {
        panel = Panel { stroke: mix_color(panel.stroke, ink.a(0.6), 0.6), ..panel };
    }
    pen.panel(r, &panel.faded(fade));
    let cy = r.y + r.h / 2.0;
    let lens = Rect::new(r.x + 16.0 * s, cy - 20.0 * s, 40.0 * s, 40.0 * s);
    let icon = match e.source {
        Source::File(_) => FILE,
        Source::Url(_) => LINK,
        Source::Clipboard | Source::Stdin => CLIPBOARD,
    };
    if look.shown {
        pen.panel(lens, &ink.tinted(lens.w / 2.0, s, hot).faded(fade));
        pen.icon(icon, lens.x + lens.w / 2.0, cy, 18.0, ink.t(0.95 * fade));
    } else {
        pen.panel(lens, &ink.button(lens.w / 2.0, s, hot, 0.0).faded(fade));
        pen.icon(icon, lens.x + lens.w / 2.0, cy, 18.0, ink.t((0.7 + 0.2 * hot) * fade));
    }
    let tx = lens.right() + 14.0 * s;
    let slot = 40.0 * s;
    let text_w = r.right() - 12.0 * s - slot - tx;
    let badge_w = if look.this_song { pen.measure("This song", 11.0, 600) + 16.0 * s } else { 0.0 };
    let title_max = if look.this_song { text_w - badge_w - 8.0 * s } else { text_w };
    let tw = pen.fitted(&e.track.title, tx, r.y + 15.0 * s, title_max.max(40.0 * s), 15.0, 600, ink.t(0.96 * fade));
    if look.this_song {
        let title_mid = pen.middle_of(r.y + 15.0 * s, 15.0, 600);
        let b = Rect::new(tx + tw + 8.0 * s, title_mid - 10.0 * s, badge_w, 20.0 * s);
        pen.panel(b, &ink.tinted(b.h / 2.0, s, 0.0).faded(fade));
        pen.label_mid_center("This song", b.x + b.w / 2.0, title_mid, 11.0, 600, ink.t(0.95 * fade));
    }
    let artists = if e.track.artists.is_empty() { "Unknown artist".to_string() } else { e.track.artist_line() };
    pen.fitted(&artists, tx, r.y + 38.0 * s, text_w, 13.0, 500, ink.t(0.68 * fade));
    let mut watch = None;
    if look.confirming {
        pen.fitted("Click the bin again to remove", tx, r.y + 59.0 * s, text_w, 12.5, 600, ink.a(fade));
    } else {
        let watching = e.watch && e.source.can_watch();
        let mut parts = vec![e.source.label().to_string()];
        parts.extend(e.detected.or(e.format).map(|f| f.label().to_string()));
        parts.extend(e.kind.map(|k| k.label().to_string()));
        let room = if watching { text_w - 22.0 * s } else { text_w };
        let mw = pen.fitted(&parts.join(" · "), tx, r.y + 60.0 * s, room, 12.0, 500, ink.t(0.46 * fade));
        if watching {
            let mid = pen.middle_of(r.y + 60.0 * s, 12.0, 500);
            pen.icon(WATCH, tx + mw + 12.0 * s, mid, 12.0, ink.a(0.85 * fade));
            watch = Some(Rect::new(base.x + tx - r.x + mw + 2.0 * s, base.y + mid - r.y - 10.0 * s, 20.0 * s, 20.0 * s));
        }
    }
    let reveal = if look.confirming { 1.0 } else { hot };
    let bin = Rect::new(r.right() - 12.0 * s - 34.0 * s + 3.0 * s, cy - 17.0 * s, 34.0 * s, 34.0 * s);
    if look.shown && reveal < 0.99 {
        pen.icon(DONE, bin.x + bin.w / 2.0, cy, 19.0, ink.a((1.0 - reveal) * fade));
    }
    ui.hits.push((base, Hit::Target(Target::Row(i + 1))));
    ui.tip(base, if look.shown { "In use for the playing song" } else { "Use for the playing song" });
    if let Some(w) = watch {
        ui.hits.push((w, Hit::Target(Target::Row(i + 1))));
        ui.tip(w, "Checks the source for changes");
    }
    if reveal > 0.01 {
        let own = ui.hover("lib-bin", i, bin);
        let pressed = ui.press("lib-bin", i, bin);
        let b = bin.scale_about_center((0.86 + 0.14 * reveal) * (1.0 - 0.08 * pressed));
        let look_bin = if look.confirming {
            Panel { shadow: 6.0 * s, shadow_alpha: 0.2, ..ink.gloss(ink.a(0.85 + 0.1 * own), b.h / 2.0, s) }
        } else {
            ink.button(b.w / 2.0, s, own, pressed)
        };
        pen.panel(b, &look_bin.faded(fade * reveal));
        let color = if look.confirming { ink.on_accent(fade) } else { ink.t((0.5 + 0.45 * own) * reveal * fade) };
        pen.icon(Icon::TRASH, b.x + b.w / 2.0, cy, 15.0, color);
        ui.hits.push((bin, Hit::RowKey(i + 1, KeyCode::Char('d'))));
        ui.tip(bin, if look.confirming { "Click again to remove" } else { "Remove from the library" });
    }
}

fn now_playing(ui: &mut Ui, pen: &mut Pen, app: &App, d: &LibraryDialog, r: Rect, ink: &Ink, fade: f32) {
    let s = pen.scale;
    pen.panel(r, &Panel { shadow: 10.0 * s, shadow_alpha: 0.12, ..ink.pane(20.0 * s, s, 0.0) }.faded(fade));
    let art = Rect::new(r.x + 16.0 * s, r.y + 16.0 * s, r.h - 32.0 * s, r.h - 32.0 * s);
    match ui.art.current().filter(|_| d.track.is_some() && app.cfg.appearance.album_art) {
        Some(slot) => pen.picture(art, 12.0 * s, fade, 10.0 * s, slot),
        None => {
            pen.panel(art, &ink.lens(12.0 * s, s).faded(fade));
            pen.icon(Icon::MUSIC, art.x + art.w / 2.0, art.y + art.h / 2.0, 26.0, ink.t(0.55 * fade));
        }
    }
    let label = "Import lyrics";
    let has_track = d.track.is_some();
    let bw = pen.measure(label, 14.0, 600) + 60.0 * s;
    let button = Rect::new(r.right() - 24.0 * s - bw, r.y + r.h / 2.0 - 21.0 * s, bw, 42.0 * s);
    let tx = art.right() + 18.0 * s;
    let tw = button.x - 24.0 * s - tx;
    match &d.track {
        Some((q, identity)) => {
            let caption_y = r.y + 17.0 * s;
            let cw = pen.label("Playing now", tx, caption_y, 12.0, 600, ink.t(0.5 * fade));
            let temp = app.temporary.as_ref().is_some_and(|(id, _)| id == identity);
            let state = if temp {
                Some(("Temporary lyrics", false))
            } else {
                d.track_entry().map(|_| ("Saved", true))
            };
            if let Some((text, saved)) = state {
                let mid = pen.middle_of(caption_y, 12.0, 600);
                let iw = if saved { 16.0 * s } else { 0.0 };
                let pw = pen.measure(text, 11.0, 600) + 16.0 * s + iw;
                let pill = Rect::new(tx + cw + 10.0 * s, mid - 10.0 * s, pw, 20.0 * s);
                pen.panel(pill, &ink.tinted(pill.h / 2.0, s, 0.0).faded(fade));
                if saved {
                    pen.icon(Icon::CHECK, pill.x + 15.0 * s, mid, 12.0, ink.t(0.95 * fade));
                }
                pen.label_mid(text, pill.x + 8.0 * s + iw, mid, 11.0, 600, ink.t(0.95 * fade));
            }
            pen.fitted(&q.title, tx, r.y + 35.0 * s, tw, 19.0, 700, ink.t(0.97 * fade));
            let mut sub = q.artist_line();
            if let Some(a) = q.album.as_deref().filter(|a| !a.is_empty()) {
                sub = if sub.is_empty() { a.to_string() } else { format!("{sub} · {a}") };
            }
            pen.fitted(&sub, tx, r.y + 64.0 * s, tw, 13.0, 500, ink.t(0.62 * fade));
        }
        None => {
            pen.fitted("Nothing is playing", tx, r.y + 27.0 * s, tw, 19.0, 700, ink.t(0.9 * fade));
            pen.fitted("Play a song to import lyrics for it. Saved syncs can still be removed below.", tx, r.y + 56.0 * s, tw, 13.0, 500, ink.t(0.55 * fade));
        }
    }
    let focused = d.selected == 0 && ui.keyboard;
    primary(ui, pen, button, label, Icon::PLUS, has_track, focused, "lib-import", ink, fade);
    ui.hits.push((button, Hit::Target(Target::Row(0))));
}

#[allow(clippy::too_many_arguments)]
fn primary(ui: &mut Ui, pen: &mut Pen, r: Rect, label: &str, icon: Icon, strong: bool, focused: bool, tag: &str, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let hot = ui.hover(tag, 0, r);
    let down = ui.press(tag, 0, r);
    let ring = ui.motion.toward(motion::key(tag, 1), focused, motion::FADE, motion::FADE, EASE_OUT);
    if ring > 0.0 {
        let o = r.inset(-4.0 * s);
        pen.panel(o, &Panel { stroke: ink.a(0.75), border: 2.0 * s, ..Panel::flat([0.0; 4], o.h / 2.0) }.faded(ring * fade));
    }
    let b = r.scale_about_center(1.0 - 0.03 * down);
    let (look, on) = if strong {
        let p = Panel {
            shadow: (6.0 + 8.0 * hot - 4.0 * down) * s,
            shadow_alpha: 0.28,
            inset: 0.5 * down,
            ..ink.gloss(ink.a(0.86 + 0.1 * hot - 0.08 * down), b.h / 2.0, s)
        };
        (p, ink.on_accent(fade))
    } else {
        (ink.button(b.h / 2.0, s, hot, down), ink.t(0.92 * fade))
    };
    pen.panel(b, &look.faded(fade));
    let lw = pen.measure(label, 14.0, 600);
    let lx = b.x + (b.w - lw - 24.0 * s) / 2.0;
    let cy = b.y + b.h / 2.0;
    pen.icon(icon, lx + 8.0 * s, cy, 17.0, on);
    pen.label_mid(label, lx + 24.0 * s, cy, 14.0, 600, on);
}

fn empty(pen: &mut Pen, grid: Rect, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cx = grid.x + grid.w / 2.0;
    let cy = grid.y + (grid.h * 0.42).min(170.0 * s);
    let lens = Rect::new(cx - 32.0 * s, cy - 64.0 * s, 64.0 * s, 64.0 * s);
    pen.panel(lens, &ink.lens(lens.w / 2.0, s).faded(fade));
    pen.icon(Icon::LIBRARY, cx, lens.y + lens.h / 2.0, 26.0, ink.t(0.7 * fade));
    pen.label_mid_center("No saved syncs yet", cx, cy + 26.0 * s, 17.0, 700, ink.t(0.92 * fade));
    let w = (grid.w - 40.0 * s).min(440.0 * s);
    pen.paragraph(
        "Lyrics you import are kept here, ready to use whenever the song comes back on.",
        Rect::new(cx - w / 2.0, cy + 44.0 * s, w, 60.0 * s),
        13.0,
        500,
        ink.t(0.55 * fade),
        TextAlign::Center,
    );
}

fn status(pen: &mut Pen, app: &App, d: &LibraryDialog, foot: Rect, max: f32, ink: &Ink, fade: f32) -> bool {
    let s = pen.scale;
    let cy = foot.y + foot.h / 2.0;
    let (text, color): (String, Color) = if let Some(b) = &d.busy {
        let pulse = 0.5 + 0.5 * (app.wall() * 6.0).sin() as f32;
        let dot = 8.0 * s;
        pen.fill(Rect::new(foot.x + 9.0 * s - dot / 2.0, cy - dot / 2.0, dot, dot), ink.a((0.45 + 0.55 * pulse) * fade), dot / 2.0);
        (format!("{b}…"), ink.t(0.82 * fade))
    } else if let Some(e) = &d.error {
        pen.icon(ALERT, foot.x + 9.0 * s, cy, 16.0, ink.a(fade));
        (e.clone(), ink.t(0.95 * fade))
    } else if let Some(n) = &d.notice {
        pen.icon(DONE, foot.x + 9.0 * s, cy, 16.0, ink.a(fade));
        (n.clone(), ink.t(0.82 * fade))
    } else {
        return false;
    };
    pen.fitted_mid(&text, foot.x + 26.0 * s, cy, max - 26.0 * s, 13.0, 600, color);
    true
}

#[allow(clippy::too_many_arguments)]
fn import_page(ui: &mut Ui, pen: &mut Pen, app: &App, d: &LibraryDialog, body: Rect, foot: Rect, ink: &Ink, fade: f32) -> bool {
    let s = pen.scale;
    let back = Rect::new(body.x - 6.0 * s, body.y - 4.0 * s, 36.0 * s, 36.0 * s);
    let hot = ui.hover("lib-back", 0, back);
    let down = ui.press("lib-back", 0, back);
    pen.panel(back.scale_about_center(1.0 - 0.05 * down), &ink.button(back.w / 2.0, s, hot, down).faded(fade));
    pen.icon(Icon::CHEVRON_LEFT, back.x + back.w / 2.0 - 1.0 * s, back.y + back.h / 2.0, 18.0, ink.t((0.8 + 0.2 * hot) * fade));
    ui.hits.push((back, Hit::Target(Target::Back)));
    ui.tip(back, "Back to the library");
    let bc = back.y + back.h / 2.0;
    let hx = back.right() + 14.0 * s;
    pen.label_mid("Library", hx, bc - 11.0 * s, 12.5, 500, ink.t(0.5 * fade));
    let hw = pen.label_mid("Import lyrics", hx, bc + 8.0 * s, 20.0, 700, ink.t(0.96 * fade));
    if let Some((q, _)) = &d.track {
        let x = hx + hw + 32.0 * s;
        let song = if q.artists.is_empty() { q.title.clone() } else { format!("{} — {}", q.title, q.artist_line()) };
        let max = body.right() - x - pen.measure("For ", 13.0, 500);
        let shown = pen.fit(&song, 13.0, 600, max);
        let sw = pen.measure(&shown, 13.0, 600);
        let right = body.right();
        pen.label_mid_right(&shown, right, bc + 8.0 * s, 13.0, 600, ink.t(0.85 * fade));
        pen.label_mid_right("For ", right - sw, bc + 8.0 * s, 13.0, 500, ink.t(0.5 * fade));
    }

    let rows = d.rows();
    let form: Vec<(usize, Row)> = rows.iter().copied().enumerate().filter(|(_, r)| *r != Row::Import).collect();
    let import_at = rows.iter().position(|r| *r == Row::Import).unwrap_or(rows.len().saturating_sub(1));
    let list = Rect::new(body.x, body.y + 58.0 * s, body.w, body.bottom() - body.y - 58.0 * s);
    let control_w = (360.0 * s).min(list.w * 0.46);
    let text_w = list.w - control_w - 60.0 * s;
    let mut boxes = Vec::with_capacity(form.len());
    let mut y = 0.0;
    for (i, row) in &form {
        let desc = row_desc(app, d, *row, *i == d.selected);
        let desc_h = pen.shape(&desc, 12.5, 500, Some(text_w), TextAlign::Left).height;
        let h = ((14.0 + 21.0) * s + desc_h + 4.0 * s + 14.0 * s).max(64.0 * s);
        boxes.push(RowBox { y, h, desc_h });
        y += h;
    }
    let total = y;
    let sel_box = form.iter().zip(&boxes).find(|((i, _), _)| *i == d.selected).map(|(_, b)| (b.y, b.h));
    let key = motion::key("library-form", 0);
    if ui.keyboard
        && let Some((top, h)) = sel_box
    {
        ui.scroll.reveal(key, top, top + h, list.h);
    }
    let off = ui.scroll.view(key, list, total + 4.0 * s);
    let keep = ui.hits.len();
    pen.clip = [list.x - 2.0 * s, list.y, list.right() + 2.0 * s, list.bottom()];
    let card = Rect::new(list.x, list.y - off, list.w, total);
    pen.panel(card, &ink.pane(18.0 * s, s, 0.0).faded(fade));
    if let Some((top, h)) = sel_box {
        let gy = ui.motion.glide(motion::key("lib-sel-y", 0), top, false);
        let gh = ui.motion.glide(motion::key("lib-sel-h", 0), h, false);
        if ui.focus > 0.0 {
            let r = Rect::new(card.x + 4.0 * s, card.y + gy + 4.0 * s, card.w - 8.0 * s, gh - 8.0 * s);
            pen.panel(r, &ink.tinted(14.0 * s, s, 0.0).faded(ui.focus * fade));
        }
    }
    for (n, ((i, row), b)) in form.iter().zip(&boxes).enumerate() {
        let r = Rect::new(card.x, card.y + b.y, card.w, b.h);
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        if n > 0 {
            pen.fill(Rect::new(r.x + 18.0 * s, r.y, r.w - 36.0 * s, s.max(1.0)), ink.t(0.06 * fade), 0.0);
        }
        let clickable = matches!(row, Row::Temporary | Row::Watch | Row::Location);
        let visible = Rect::new(r.x, r.y.max(list.y), r.w, (r.bottom().min(list.bottom()) - r.y.max(list.y)).max(0.0));
        let selected = *i == d.selected;
        if clickable {
            let hot = ui.hover("lib-row", *i, visible);
            let dim = if selected { 1.0 - ui.focus } else { 1.0 };
            if hot > 0.0 && dim > 0.0 {
                let down = ui.press("lib-row", *i, visible);
                let pane = Rect::new(r.x + 4.0 * s, r.y + 4.0 * s, r.w - 8.0 * s, r.h - 8.0 * s).scale_about_center(1.0 - 0.006 * down);
                pen.panel(pane, &Panel { inset: 0.35 * down, ..ink.pane(14.0 * s, s, 0.0) }.faded(hot * dim * fade));
            }
            ui.hits.push((visible, Hit::Target(Target::Row(*i))));
        }
        let focused = selected && ui.keyboard;
        let lx = r.x + 20.0 * s;
        let label_y = r.y + 14.0 * s;
        pen.fitted(row_label(d, *row), lx, label_y, text_w, 15.0, if focused { 600 } else { 500 }, ink.t((if focused { 0.97 } else { 0.88 }) * fade));
        let desc = row_desc(app, d, *row, selected);
        let accent = selected && d.editing.is_some();
        pen.paragraph(&desc, Rect::new(lx, label_y + 23.0 * s, text_w, b.desc_h), 12.5, 500, if accent { ink.a(0.95 * fade) } else { ink.t(0.58 * fade) }, TextAlign::Left);
        let ctl = Rect::new(r.right() - 20.0 * s - control_w, r.y, control_w, r.h);
        let cy = r.y + r.h / 2.0;
        match row {
            Row::Temporary | Row::Watch => {
                let on = if *row == Row::Temporary { d.form.temporary } else { d.form.watch };
                let sw = Rect::new(ctl.right() - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
                switch(ui, pen, sw, on, motion::key("lib-switch", *i), ink, fade);
                ui.hits.push((sw, Hit::Target(Target::Row(*i))));
            }
            Row::Source => source_picker(ui, pen, d, *i, ctl, cy, ink, fade),
            Row::Location => field(ui, pen, d, *i, ctl, cy, ink, fade),
            Row::Format => {
                let value = d.form.format.map(|f| f.label().to_string()).unwrap_or_else(|| "Auto".into());
                let token = d.form.format.and_then(|f| Format::ALL.iter().position(|x| *x == f)).map_or(0, |p| p as i64 + 1);
                stepper(ui, pen, &value, token, *i, ctl, cy, ink, fade);
            }
            Row::Import | Row::Add | Row::Entry(_) => {}
        }
    }
    pen.clip = NO_CLIP;
    ui.clip_hits(keep, list);
    ui.scroll.indicator(pen, key, list, list.right() + 8.0 * s, ink, fade);

    let label = match &d.busy {
        Some(_) => "Importing",
        None => "Import",
    };
    let bw = pen.measure(label, 14.0, 600) + 64.0 * s;
    let button = Rect::new(foot.right() - bw, foot.y + foot.h / 2.0 - 21.0 * s, bw, 42.0 * s);
    let focused = d.selected == import_at && ui.keyboard;
    primary(ui, pen, button, label, IMPORT, d.busy.is_none(), focused, "lib-do-import", ink, fade);
    ui.hits.push((button, Hit::Target(Target::Row(import_at))));
    let room = button.x - foot.x - 20.0 * s;
    if !status(pen, app, d, foot, room, ink, fade) {
        let note = import_note(app, d);
        pen.fitted_mid(&note, foot.x + 2.0 * s, foot.y + foot.h / 2.0, room, 13.0, 500, ink.t(0.55 * fade));
    }
    false
}

fn row_label(d: &LibraryDialog, row: Row) -> &'static str {
    match row {
        Row::Temporary => "Temporary",
        Row::Source => "Source",
        Row::Location if d.form.source == SourceKind::Url => "Address",
        Row::Location => "File",
        Row::Watch => "Check for changes",
        Row::Format => "Format",
        Row::Import | Row::Add | Row::Entry(_) => "",
    }
}

fn row_desc(app: &App, d: &LibraryDialog, row: Row, selected: bool) -> String {
    if selected && d.editing.is_some() {
        return "Type or paste, then press Enter to save.".into();
    }
    let url = d.form.source == SourceKind::Url;
    match row {
        Row::Temporary => "Show the lyrics now without saving them. They are forgotten when the song changes or Rhylo closes.".into(),
        Row::Source => "Load the lyrics from a file on this computer, the clipboard or a web address.".into(),
        Row::Location if url => "An http:// or https:// address that returns a lyrics file.".into(),
        Row::Location if d.start_dir.is_some() => "Path to the lyrics file, starting in your default sync folder. ~ is your home folder.".into(),
        Row::Location => "Path to the lyrics file; ~ is your home folder. Set a default folder in Settings → Providers → Local library.".into(),
        Row::Watch => format!(
            "Read the {} again every time these lyrics load, so later edits show up. Off keeps the copy saved in {}.",
            if url { "address" } else { "file" },
            app.library.dir().display()
        ),
        Row::Format => "Auto detects LRC, TTML, SRT, WebVTT, ASS/SSA, SBV, SAMI, JSON and plain text. Pick one if it guesses wrong.".into(),
        Row::Import | Row::Add | Row::Entry(_) => String::new(),
    }
}

fn import_note(app: &App, d: &LibraryDialog) -> String {
    let base = if d.form.temporary { "Shows the lyrics now without saving them" } else { "Saves a copy in your library" };
    let extra = draw::library_form_row(app, d, Row::Import, false).map(|(_, v, _)| v).unwrap_or_default();
    if d.form.source == SourceKind::Clipboard && !extra.is_empty() {
        let mut c = extra.chars();
        let extra = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
        return format!("{extra} · {}", base.to_lowercase());
    }
    base.into()
}

#[allow(clippy::too_many_arguments)]
fn source_picker(ui: &mut Ui, pen: &mut Pen, d: &LibraryDialog, row: usize, ctl: Rect, cy: f32, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let options = [(SourceKind::File, "File", FILE), (SourceKind::Clipboard, "Clipboard", CLIPBOARD), (SourceKind::Url, "URL", LINK)];
    let cur = options.iter().position(|(k, _, _)| *k == d.form.source).unwrap_or(0);
    let widths: Vec<f32> = options.iter().map(|(_, l, _)| pen.measure(l, 13.0, 600) + 50.0 * s).collect();
    let total: f32 = widths.iter().sum::<f32>() + 8.0 * s;
    let r = Rect::new(ctl.right() - total, cy - 18.0 * s, total, 36.0 * s);
    pen.panel(r, &ink.well(r.h / 2.0, s).faded(fade));
    let mut spans = Vec::with_capacity(options.len());
    let mut x = r.x + 4.0 * s;
    for w in &widths {
        spans.push((x, *w));
        x += w;
    }
    let (sx, sw) = spans[cur];
    let px = ui.motion.glide(motion::key("lib-source-x", 0), sx - r.x, false);
    let pw = ui.motion.glide(motion::key("lib-source-w", 0), sw, false);
    let kh = r.h - 8.0 * s;
    pen.panel(Rect::new(r.x + px, r.y + 4.0 * s, pw, kh), &Panel { shadow: 6.0 * s, shadow_alpha: 0.25, ..ink.gloss(ink.a(0.88), kh / 2.0, s) }.faded(fade));
    for (j, ((_, label, icon), (x, w))) in options.iter().zip(spans).enumerate() {
        let seg = Rect::new(x, r.y, w, r.h);
        let hot = ui.hover("lib-source", j, seg);
        let lit = ui.motion.latch(motion::key("lib-source-on", j), j == cur, motion::FADE, motion::FADE, motion::EASE);
        let color = mix_color(ink.t((0.62 + 0.33 * hot) * fade), ink.on_accent(fade), lit);
        let lw = pen.measure(label, 13.0, 600);
        let lx = x + (w - lw - 22.0 * s) / 2.0;
        pen.icon(*icon, lx + 7.0 * s, cy, 15.0, color);
        pen.label_mid(label, lx + 22.0 * s, cy, 13.0, 600, color);
        if j != cur {
            let code = if j == (cur + 1) % options.len() { KeyCode::Right } else { KeyCode::Left };
            ui.hits.push((seg, Hit::RowKey(row, code)));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn field(ui: &mut Ui, pen: &mut Pen, d: &LibraryDialog, row: usize, ctl: Rect, cy: f32, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let r = Rect::new(ctl.x, cy - 18.0 * s, ctl.w, 36.0 * s);
    let editing = d.selected == row && d.editing.is_some();
    let focus = ui.motion.hover(motion::key("lib-field-focus", 0), editing);
    let hot = ui.hover("lib-field", 0, r);
    let well = ink.well(10.0 * s, s);
    pen.panel(r, &Panel {
        fill: ink.t(0.05 + 0.03 * hot),
        border: (1.0 + focus) * s,
        stroke: mix_color(well.stroke, ink.a(0.9), focus),
        rim: 1.0 - focus,
        ..well
    }.faded(fade));
    let icon = if d.form.source == SourceKind::Url { LINK } else { FILE };
    pen.icon(icon, r.x + 18.0 * s, cy, 15.0, ink.t((0.45 + 0.3 * focus) * fade));
    let tx = r.x + 34.0 * s;
    let max = r.right() - 12.0 * s - tx;
    let (text, dim) = match &d.editing {
        Some(buf) if editing => (buf.text().to_string(), false),
        _ => match d.location() {
            "" if d.form.source == SourceKind::Url => ("https://example.com/song.ttml".to_string(), true),
            "" => ("~/Music/lyrics/song.lrc".to_string(), true),
            loc => (loc.to_string(), false),
        },
    };
    let shown = if editing { tail(pen, &text, max - 6.0 * s) } else { pen.fit(&text, 13.5, 500, max) };
    let w = pen.label_mid(&shown, tx, cy, 13.5, 500, if dim { ink.t(0.36 * fade) } else { ink.t(0.92 * fade) });
    if editing {
        pen.fill(Rect::new(tx + w + 2.0 * s, cy - 9.0 * s, 2.0 * s, 18.0 * s), ink.a(fade), 1.0 * s);
    }
    ui.hits.push((r, Hit::Target(Target::Row(row))));
    ui.fields.push(r);
}

fn tail(pen: &mut Pen, s: &str, max: f32) -> String {
    if pen.measure(s, 13.5, 500) <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        let candidate = format!("…{}", chars[mid..].iter().collect::<String>());
        if pen.measure(&candidate, 13.5, 500) <= max {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    format!("…{}", chars[lo..].iter().collect::<String>())
}

#[allow(clippy::too_many_arguments)]
fn stepper(ui: &mut Ui, pen: &mut Pen, value: &str, token: i64, row: usize, ctl: Rect, cy: f32, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let w = (pen.measure(value, 13.0, 600) + 88.0 * s).clamp(160.0 * s, ctl.w);
    let r = Rect::new(ctl.right() - w, cy - 18.0 * s, w, 36.0 * s);
    pen.panel(r, &ink.well(r.h / 2.0, s).faded(fade));
    let (k, dir) = ui.motion.enter(motion::key("lib-format", 0), token, motion::POP_IN * 1.4);
    let mark = pen.layer.mark();
    let shown = pen.fit(value, 13.0, 600, w - 76.0 * s);
    pen.label_mid_center(&shown, r.x + r.w / 2.0, cy, 13.0, 600, ink.t(0.92 * fade));
    pen.layer.fade(mark, k);
    pen.layer.slide(mark, ((1.0 - k) * dir.signum() * 6.0 * s, 0.0));
    for (j, (icon, code)) in [(Icon::CHEVRON_LEFT, KeyCode::Left), (Icon::CHEVRON_RIGHT, KeyCode::Right)].into_iter().enumerate() {
        let b = if j == 0 { Rect::new(r.x, r.y, 34.0 * s, r.h) } else { Rect::new(r.right() - 34.0 * s, r.y, 34.0 * s, r.h) };
        let hot = ui.hover("lib-step", j, b);
        let down = ui.press("lib-step", j, b);
        if hot > 0.0 {
            let p = b.inset(3.0 * s).scale_about_center(1.0 - 0.08 * down);
            pen.panel(p, &ink.button(p.h / 2.0, s, 1.0, down).faded(hot * fade));
        }
        pen.icon(icon, b.x + b.w / 2.0, cy, 16.0, ink.t((0.6 + 0.35 * hot) * fade));
        ui.hits.push((b, Hit::RowKey(row, code)));
        ui.tip(b, if j == 0 { "Previous format" } else { "Next format" });
    }
}
