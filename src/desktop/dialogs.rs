use crossterm::event::KeyCode;

use super::icons::Icon;
use super::paint::{Color, NO_CLIP, Panel, Pen, Rect, TextAlign};
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, LyricsState, Overlay, SyncRow};
use crate::providers::{ordered_ids, provider_name};
use crate::ui::draw::{self, Target};
use crate::ui::library::View as LibView;

const ROW: f32 = 40.0;

pub struct Frame {
    pub inner: Rect,
    pub fade: f32,
}

pub fn modal(ui: &mut Ui, pen: &mut Pen, full: Rect, (w, h): (f32, f32), title: &str, ink: &Ink, open: f32) -> Frame {
    let s = pen.scale;
    let w = w.min(full.w - 32.0 * s);
    let h = h.min(full.h - 32.0 * s);
    let fade = open.clamp(0.0, 1.0);
    let r = full.centered(w, h);
    pen.panel(r, &ink.panel(24.0 * s, s).faded(fade));
    ui.modal_rect = Some(r);
    ui.hits.push((r, Hit::Modal));
    let pad = 28.0 * s;
    let close = Rect::new(r.right() - 22.0 * s - 32.0 * s, r.y + 18.0 * s, 32.0 * s, 32.0 * s);
    pen.label_mid(title, r.x + pad, close.y + close.h / 2.0, 20.0, 700, ink.t(0.96 * fade));
    let hot = ui.hover("close", 0, close);
    let down = ui.press("close", 0, close);
    pen.panel(close.scale_about_center(1.0 - 0.06 * down), &ink.button(close.w / 2.0, s, hot, down).faded(fade));
    pen.icon(Icon::CLOSE, close.x + close.w / 2.0, close.y + close.h / 2.0, 18.0, ink.t((0.72 + 0.26 * hot) * fade));
    ui.hits.push((close, Hit::Close));
    ui.tip(close, "Close");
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

fn row(ui: &mut Ui, pen: &mut Pen, r: Rect, look: RowLook, ink: &Ink, hit: Hit) {
    let s = pen.scale;
    let fade = look.fade;
    let tag = format!("{hit:?}");
    let hot = ui.hover(&tag, 0, r);
    let down = ui.press(&tag, 0, r);
    let focus = if look.selected { ui.focus } else { 0.0 };
    if hot > 0.0 {
        pen.panel(r.scale_about_center(1.0 - 0.012 * down), &Panel { inset: 0.5 * down, ..ink.pane(12.0 * s, s, 0.0) }.faded(hot * (1.0 - focus) * fade));
    }
    if focus > 0.0 {
        pen.panel(r, &ink.tinted(12.0 * s, s, 0.0).faded(focus * fade));
    }
    let look = RowLook {
        selected: look.selected && ui.keyboard,
        ..look
    };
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
            let wrap = |code: KeyCode| match hit {
                Hit::Guide(Target::Row(i)) => Hit::GuideKey(i, code),
                Hit::Target(Target::Row(i)) => Hit::RowKey(i, code),
                _ => Hit::Modal,
            };
            ui.hits.push((left_hit, wrap(KeyCode::Left)));
            ui.hits.push((right_hit, wrap(KeyCode::Right)));
            return;
        }
    }
    ui.hits.push((r, hit));
}

pub fn overlay(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    match &app.overlay {
        Overlay::None | Overlay::Help => {
            ui.modal_rect = None;
            false
        }
        Overlay::Settings(_) => super::settings_view::draw(ui, pen, app, full, ink, open),
        Overlay::Players { .. } => players(ui, pen, app, full, ink, open),
        Overlay::Syncs(_) => syncs(ui, pen, app, full, ink, open),
        Overlay::Library(_) => library(ui, pen, app, full, ink, open),
    }
}

