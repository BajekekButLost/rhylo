use super::dialogs::modal;
use super::icons::Icon;
use super::motion::{self, EASE_OUT};
use super::paint::{NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color};
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, Overlay};
use crate::config::PlayerMode;
use crate::player::{PlayerInfo, Status};
use crate::ui::draw::{self, Target};

const WIDTH: f32 = 720.0;
const LEAD: f32 = 34.0;
const AUTO_H: f32 = 76.0;
const CARD_H: f32 = 68.0;
const GAP: f32 = 8.0;
const HEAD: f32 = 46.0;
const EMPTY_H: f32 = 168.0;

struct Card<'a> {
    icon: Icon,
    icon_lit: bool,
    title: &'a str,
    badge: Option<&'a str>,
    line: Vec<(String, bool)>,
    meta: String,
    chosen: bool,
    focused: bool,
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Players { selected } = &app.overlay else { return false };
    let selected = *selected;
    let rows = draw::player_rows(app);
    let players = app.players.clone();
    let n = players.len();
    let body = if n == 0 { EMPTY_H } else { n as f32 * (CARD_H + GAP) };
    let want = (LEAD + AUTO_H + HEAD + body + 64.0 + 32.0) * s;
    let h = ui.motion.glide(motion::key("players-height", 0), want, false);
    let f = modal(ui, pen, full, (WIDTH * s, h), "Choose a player", ink, open);
    let fade = f.fade;
    pen.fitted(
        "Rhylo shows lyrics for the player you pick here.",
        f.inner.x,
        f.inner.y - 6.0 * s,
        f.inner.w,
        13.0,
        500,
        ink.t(0.55 * fade),
    );

    let list = Rect::new(f.inner.x - 8.0 * s, f.inner.y + LEAD * s - 8.0 * s, f.inner.w + 16.0 * s, f.inner.bottom() - f.inner.y - LEAD * s + 8.0 * s);
    let pad = 8.0 * s;
    let tops: Vec<f32> = (0..=n).map(|i| if i == 0 { pad } else { pad + (AUTO_H + HEAD) * s + (i - 1) as f32 * (CARD_H + GAP) * s }).collect();
    let height = |i: usize| if i == 0 { AUTO_H * s } else { CARD_H * s };
    let total = pad * 2.0 + (AUTO_H + HEAD) * s + body * s;
    let key = motion::key("players-list", 0);
    if ui.keyboard {
        let sel = selected.min(n);
        ui.scroll.reveal(key, tops[sel] - pad, tops[sel] + height(sel) + pad, list.h);
    }
    let off = ui.scroll.view(key, list, total);
    let keep = ui.hits.len();
    pen.clip = list.clip();
    pen.edge = ui.scroll.edges(key, 28.0 * s);
    let x = list.x + pad;
    let w = list.w - pad * 2.0;
    let origin = list.y - off;

    let focus_y = ui.motion.glide(motion::key("players-focus-y", 0), tops[selected.min(n)], false);
    let focus_h = ui.motion.glide(motion::key("players-focus-h", 0), height(selected.min(n)), false);

    let auto_on = app.cfg.player.mode == PlayerMode::Auto;
    let preferred = app.cfg.player.preferred.join(", ");
    let following = rows.iter().skip(1).position(|r| r.following).and_then(|i| players.get(i)).map(|p| p.display_name());
    let mut auto_line = vec![("Follows whichever player is active".to_string(), false)];
    if auto_on && let Some(name) = &following {
        auto_line = vec![("Following ".to_string(), false), (name.clone(), true)];
    }
    let auto_meta = if preferred.is_empty() { String::new() } else { format!("Prefers {preferred}") };
    let stagger = |i: usize| ((open - 0.12 * i.min(6) as f32) / (1.0 - 0.12 * i.min(6) as f32).max(0.2)).clamp(0.0, 1.0);
    card(
        ui,
        pen,
        Rect::new(x, origin + tops[0], w, AUTO_H * s),
        Card {
            icon: Icon::RADAR,
            icon_lit: auto_on,
            title: "Automatic",
            badge: None,
            line: auto_line,
            meta: auto_meta,
            chosen: auto_on,
            focused: selected == 0,
        },
        motion::key("players-auto", 0),
        ink,
        fade * EASE_OUT.ease(stagger(0)),
    );
    ui.hits.push((Rect::new(x, origin + tops[0], w, AUTO_H * s), Hit::Target(Target::Row(0))));

    let head_y = origin + tops[0] + AUTO_H * s + 22.0 * s;
    let lw = pen.label("Running players", x + 4.0 * s, head_y, 13.0, 700, ink.a(fade));
    if n > 0 {
        let count = n.to_string();
        let cw = pen.measure(&count, 11.5, 700) + 14.0 * s;
        let chip = Rect::new(x + 4.0 * s + lw + 8.0 * s, head_y + 1.0 * s, cw, 18.0 * s);
        pen.panel(chip, &ink.button(chip.h / 2.0, s, 0.0, 0.0).faded(fade));
        pen.label_mid_center(&count, chip.x + chip.w / 2.0, chip.y + chip.h / 2.0, 11.5, 700, ink.t(0.75 * fade));
    }

    if n == 0 {
        empty(pen, Rect::new(x, origin + tops[0] + (AUTO_H + HEAD) * s, w, EMPTY_H * s), app.player_error.as_deref(), ink, fade * EASE_OUT.ease(stagger(1)));
    }

    for (i, p) in players.iter().enumerate() {
        let row = i + 1;
        let Some(info) = rows.get(row) else { continue };
        let id = motion::key(&p.bus, 0);
        let y = ui.motion.glide(motion::key("players-card-y", id as usize), tops[row], false);
        let arrive = ui.motion.toward(motion::key("players-card-in", id as usize), true, motion::OPEN, motion::CLOSE, EASE_OUT);
        let t = arrive.min(EASE_OUT.ease(stagger(row)));
        let r = Rect::new(x, origin + y + (1.0 - t) * 10.0 * s, w, CARD_H * s);
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        let (icon, word) = match p.status {
            Status::Playing => (Icon::PLAY, "Playing"),
            Status::Paused => (Icon::PAUSE, "Paused"),
            Status::Stopped => (Icon::STOP, "Stopped"),
        };
        let mut line = vec![(word.to_string(), p.status == Status::Playing)];
        line.push((
            match &p.now_playing {
                Some(np) => format!("  ·  {np}"),
                None => "  ·  Nothing loaded".to_string(),
            },
            false,
        ));
        card(
            ui,
            pen,
            r,
            Card {
                icon,
                icon_lit: p.status == Status::Playing,
                title: &info.name,
                badge: info.following.then_some("Following"),
                line,
                meta: meta(p),
                chosen: info.chosen,
                focused: selected == row,
            },
            id,
            ink,
            fade * t,
        );
        ui.hits.push((r, Hit::Target(Target::Row(row))));
    }

    if ui.focus > 0.0 {
        let ring = Rect::new(x - 3.0 * s, origin + focus_y - 3.0 * s, w + 6.0 * s, focus_h + 6.0 * s);
        pen.panel(ring, &Panel {
            border: 2.0 * s,
            stroke: ink.a(0.85 * ui.focus * fade),
            ..Panel::flat([0.0; 4], 21.0 * s)
        });
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(keep, list);
    ui.scroll.indicator(pen, key, list, list.right() + 2.0 * s, ink, fade);
    false
}

