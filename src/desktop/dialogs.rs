use super::icons::Icon;
use super::paint::{Color, Panel, Pen, Rect, TextAlign, with_alpha};
use super::ui::{Ctx, Hit, Ink, Ui};
use crate::app::{App, LyricsState, Overlay, SyncRow};
use crate::providers::{ordered_ids, provider_name};
use crate::ui::draw::{self, Target};
use crate::ui::keys::{HELP, RENDERER_KEY};
use crate::ui::library::View as LibView;
use crate::ui::onboarding::{self, Tone};

const ROW: f32 = 40.0;

struct Frame {
    inner: Rect,
    fade: f32,
}

fn modal(ui: &mut Ui, pen: &mut Pen, full: Rect, (w, h): (f32, f32), title: &str, ink: &Ink, open: f32) -> Frame {
    let s = pen.scale;
    let w = w.min(full.w - 32.0 * s);
    let h = h.min(full.h - 32.0 * s);
    let k = open.clamp(0.0, 1.2);
    let fade = k.min(1.0);
    let r = full.centered(w, h).scale_about_center(0.955 + 0.045 * k);
    let r = Rect::new(r.x, r.y + (1.0 - fade) * 14.0 * s, r.w, r.h);
    pen.panel(r, &Panel {
        fill: [0.07, 0.07, 0.1, 0.42 * fade],
        stroke: with_alpha(ink.stroke, fade),
        shadow_alpha: 0.38 * fade,
        glass: fade,
        ..ink.panel(24.0 * s, s)
    });
    ui.modal_rect = Some(r);
    ui.hits.push((r, Hit::Modal));
    let pad = 28.0 * s;
    pen.label(title, r.x + pad, r.y + 22.0 * s, 20.0, 700, ink.t(0.96 * fade));
    let close = Rect::new(r.right() - 22.0 * s - 32.0 * s, r.y + 18.0 * s, 32.0 * s, 32.0 * s);
    let hot = ui.cursor.is_some_and(|(x, y)| close.contains(x, y));
    if hot {
        pen.fill(close, ink.t(0.1 * fade), close.w / 2.0);
    }
    pen.icon(Icon::CLOSE, close.x + close.w / 2.0, close.y + close.h / 2.0, 18.0, ink.t((if hot { 0.95 } else { 0.55 }) * fade));
    ui.hits.push((close, Hit::Close));
    Frame {
        inner: Rect::new(r.x + pad, r.y + 64.0 * s, r.w - pad * 2.0, r.h - 64.0 * s - 20.0 * s),
        fade,
    }
}

struct RowLook<'a> {
    label: &'a str,
    value: &'a str,
    selected: bool,
    arrows: bool,
    strong: bool,
    check: bool,
    dim_label: bool,
    fade: f32,
}