fn players(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Players { selected } = &app.overlay else { return false };
    let selected = *selected;
    let rows = draw::player_rows(app);
    let h = (rows.len().max(2) as f32 * ROW + 110.0) * s;
    let f = modal(ui, pen, full, (760.0 * s, h), "Players", ink, open);
    let list = Rect::new(f.inner.x - 6.0 * s, f.inner.y, f.inner.w + 12.0 * s, f.inner.h);
    let key = super::motion::key("players-list", 0);
    if ui.keyboard {
        ui.scroll.reveal(key, selected as f32 * ROW * s, (selected as f32 + 1.0) * ROW * s, list.h);
    }
    let off = ui.scroll.view(key, list, rows.len() as f32 * ROW * s);
    let keep = ui.hits.len();
    pen.clip = list.clip();
    for (i, p) in rows.iter().enumerate() {
        let r = Rect::new(list.x, list.y - off + i as f32 * ROW * s, list.w, ROW * s - 4.0 * s);
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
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
            Hit::Target(Target::Row(i)),
        );
    }
    pen.clip = NO_CLIP;
    ui.clip_hits(keep, list);
    ui.scroll.indicator(pen, key, list, list.right() + 4.0 * s, ink, f.fade);
    if app.players.is_empty() {
        pen.label("No MPRIS players are running.", f.inner.x + 8.0 * s, f.inner.y + ROW * s + 8.0 * s, 14.0, 500, ink.t(0.5 * f.fade));
    }
    false
}

fn syncs(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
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
    let list = Rect::new(f.inner.x - 6.0 * s, f.inner.y, f.inner.w + 12.0 * s, f.inner.h - 34.0 * s);
    let row_h = 38.0 * s;
    let key = super::motion::key("syncs-list", 0);
    if ui.keyboard {
        ui.scroll.reveal(key, picker.selected as f32 * row_h, (picker.selected as f32 + 1.0) * row_h, list.h);
    }
    let off = ui.scroll.view(key, list, rows.len() as f32 * row_h);
    let keep = ui.hits.len();
    pen.clip = list.clip();
    for (i, r) in rows.iter().enumerate() {
        let rect = Rect::new(list.x, list.y - off + i as f32 * row_h, list.w, row_h - 4.0 * s);
        if rect.bottom() < list.y || rect.y > list.bottom() {
            continue;
        }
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
                    Hit::Target(Target::Row(i)),
                );
            }
        }
    }
    pen.clip = NO_CLIP;
    ui.clip_hits(keep, list);
    ui.scroll.indicator(pen, key, list, list.right() + 4.0 * s, ink, f.fade);
    let status = draw::sync_status(app, picker);
    let busy = !picker.pending.is_empty() || picker.applying.is_some();
    pen.fitted(&status, f.inner.x, f.inner.bottom() - 20.0 * s, f.inner.w, 13.5, 600, ink.t(0.75 * f.fade));
    busy
}