fn meta(p: &PlayerInfo) -> String {
    let mut out = p.process.clone().unwrap_or_else(|| p.short_bus().to_string());
    if let Some(pid) = p.pid {
        out.push_str(&format!("  ·  pid {pid}"));
    }
    out
}

fn card(ui: &mut Ui, pen: &mut Pen, r: Rect, c: Card, id: u64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    if fade <= 0.001 {
        return;
    }
    let slot = id as usize;
    let hot = ui.hover("players-card", slot, r);
    let down = ui.press("players-card", slot, r);
    let lit = ui.motion.latch(motion::key("players-chosen", slot), c.chosen, motion::FADE, motion::FADE, EASE_OUT);
    let radius = 18.0 * s;
    let box_ = r.scale_about_center(1.0 - 0.012 * down);
    let base = ink.pane(radius, s, hot);
    let chosen = ink.tinted(radius, s, hot);
    pen.panel(box_, &Panel {
        fill: mix_color(base.fill, chosen.fill, lit * 0.75),
        stroke: mix_color(base.stroke, ink.a(0.55), lit),
        shadow: (12.0 * hot - 8.0 * down).max(0.0) * s,
        shadow_alpha: 0.2,
        inset: 0.4 * down,
        ..base
    }
    .faded(fade));

    let cy = box_.y + box_.h / 2.0;
    let badge = Rect::new(box_.x + 14.0 * s, cy - 22.0 * s, 44.0 * s, 44.0 * s);
    let glow = if c.icon_lit { 1.0 } else { 0.0 };
    let glow = ui.motion.latch(motion::key("players-glow", slot), glow > 0.5, motion::FADE, motion::FADE, EASE_OUT);
    let plain = ink.button(badge.w / 2.0, s, hot, 0.0);
    pen.panel(badge, &Panel {
        fill: mix_color(plain.fill, ink.a(0.32), glow),
        stroke: mix_color(plain.stroke, ink.rim(0.4), glow),
        ..plain
    }
    .faded(fade));
    let icon_color = mix_color(ink.t(0.62 * fade), ink.t(0.98 * fade), glow);
    pen.icon(c.icon, badge.x + badge.w / 2.0, cy, 19.0, icon_color);

    let tx = badge.right() + 16.0 * s;
    let radio = Rect::new(box_.right() - 18.0 * s - 24.0 * s, cy - 12.0 * s, 24.0 * s, 24.0 * s);
    let meta_w = if c.meta.is_empty() { 0.0 } else { pen.measure(&c.meta, 12.0, 500).min(box_.w * 0.32) };
    let right = radio.x - 18.0 * s;
    let title_y = cy - 11.0 * s;
    let line_y = cy + 11.0 * s;
    let badge_w = c.badge.map(|b| pen.measure(b, 11.0, 700) + 18.0 * s + 8.0 * s).unwrap_or(0.0);
    let title_max = (right - tx - meta_w - badge_w - 16.0 * s).max(60.0 * s);
    let weight = if c.focused && ui.keyboard { 700 } else { 600 };
    let tw = pen.fitted_mid(c.title, tx, title_y, title_max, 15.5, weight, ink.t(0.96 * fade));
    if let Some(b) = c.badge {
        let bw = badge_w - 8.0 * s;
        let chip = Rect::new(tx + tw + 10.0 * s, title_y - 10.0 * s, bw, 20.0 * s);
        pen.panel(chip, &ink.tinted(chip.h / 2.0, s, 0.0).faded(fade));
        pen.label_mid_center(b, chip.x + chip.w / 2.0, title_y, 11.0, 700, ink.t(0.95 * fade));
    }
    if !c.meta.is_empty() {
        let shown = pen.fit(&c.meta, 12.0, 500, meta_w);
        pen.label_mid_right(&shown, right, title_y, 12.0, 500, ink.t(0.4 * fade));
    }
    let mut lx = tx;
    let line_max = right - tx;
    for (text, strong) in &c.line {
        let room = line_max - (lx - tx);
        if room < 20.0 * s {
            break;
        }
        let color = if *strong { ink.a(fade) } else { ink.t(0.62 * fade) };
        lx += pen.fitted_mid(text, lx, line_y, room, 13.0, if *strong { 600 } else { 500 }, color);
    }

    let well = ink.well(radio.w / 2.0, s);
    pen.panel(radio, &Panel {
        stroke: ink.rim(0.22 + 0.2 * hot),
        ..well
    }
    .faded(fade * (1.0 - lit)));
    if lit > 0.001 {
        let k = radio.w * (0.6 + 0.4 * lit);
        let dot = Rect::new(radio.x + (radio.w - k) / 2.0, radio.y + (radio.h - k) / 2.0, k, k);
        pen.panel(dot, &Panel {
            shadow: 6.0 * s,
            shadow_alpha: 0.3,
            ..ink.gloss(ink.a(0.92), k / 2.0, s)
        }
        .faded(fade * lit));
        pen.icon(Icon::CHECK, radio.x + radio.w / 2.0, cy, 14.0 * (0.7 + 0.3 * lit), ink.on_accent(fade * lit));
    }
}

fn empty(pen: &mut Pen, r: Rect, error: Option<&str>, ink: &Ink, fade: f32) {
    let s = pen.scale;
    if fade <= 0.001 {
        return;
    }
    pen.panel(r, &ink.well(18.0 * s, s).faded(fade));
    let cx = r.x + r.w / 2.0;
    let lens = Rect::new(cx - 26.0 * s, r.y + 22.0 * s, 52.0 * s, 52.0 * s);
    pen.panel(lens, &ink.button(lens.w / 2.0, s, 0.0, 0.0).faded(fade));
    pen.icon(Icon::PLAYER, cx, lens.y + lens.h / 2.0, 22.0, ink.t(0.7 * fade));
    pen.label_mid_center("No players running", cx, lens.bottom() + 22.0 * s, 15.5, 600, ink.t(0.92 * fade));
    let text = error.unwrap_or("Start music in any app that supports MPRIS and it shows up here.");
    let body = Rect::new(r.x + 40.0 * s, lens.bottom() + 40.0 * s, r.w - 80.0 * s, 40.0 * s);
    pen.paragraph(text, body, 13.0, 500, ink.t(0.55 * fade), TextAlign::Center);
}