fn row(ui: &mut Ui, pen: &mut Pen, r: Rect, look: RowLook, ink: &Ink, ctx: &Ctx, hit: Hit) {
    let s = pen.scale;
    let fade = look.fade;
    let hot = ctx.cursor.is_some_and(|(x, y)| r.contains(x, y));
    if look.selected {
        pen.fill(r, ink.a(0.2 * fade), 10.0 * s);
    } else if hot {
        pen.fill(r, ink.t(0.06 * fade), 10.0 * s);
    }
    let ty = r.y + (r.h - 18.0 * s) / 2.0 - 1.0 * s;
    let mut lx = r.x + 14.0 * s;
    if look.check {
        pen.icon(Icon::CHECK, lx + 8.0 * s, r.y + r.h / 2.0, 16.0, ink.a(fade));
    }
    if look.check || look.strong {
        lx += 22.0 * s;
    }
    let weight = if look.strong || look.selected { 600 } else { 500 };
    let label_alpha = if look.dim_label { 0.55 } else if look.selected { 1.0 } else { 0.82 };
    let value_w = if look.value.is_empty() { 0.0 } else { pen.measure(look.value, 14.0, 600).min(r.w * 0.55) };
    let arrow_w = if look.arrows { 26.0 * s } else { 0.0 };
    let label_max = r.w - (lx - r.x) - value_w - arrow_w * 2.0 - 28.0 * s;
    pen.fitted(look.label, lx, ty, label_max.max(40.0 * s), 15.0, weight, ink.t(label_alpha * fade));
    if !look.value.is_empty() {
        let right = r.right() - 14.0 * s - arrow_w;
        let shown = pen.fit(look.value, 14.0, 600, r.w * 0.55);
        let color = if look.selected { ink.a(fade) } else { ink.t(0.6 * fade) };
        let vw = pen.label_right(&shown, right, ty + 1.0 * s, 14.0, 600, color);
        if look.arrows {
            let left_hit = Rect::new(right - vw - arrow_w - 6.0 * s, r.y, arrow_w + 6.0 * s, r.h);
            let right_hit = Rect::new(right, r.y, arrow_w + 10.0 * s, r.h);
            pen.icon(Icon::CHEVRON_LEFT, left_hit.x + left_hit.w / 2.0, r.y + r.h / 2.0, 16.0, ink.a(fade));
            pen.icon(Icon::CHEVRON_RIGHT, right_hit.x + right_hit.w / 2.0 - 4.0 * s, r.y + r.h / 2.0, 16.0, ink.a(fade));
            ui.hits.push((r, hit.clone()));
            let wrap = |t: Target| match hit {
                Hit::Guide(_) => Hit::Guide(t),
                _ => Hit::Target(t),
            };
            ui.hits.push((left_hit, wrap(Target::Decrease)));
            ui.hits.push((right_hit, wrap(Target::Increase)));
            return;
        }
    }
    ui.hits.push((r, hit));
}

fn window(selected: usize, total: usize, visible: usize) -> usize {
    if total <= visible {
        return 0;
    }
    selected.saturating_sub(visible.saturating_sub(2)).min(total - visible)
}

fn footer(pen: &mut Pen, f: &Frame, text: &str, ink: &Ink) {
    let s = pen.scale;
    pen.fitted(text, f.inner.x, f.inner.bottom() - 16.0 * s, f.inner.w, 12.5, 500, ink.t(0.45 * f.fade));
}

pub fn overlay(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, ctx: &Ctx, open: f32) -> bool {
    match &app.overlay {
        Overlay::None => {
            ui.modal_rect = None;
            false
        }
        Overlay::Help => help(ui, pen, full, ink, ctx, open),
        Overlay::Settings(_) => settings_dialog(ui, pen, app, full, ink, ctx, open),
        Overlay::Players { .. } => players(ui, pen, app, full, ink, ctx, open),
        Overlay::Syncs(_) => syncs(ui, pen, app, full, ink, ctx, open),
        Overlay::Library(_) => library(ui, pen, app, full, ink, ctx, open),
    }
}

fn help(ui: &mut Ui, pen: &mut Pen, full: Rect, ink: &Ink, ctx: &Ctx, open: f32) -> bool {
    let s = pen.scale;
    let f = modal(ui, pen, full, (880.0 * s, 680.0 * s), "Keys", ink, open);
    let col_w = (f.inner.w - 32.0 * s) / 2.0;
    let line = 22.0 * s;
    let mut columns = [f.inner.y, f.inner.y];
    for (gi, g) in HELP.iter().enumerate() {
        let c = if gi < 2 { 0 } else { 1 };
        let x = f.inner.x + c as f32 * (col_w + 32.0 * s);
        let mut y = columns[c];
        pen.label(g.title, x, y, 13.0, 700, ink.a(f.fade));
        y += line + 2.0 * s;
        for b in g.bindings {
            if b.keys == RENDERER_KEY || b.keys == "v" {
                continue;
            }
            let desc = match b.keys {
                "Mouse" => "Click to select, again to open; wheel scrolls; click outside closes",
                "Esc" => "Settings (or close a dialog)",
                _ => b.desc,
            };
            pen.fitted(b.keys, x, y, 108.0 * s, 13.0, 700, ink.t(0.95 * f.fade));
            pen.fitted(desc, x + 112.0 * s, y, col_w - 112.0 * s, 13.0, 500, ink.t(0.7 * f.fade));
            y += line;
        }
        if g.title == "View" {
            pen.label("F11", x, y, 13.0, 700, ink.t(0.95 * f.fade));
            pen.label("Fullscreen", x + 112.0 * s, y, 13.0, 500, ink.t(0.7 * f.fade));
            y += line;
            pen.label("Ctrl-V", x, y, 13.0, 700, ink.t(0.95 * f.fade));
            pen.label("Paste into the field you are editing", x + 112.0 * s, y, 13.0, 500, ink.t(0.7 * f.fade));
            y += line;
            pen.label("Drop a file", x, y, 13.0, 700, ink.t(0.95 * f.fade));
            pen.label("Import a lyrics file into the library", x + 112.0 * s, y, 13.0, 500, ink.t(0.7 * f.fade));
            y += line;
        }
        columns[c] = y + 14.0 * s;
    }
    footer(
        pen,
        &f,
        "Rhylo is unofficial and not affiliated with Spicy Lyrics, lrc.red, Better Lyrics, lrcmux or LRCLIB. Any key closes this.",
        ink,
    );
    let _ = ctx;
    false
}