fn library(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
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
    let area = Rect::new(f.inner.x, y, f.inner.w, f.inner.bottom() - y - desc_h - 44.0 * s);
    let selected = d.selected;
    let mark = pen.layer.mark();
    let (view_in, view_dir) = ui.motion.enter(super::motion::key("library-view", 0), matches!(d.view, LibView::Import) as i64, super::motion::OPEN);
    match d.view {
        LibView::Library => {
            let button = Rect::new(area.x, area.y, 230.0 * s, 38.0 * s);
            let sel = selected == 0 && ui.keyboard;
            let hot = ui.hover("import", 0, button);
            let down = ui.press("import", 0, button);
            let look = if sel { ink.gloss(ink.a(0.9), 19.0 * s, s) } else { Panel { inset: down, ..ink.tinted(19.0 * s, s, hot) } };
            pen.panel(button.scale_about_center(1.0 - 0.03 * down), &look.faded(f.fade));
            let on = if sel { ink.on_accent(f.fade) } else { ink.t(f.fade) };
            let lw = pen.measure("Import a new sync", 14.0, 700);
            let lx = button.x + (button.w - lw - 22.0 * s) / 2.0;
            pen.icon(Icon::PLUS, lx + 8.0 * s, button.y + button.h / 2.0, 16.0, on);
            pen.label("Import a new sync", lx + 22.0 * s, button.y + 9.0 * s, 14.0, 700, on);
            ui.hits.push((button, Hit::Target(Target::Row(0))));
            let n = d.entries.len();
            let grid_top = button.bottom() + 40.0 * s;
            let heading = format!("Library · {n} saved");
            pen.label(&heading, area.x, button.bottom() + 14.0 * s, 13.0, 700, ink.a(f.fade));
            if n == 0 {
                pen.label("Lyrics you save show up here. Drop a lyrics file on the window to import it.", area.x, grid_top + 4.0 * s, 14.0, 500, ink.t(0.5 * f.fade));
            } else {
                let card_h = 92.0 * s;
                let cw = (area.w - gap * (cols as f32 - 1.0)) / cols as f32;
                let grid = Rect::new(area.x - 4.0 * s, grid_top - 4.0 * s, area.w + 8.0 * s, area.bottom() - grid_top + 4.0 * s);
                let total_rows = n.div_ceil(cols);
                let key = super::motion::key("library-grid", 0);
                if ui.keyboard
                    && let Some(c) = selected.checked_sub(1)
                {
                    let top = (c / cols) as f32 * (card_h + gap);
                    ui.scroll.reveal(key, top, top + card_h + 8.0 * s, grid.h);
                }
                let off = ui.scroll.view(key, grid, total_rows as f32 * (card_h + gap) - gap + 8.0 * s);
                let keep = ui.hits.len();
                pen.clip = grid.clip();
                let showing = match &app.lyrics {
                    LyricsState::Ready { resolution, .. } if resolution.candidate.provider == crate::providers::local::ID => Some(resolution.candidate.id.clone()),
                    _ => None,
                };
                let this_song = d.track_entry().map(|e| e.id.clone());
                for (i, e) in d.entries.iter().enumerate() {
                    let r = i / cols;
                    let c = i % cols;
                    let card = Rect::new(area.x + c as f32 * (cw + gap), grid_top - off + r as f32 * (card_h + gap), cw, card_h);
                    if card.bottom() < grid.y || card.y > grid.bottom() {
                        continue;
                    }
                    let is_sel = selected == i + 1 && ui.keyboard;
                    let hot = ui.hover("card", i, card);
                    let down = ui.press("card", i, card);
                    let look = if is_sel { Panel { stroke: ink.a(0.7), rim: 0.0, ..ink.tinted(16.0 * s, s, 0.0) } } else { ink.pane(16.0 * s, s, hot) };
                    let look = Panel { shadow: (10.0 * hot - 6.0 * down).max(0.0) * s, shadow_alpha: 0.18, inset: 0.4 * down, ..look };
                    pen.panel(card.scale_about_center(1.0 - 0.015 * down), &look.faded(f.fade));
                    let pad = 14.0 * s;
                    let shown = showing.as_deref() == Some(e.id.as_str());
                    let confirming = d.confirm_remove.as_deref() == Some(e.id.as_str());
                    let bin = Rect::new(card.right() - 8.0 * s - 30.0 * s, card.bottom() - 8.0 * s - 30.0 * s, 30.0 * s, 30.0 * s);
                    let reveal = if confirming { 1.0 } else { hot };
                    if reveal > 0.01 {
                        let own = ui.hover("bin", i, bin);
                        let pressed = ui.press("bin", i, bin);
                        let look = if confirming { Panel { fill: ink.a(0.3 + 0.2 * own), ..ink.tinted(bin.w / 2.0, s, own) } } else { ink.button(bin.w / 2.0, s, 1.0, pressed).faded(own) };
                        pen.panel(bin.scale_about_center(1.0 - 0.06 * pressed), &look.faded(f.fade * reveal));
                        let color = if confirming { ink.t(f.fade) } else { ink.t((0.45 + 0.5 * own) * reveal * f.fade) };
                        pen.icon(Icon::TRASH, bin.x + bin.w / 2.0, bin.y + bin.h / 2.0, 15.0, color);
                    } else if shown {
                        pen.icon(Icon::CHECK, card.right() - pad - 8.0 * s, card.y + 64.0 * s, 15.0, ink.a(f.fade));
                    }
                    let tw = card.w - pad * 2.0 - if this_song.as_deref() == Some(e.id.as_str()) { 80.0 * s } else { 0.0 };
                    pen.fitted(&e.track.title, card.x + pad, card.y + 12.0 * s, tw, 15.0, 700, ink.t(0.96 * f.fade));
                    if this_song.as_deref() == Some(e.id.as_str()) {
                        pen.label_right("this song", card.right() - pad, card.y + 14.0 * s, 11.5, 700, ink.a(f.fade));
                    }
                    let artists = if e.track.artists.is_empty() { "Unknown artist".to_string() } else { e.track.artist_line() };
                    pen.fitted(&artists, card.x + pad, card.y + 36.0 * s, card.w - pad * 2.0, 13.5, 500, ink.t(0.7 * f.fade));
                    if confirming {
                        pen.fitted("Click the bin again to remove", card.x + pad, card.y + 60.0 * s, card.w - pad * 2.0 - 36.0 * s, 13.0, 700, ink.a(f.fade));
                    } else {
                        pen.fitted(&e.summary(), card.x + pad, card.y + 60.0 * s, card.w - pad * 2.0 - 36.0 * s, 12.5, 500, ink.t(0.5 * f.fade));
                    }
                    ui.hits.push((card, Hit::Target(Target::Row(i + 1))));
                    if reveal > 0.01 {
                        ui.hits.push((bin, Hit::RowKey(i + 1, KeyCode::Char('d'))));
                        ui.tip(bin, "Remove from the library");
                    }
                }
                pen.clip = NO_CLIP;
                ui.clip_hits(keep, grid);
                ui.scroll.indicator(pen, key, grid, grid.right() + 4.0 * s, ink, f.fade);
            }
        }
        LibView::Import => {
            let crumb = "Library / Import a new sync";
            pen.icon(Icon::CHEVRON_LEFT, area.x + 6.0 * s, area.y + 9.0 * s, 16.0, ink.a(f.fade));
            let w = pen.label(crumb, area.x + 18.0 * s, area.y, 14.0, 700, ink.a(f.fade)) + 18.0 * s;
            ui.hits.push((Rect::new(area.x - 6.0 * s, area.y - 6.0 * s, w + 12.0 * s, 30.0 * s), Hit::Target(Target::Back)));
            let rows = d.rows();
            let list = Rect::new(area.x - 6.0 * s, area.y + 40.0 * s, area.w + 12.0 * s, (area.h - 40.0 * s).max(ROW * s));
            let key = super::motion::key("library-form", 0);
            if ui.keyboard {
                ui.scroll.reveal(key, selected as f32 * ROW * s, (selected as f32 + 1.0) * ROW * s, list.h);
            }
            let off = ui.scroll.view(key, list, rows.len() as f32 * ROW * s);
            let keep = ui.hits.len();
            pen.clip = list.clip();
            for (i, r) in rows.iter().enumerate() {
                let Some((label, value, choice)) = draw::library_form_row(app, d, *r, i == selected) else { continue };
                let rect = Rect::new(list.x, list.y - off + i as f32 * ROW * s, list.w, ROW * s - 4.0 * s);
                if *r == crate::ui::library::Row::Location {
                    ui.fields.push(rect);
                }
                row(
                    ui,
                    pen,
                    rect,
                    RowLook {
                        label,
                        value: &value,
                        selected: i == selected,
                        arrows: choice,
                        strong: false,
                        check: false,
                        dim_label: false,
                        fade: f.fade,
                    },
                    ink,
                    Hit::Target(Target::Row(i)),
                );
            }
            pen.clip = NO_CLIP;
            ui.clip_hits(keep, list);
            ui.scroll.indicator(pen, key, list, list.right() + 4.0 * s, ink, f.fade);
        }
    }
    pen.layer.fade(mark, view_in);
    pen.layer.slide(mark, ((1.0 - view_in) * view_dir * 28.0 * s, 0.0));
    let desc_rect = Rect::new(f.inner.x, f.inner.bottom() - desc_h - 30.0 * s, f.inner.w, desc_h);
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
    pen.fitted(&status, f.inner.x, f.inner.bottom() - 20.0 * s, f.inner.w, 13.5, 600, color);
    d.busy.is_some()
}