fn settings_dialog(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, ctx: &Ctx, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Settings(state) = &app.overlay else { return false };
    let f = modal(ui, pen, full, (980.0 * s, 700.0 * s), "Settings", ink, open);
    let secs = state.sections(&app.cfg);
    let section = state.section.min(secs.len() - 1);
    let items = state.items(&app.cfg);
    let selected = state.item.min(items.len().saturating_sub(1));
    let nav_w = 178.0 * s;
    let nav_row = 34.0 * s;
    for (i, sec) in secs.iter().enumerate() {
        let r = Rect::new(f.inner.x - 8.0 * s, f.inner.y + i as f32 * nav_row, nav_w, nav_row - 4.0 * s);
        let hot = ctx.cursor.is_some_and(|(x, y)| r.contains(x, y));
        if i == section {
            pen.fill(r, ink.a(0.22 * f.fade), 9.0 * s);
        } else if hot {
            pen.fill(r, ink.t(0.06 * f.fade), 9.0 * s);
        }
        let color = if i == section { ink.t(f.fade) } else { ink.t(0.62 * f.fade) };
        pen.icon(Icon::section(sec.title), r.x + 22.0 * s, r.y + r.h / 2.0, 16.0, if i == section { ink.a(f.fade) } else { color });
        pen.label(sec.title, r.x + 40.0 * s, r.y + (r.h - 17.0 * s) / 2.0, 14.0, if i == section { 700 } else { 500 }, color);
        ui.hits.push((r, Hit::Target(Target::Section(i))));
    }
    let body = Rect::new(f.inner.x + nav_w + 18.0 * s, f.inner.y, f.inner.w - nav_w - 18.0 * s, f.inner.h);
    let mut list_top = body.y;
    if let Some(id) = &state.page {
        let crumb = format!("Providers / {}", provider_name(id));
        pen.icon(Icon::CHEVRON_LEFT, body.x + 10.0 * s, body.y + 13.0 * s, 16.0, ink.a(f.fade));
        let w = pen.label(&crumb, body.x + 22.0 * s, body.y + 4.0 * s, 14.0, 700, ink.a(f.fade)) + 22.0 * s;
        ui.hits.push((Rect::new(body.x, body.y, w + 12.0 * s, 28.0 * s), Hit::Target(Target::Back)));
        list_top += 38.0 * s;
    }
    let desc_text = draw::settings_desc(app, state, &items, selected);
    let desc_h = pen.shape(&desc_text, 13.5, 500, Some(body.w), TextAlign::Left).height.max(54.0 * s);
    let list = Rect::new(body.x, list_top, body.w, body.bottom() - list_top - desc_h - 46.0 * s);
    let row_h = ROW * s;
    let visible = ((list.h / row_h).floor() as usize).max(1);
    let first = window(selected, items.len(), visible);
    for (i, it) in items.iter().enumerate().skip(first).take(visible) {
        let r = Rect::new(list.x, list.y + (i - first) as f32 * row_h, list.w, row_h - 4.0 * s);
        let (value, arrows) = draw::settings_value(app, state, it, i == selected);
        let locked = crate::overrides::item_lock(it).is_some();
        if locked {
            let vw = pen.measure(&value, 14.0, 600);
            let lx = r.right() - 14.0 * s - vw - 18.0 * s - if arrows { 26.0 * s } else { 0.0 };
            pen.icon(Icon::LOCK, lx, r.y + r.h / 2.0, 14.0, ink.t(0.5 * f.fade));
        }
        row(
            ui,
            pen,
            r,
            RowLook {
                label: &it.label,
                value: &value,
                selected: i == selected,
                arrows,
                strong: false,
                check: false,
                dim_label: false,
                fade: f.fade,
            },
            ink,
            ctx,
            Hit::Target(Target::Row(i)),
        );
    }
    if items.len() > visible {
        let track = Rect::new(list.right() + 6.0 * s, list.y, 3.0 * s, list.h);
        pen.fill(track, ink.t(0.08 * f.fade), 2.0 * s);
        let frac = visible as f32 / items.len() as f32;
        let top = first as f32 / items.len() as f32;
        pen.fill(Rect::new(track.x, track.y + track.h * top, track.w, track.h * frac), ink.t(0.4 * f.fade), 2.0 * s);
    }
    let desc_rect = Rect::new(body.x + 4.0 * s, list.bottom() + 12.0 * s, body.w - 8.0 * s, desc_h);
    pen.paragraph(&desc_text, desc_rect, 13.5, 500, ink.t(0.68 * f.fade), TextAlign::Left);
    footer(pen, &f, draw::settings_hint(state, section), ink);
    false
}

fn players(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, ctx: &Ctx, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Players { selected } = &app.overlay else { return false };
    let selected = *selected;
    let rows = draw::player_rows(app);
    let h = (rows.len().max(2) as f32 * ROW + 150.0) * s;
    let f = modal(ui, pen, full, (760.0 * s, h), "Players", ink, open);
    for (i, p) in rows.iter().enumerate() {
        let r = Rect::new(f.inner.x - 6.0 * s, f.inner.y + i as f32 * ROW * s, f.inner.w + 12.0 * s, ROW * s - 4.0 * s);
        let label = format!("{}{}", p.name, if p.following { "  · following" } else { "" });
        row(
            ui,
            pen,
            r,
            RowLook {
                label: &label,
                value: &p.detail,
                selected: i == selected,
                arrows: false,
                strong: true,
                check: p.chosen,
                dim_label: false,
                fade: f.fade,
            },
            ink,
            ctx,
            Hit::Target(Target::Row(i)),
        );
    }
    if app.players.is_empty() {
        pen.label("No MPRIS players are running.", f.inner.x + 8.0 * s, f.inner.y + ROW * s + 8.0 * s, 14.0, 500, ink.t(0.5 * f.fade));
    }
    footer(pen, &f, "Enter or click twice to follow · Esc close", ink);
    false
}

fn syncs(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, ctx: &Ctx, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Syncs(picker) = &app.overlay else { return false };
    let f = modal(ui, pen, full, (1000.0 * s, 760.0 * s), "Choose a sync", ink, open);
    let order = ordered_ids(&app.cfg);
    let rows = picker.rows(&order);
    let current = match &app.lyrics {
        LyricsState::Ready { resolution, .. } => Some((resolution.candidate.provider.clone(), resolution.candidate.id.clone(), resolution.manual)),
        _ => None,
    };
    let track_len = app.track.as_ref().and_then(|t| t.length);
    let list = Rect::new(f.inner.x - 6.0 * s, f.inner.y, f.inner.w + 12.0 * s, f.inner.h - 56.0 * s);
    let row_h = 38.0 * s;
    let visible = ((list.h / row_h).floor() as usize).max(1);
    let first = window(picker.selected, rows.len(), visible);
    for (i, r) in rows.iter().enumerate().skip(first).take(visible) {
        let rect = Rect::new(list.x, list.y + (i - first) as f32 * row_h, list.w, row_h - 4.0 * s);
        match r {
            SyncRow::Auto => {
                let auto_on = current.as_ref().is_none_or(|c| !c.2);
                row(
                    ui,
                    pen,
                    rect,
                    RowLook {
                        label: "Automatic · best match from the provider priority",
                        value: "",
                        selected: i == picker.selected,
                        arrows: false,
                        strong: true,
                        check: auto_on,
                        dim_label: false,
                        fade: f.fade,
                    },
                    ink,
                    ctx,
                    Hit::Target(Target::Row(i)),
                );
            }
            SyncRow::Header { provider, status } => {
                let y = rect.y + rect.h - 20.0 * s;
                let w = pen.label(provider_name(provider), rect.x + 14.0 * s, y, 13.0, 700, ink.a(f.fade));
                if let Some(st) = status {
                    pen.fitted(st, rect.x + 28.0 * s + w, y, rect.w - w - 40.0 * s, 12.5, 500, ink.t(0.48 * f.fade));
                }
            }
            SyncRow::Candidate(c) => {
                let chosen = current.as_ref().is_some_and(|(p, id, _)| *p == c.provider && *id == c.id);
                let (main, meta) = draw::candidate_text(c, track_len);
                row(
                    ui,
                    pen,
                    rect,
                    RowLook {
                        label: &main,
                        value: &meta,
                        selected: i == picker.selected,
                        arrows: false,
                        strong: true,
                        check: chosen,
                        dim_label: false,
                        fade: f.fade,
                    },
                    ink,
                    ctx,
                    Hit::Target(Target::Row(i)),
                );
            }
        }
    }
    let status = draw::sync_status(app, picker);
    let busy = !picker.pending.is_empty() || picker.applying.is_some();
    pen.fitted(&status, f.inner.x, f.inner.bottom() - 40.0 * s, f.inner.w, 13.5, 600, ink.t(0.75 * f.fade));
    footer(pen, &f, "Enter or click twice to use this sync · Tab next provider · r search again · Esc close", ink);
    busy
}

fn library(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, ctx: &Ctx, open: f32) -> bool {
    let s = pen.scale;
    let f = modal(ui, pen, full, (1040.0 * s, 760.0 * s), "Local library", ink, open);
    let card_w = 300.0 * s;
    let gap = 12.0 * s;
    let cols = (((f.inner.w + gap) / (card_w + gap)).floor() as usize).max(1);
    app.ui.columns = cols;
    let Overlay::Library(d) = &app.overlay else { return false };
    let (title, state) = draw::library_head(app, d);
    let mut y = f.inner.y;
    if d.track.is_some() {
        let w = pen.label("For", f.inner.x, y, 14.0, 500, ink.t(0.5 * f.fade));
        pen.fitted(&title, f.inner.x + w + 8.0 * s, y, f.inner.w - w - 8.0 * s, 14.0, 700, ink.t(0.95 * f.fade));
    } else {
        pen.label(&title, f.inner.x, y, 14.0, 700, ink.t(0.95 * f.fade));
    }
    y += 22.0 * s;
    pen.fitted(&state, f.inner.x, y, f.inner.w, 13.0, 500, ink.t(0.6 * f.fade));
    y += 34.0 * s;
    let desc = draw::library_desc(app, d, d.current());
    let desc_h = pen.shape(&desc, 13.5, 500, Some(f.inner.w), TextAlign::Left).height.max(38.0 * s);
    let area = Rect::new(f.inner.x, y, f.inner.w, f.inner.bottom() - y - desc_h - 64.0 * s);
    let selected = d.selected;
    match d.view {
        LibView::Library => {
            let button = Rect::new(area.x, area.y, 230.0 * s, 38.0 * s);
            let sel = selected == 0;
            let hot = ctx.cursor.is_some_and(|(x, y)| button.contains(x, y));
            pen.fill(button, if sel { ink.a(0.9 * f.fade) } else { ink.a((if hot { 0.3 } else { 0.18 }) * f.fade) }, 19.0 * s);
            let on = if sel { [0.05, 0.05, 0.07, f.fade] } else { ink.t(f.fade) };
            let lw = pen.measure("Import a new sync", 14.0, 700);
            let lx = button.x + (button.w - lw - 22.0 * s) / 2.0;
            pen.icon(Icon::PLUS, lx + 8.0 * s, button.y + button.h / 2.0, 16.0, on);
            pen.label("Import a new sync", lx + 22.0 * s, button.y + 9.0 * s, 14.0, 700, on);
            pen.label("i", button.right() + 12.0 * s, button.y + 10.0 * s, 13.0, 600, ink.t(0.45 * f.fade));
            ui.hits.push((button, Hit::Target(Target::Row(0))));
            let n = d.entries.len();
            let grid_top = button.bottom() + 40.0 * s;
            let heading = format!("Library · {n} saved");
            pen.label(&heading, area.x, button.bottom() + 14.0 * s, 13.0, 700, ink.a(f.fade));
            if n == 0 {
                pen.label("Lyrics you save show up here. Press i to import some.", area.x, grid_top + 4.0 * s, 14.0, 500, ink.t(0.5 * f.fade));
            } else {
                let card_h = 92.0 * s;
                let cw = (area.w - gap * (cols as f32 - 1.0)) / cols as f32;
                let rows_visible = (((area.bottom() - grid_top) / (card_h + gap)).floor() as usize).max(1);
                let sel_row = selected.checked_sub(1).map(|c| c / cols).unwrap_or(0);
                let total_rows = n.div_ceil(cols);
                let first = (sel_row + 1).saturating_sub(rows_visible).min(total_rows.saturating_sub(rows_visible));
                let showing = match &app.lyrics {
                    LyricsState::Ready { resolution, .. } if resolution.candidate.provider == crate::providers::local::ID => Some(resolution.candidate.id.clone()),
                    _ => None,
                };
                let this_song = d.track_entry().map(|e| e.id.clone());
                for (i, e) in d.entries.iter().enumerate() {
                    let r = i / cols;
                    if r < first || r >= first + rows_visible {
                        continue;
                    }
                    let c = i % cols;
                    let card = Rect::new(area.x + c as f32 * (cw + gap), grid_top + (r - first) as f32 * (card_h + gap), cw, card_h);
                    let is_sel = selected == i + 1;
                    let hot = ctx.cursor.is_some_and(|(x, y)| card.contains(x, y));
                    pen.panel(card, &Panel {
                        fill: if is_sel { ink.a(0.22 * f.fade) } else { ink.t((if hot { 0.09 } else { 0.05 }) * f.fade) },
                        border: s,
                        stroke: if is_sel { ink.a(0.7 * f.fade) } else { ink.t(0.08 * f.fade) },
                        ..Panel::flat([0.0; 4], 14.0 * s)
                    });
                    let pad = 14.0 * s;
                    let shown = showing.as_deref() == Some(e.id.as_str());
                    if shown {
                        pen.icon(Icon::CHECK, card.right() - pad - 8.0 * s, card.y + 64.0 * s, 15.0, ink.a(f.fade));
                    }
                    let tw = card.w - pad * 2.0 - if this_song.as_deref() == Some(e.id.as_str()) { 80.0 * s } else { 0.0 };
                    pen.fitted(&e.track.title, card.x + pad, card.y + 12.0 * s, tw, 15.0, 700, ink.t(0.96 * f.fade));
                    if this_song.as_deref() == Some(e.id.as_str()) {
                        pen.label_right("this song", card.right() - pad, card.y + 14.0 * s, 11.5, 700, ink.a(f.fade));
                    }
                    let artists = if e.track.artists.is_empty() { "Unknown artist".to_string() } else { e.track.artist_line() };
                    pen.fitted(&artists, card.x + pad, card.y + 36.0 * s, card.w - pad * 2.0, 13.5, 500, ink.t(0.7 * f.fade));
                    if d.confirm_remove.as_deref() == Some(e.id.as_str()) {
                        pen.label("press y to remove", card.x + pad, card.y + 60.0 * s, 13.0, 700, ink.a(f.fade));
                    } else {
                        pen.fitted(&e.summary(), card.x + pad, card.y + 60.0 * s, card.w - pad * 2.0, 12.5, 500, ink.t(0.5 * f.fade));
                    }
                    ui.hits.push((card, Hit::Target(Target::Row(i + 1))));
                }
            }
        }
        LibView::Import => {
            let crumb = "Library / Import a new sync";
            pen.icon(Icon::CHEVRON_LEFT, area.x + 6.0 * s, area.y + 9.0 * s, 16.0, ink.a(f.fade));
            let w = pen.label(crumb, area.x + 18.0 * s, area.y, 14.0, 700, ink.a(f.fade)) + 18.0 * s;
            ui.hits.push((Rect::new(area.x - 6.0 * s, area.y - 6.0 * s, w + 12.0 * s, 30.0 * s), Hit::Target(Target::Back)));
            let rows = d.rows();
            let list_y = area.y + 40.0 * s;
            for (i, r) in rows.iter().enumerate() {
                let Some((label, value, choice)) = draw::library_form_row(app, d, *r, i == selected) else { continue };
                let rect = Rect::new(area.x - 6.0 * s, list_y + i as f32 * ROW * s, area.w + 12.0 * s, ROW * s - 4.0 * s);
                row(
                    ui,
                    pen,
                    rect,
                    RowLook {
                        label,
                        value: &value,
                        selected: i == selected,
                        arrows: choice && i == selected,
                        strong: false,
                        check: false,
                        dim_label: false,
                        fade: f.fade,
                    },
                    ink,
                    ctx,
                    Hit::Target(Target::Row(i)),
                );
            }
        }
    }
    let desc_rect = Rect::new(f.inner.x, f.inner.bottom() - desc_h - 50.0 * s, f.inner.w, desc_h);
    pen.paragraph(&desc, desc_rect, 13.5, 500, ink.t(0.66 * f.fade), TextAlign::Left);
    let (status, color): (String, Color) = if let Some(b) = &d.busy {
        (format!("{} {b}…", draw::spinner(app)), ink.t(0.75 * f.fade))
    } else if let Some(e) = &d.error {
        (format!("✗ {e}"), ink.a(f.fade))
    } else if let Some(n) = &d.notice {
        (n.clone(), ink.t(0.75 * f.fade))
    } else {
        (String::new(), ink.t(0.5))
    };
    pen.fitted(&status, f.inner.x, f.inner.bottom() - 40.0 * s, f.inner.w, 13.5, 600, color);
    let hint = match d.view {
        LibView::Library => "i import · arrows move · ↵ use · d remove · Tab category · drop a file to import it · Esc close",
        LibView::Import => "↑↓ move · ←→ change · ↵ select · Tab category · Ctrl-V pastes lyrics or a path · Esc back",
    };
    footer(pen, &f, hint, ink);
    d.busy.is_some()
}

pub fn guide(ui: &mut Ui, pen: &mut Pen, app: &mut App, r: Rect, ink: &Ink, ctx: &Ctx) -> bool {
    let s = pen.scale;
    let Some(g) = app.guide.as_ref() else { return false };
    let panel = r.inset(14.0 * s);
    pen.panel(panel, &Panel {
        fill: [0.07, 0.07, 0.1, 0.42],
        ..ink.panel(24.0 * s, s)
    });
    let pad = 26.0 * s;
    let inner = Rect::new(panel.x + pad, panel.y + 24.0 * s, panel.w - pad * 2.0, panel.h - 48.0 * s);
    let steps = g.steps();
    let index = g.index();
    pen.label("Welcome to Rhylo", inner.x, inner.y, 13.0, 700, ink.a(1.0));
    pen.label_right(&format!("{} / {}", index + 1, steps.len()), inner.right(), inner.y, 12.5, 600, ink.t(0.5));
    let bar = Rect::new(inner.x, inner.y + 26.0 * s, inner.w, 3.0 * s);
    pen.fill(bar, ink.t(0.1), 2.0 * s);
    pen.fill(Rect::new(bar.x, bar.y, bar.w * (index + 1) as f32 / steps.len() as f32, bar.h), ink.a(0.9), 2.0 * s);
    let mut y = bar.bottom() + 22.0 * s;
    pen.label(g.step.title(), inner.x, y, 24.0, 700, ink.t(0.97));
    y += 40.0 * s;
    let intro = onboarding::intro(g.step, app, true);
    y += pen.paragraph(&intro, Rect::new(inner.x, y, inner.w, 400.0 * s), 14.0, 500, ink.t(0.72), TextAlign::Left) + 14.0 * s;
    for (tone, text) in onboarding::status(g.step, app, g.found_at) {
        let color = match tone {
            Tone::Good => ink.a(1.0),
            Tone::Wait => ink.t(0.8),
            Tone::Bad => ink.t(0.95),
            Tone::Note => ink.t(0.55),
        };
        let weight = if matches!(tone, Tone::Good | Tone::Bad) { 700 } else { 500 };
        y += pen.paragraph(&text, Rect::new(inner.x, y, inner.w, 200.0 * s), 13.5, weight, color, TextAlign::Left) + 6.0 * s;
    }
    if g.step == onboarding::Step::Done {
        y += 6.0 * s;
        for (k, d) in onboarding::done_keys(g.pixel) {
            pen.label(k, inner.x, y, 13.5, 700, ink.t(0.95));
            pen.label(d, inner.x + 70.0 * s, y, 13.5, 500, ink.t(0.68));
            y += 22.0 * s;
        }
    }
    y += 10.0 * s;
    let rows = g.rows(app);
    let selected = g.selected.min(rows.len().saturating_sub(1));
    let editing = g.editing.clone();
    let desc = if editing.is_some() && rows.get(selected).is_some_and(|r| r.is_folder()) {
        "Type or paste a folder, Tab to complete it, Enter to save, Esc to cancel, Ctrl-U to clear.".to_string()
    } else if editing.is_some() {
        "Type or paste the key, Enter to save, Esc to cancel, Ctrl-U to clear.".to_string()
    } else {
        rows.get(selected).map(|r| onboarding::row_desc(r, g.step, app)).unwrap_or_default()
    };
    let desc_h = pen.shape(&desc, 13.0, 500, Some(inner.w), TextAlign::Left).height.max(40.0 * s);
    let list_bottom = inner.bottom() - desc_h - 40.0 * s;
    let row_h = 36.0 * s;
    let visible = (((list_bottom - y) / row_h).floor() as usize).max(1);
    let first = window(selected, rows.len(), visible);
    let step = g.step;
    for (i, rw) in rows.iter().enumerate().skip(first).take(visible) {
        let rect = Rect::new(inner.x - 8.0 * s, y + (i - first) as f32 * row_h, inner.w + 16.0 * s, row_h - 4.0 * s);
        let label = onboarding::row_label(rw, step, app);
        let value = onboarding::row_value(rw, app, if i == selected { editing.as_deref() } else { None });
        let nav = matches!(rw, onboarding::Row::Next | onboarding::Row::Back | onboarding::Row::Skip);
        row(
            ui,
            pen,
            rect,
            RowLook {
                label: &label,
                value: &value,
                selected: i == selected,
                arrows: i == selected && rw.adjustable() && editing.is_none(),
                strong: matches!(rw, onboarding::Row::Next),
                check: false,
                dim_label: nav && !matches!(rw, onboarding::Row::Next),
                fade: 1.0,
            },
            ink,
            ctx,
            Hit::Guide(Target::Row(i)),
        );
    }
    pen.paragraph(&desc, Rect::new(inner.x, inner.bottom() - desc_h - 28.0 * s, inner.w, desc_h), 13.0, 500, ink.t(0.62), TextAlign::Left);
    pen.fitted("↑↓ move · ←→ change · ↵ choose · Esc back", inner.x, inner.bottom() - 14.0 * s, inner.w, 12.0, 500, ink.t(0.4));
    g.found_at.is_some() || matches!(app.lyrics, LyricsState::Loading | LyricsState::Waiting) || app.snapshot.is_none()
}
