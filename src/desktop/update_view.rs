use crossterm::event::KeyCode;

use super::dialogs::framed;
use super::icons::Icon;
use super::motion::{self, EASE_OUT};
use super::paint::{NO_CLIP, Panel, Pen, Rect, TextAlign, rgba};
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, Overlay};
use crate::update::{CURRENT, Release, Status};

const WIDTH: f32 = 680.0;
const CHIP: f32 = 36.0;
const MAX_H: f32 = 800.0;
const PAD: f32 = 28.0;
const FOOT: f32 = 40.0;

enum Primary {
    Go(&'static str, Icon),
    Link(String, &'static str),
    Progress(f32, String),
    Waiting(&'static str),
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Update(dialog) = &app.overlay else { return false };
    let release = app.update_release().cloned().unwrap_or_else(|| dialog.as_ref().clone());
    let status = app.update.clone();
    let behind = release.notes.len();
    let compact = full.h < 640.0 * s;
    let logo = if compact { 56.0 } else { 76.0 } * s;

    let w = (WIDTH * s).min(full.w - 32.0 * s);
    let text_w = (w - PAD * 2.0 * s).min(500.0 * s);
    let (headline, message) = words(&status, &release, behind);
    let message_h = pen.shape(&message, 13.5, 500, Some(text_w), TextAlign::Center).height;
    let command = release.command().filter(|_| !matches!(status, Status::Checking));
    let chip_h = if command.is_some() { (CHIP + 16.0) * s } else { 0.0 };
    let hero_h = 30.0 * s + logo + 34.0 * s + 40.0 * s + 22.0 * s + message_h + chip_h + 26.0 * s;
    let notes_w = w - PAD * 2.0 * s - 40.0 * s;
    let notes_h = super::notes_view::height(ui, pen, &release.notes, notes_w, ink);
    let well_want = notes_h + 40.0 * s;
    let chrome = hero_h + 30.0 * s + 16.0 * s + FOOT * s + 26.0 * s;
    let h = (chrome + well_want).min(MAX_H * s).min(full.h - 32.0 * s);
    let r = full.centered(w, h);
    let f = framed(ui, pen, r, "", ink, open, 1.0);
    let fade = f.fade;
    let rise = (1.0 - EASE_OUT.ease(open.clamp(0.0, 1.0))) * 14.0 * s;
    let cx = r.x + r.w / 2.0;

    let top = r.y + 30.0 * s + rise;
    let mark = Rect::new(cx - logo / 2.0, top, logo, logo);
    let halo = mark.inset(-logo * 0.35);
    pen.panel(halo, &Panel::flat(ink.a(0.05 * fade), halo.w / 2.0));
    let halo = mark.inset(-logo * 0.17);
    pen.panel(halo, &Panel::flat(ink.a(0.07 * fade), halo.w / 2.0));
    ui.logo(pen, mark, fade);
    let head_y = mark.bottom() + 34.0 * s;
    pen.label_mid_center(headline.as_str(), cx, head_y, 24.0, 700, ink.t(0.97 * fade));
    versions(pen, cx, head_y + 40.0 * s, &release.version, ink, fade);
    let msg = Rect::new(cx - text_w / 2.0, head_y + 62.0 * s, text_w, message_h);
    let tone = if matches!(status, Status::Failed(_)) { ink.t(0.85 * fade) } else { ink.t(0.6 * fade) };
    pen.paragraph(&message, msg, 13.5, 500, tone, TextAlign::Center);
    if let Some(command) = &command {
        let row = Rect::new(r.x + PAD * s, msg.bottom() + 16.0 * s, r.w - PAD * 2.0 * s, CHIP * s);
        copy_chip(ui, pen, command, row, ink, fade);
    }

    let x = r.x + PAD * s;
    let inner_w = r.w - PAD * 2.0 * s;
    let label_y = r.y + hero_h + 14.0 * s;
    pen.label_mid("What's new", x + 2.0 * s, label_y, 14.0, 700, ink.t(0.92 * fade));
    if behind > 1 {
        pen.label_mid_right(&format!("{behind} releases"), x + inner_w - 2.0 * s, label_y, 12.5, 500, ink.t(0.45 * fade));
    }
    let foot_y = r.bottom() - 26.0 * s - FOOT * s;
    let well = Rect::new(x, label_y + 16.0 * s, inner_w, (foot_y - 16.0 * s - label_y - 16.0 * s).max(0.0));
    pen.panel(well, &ink.well(18.0 * s, s).faded(fade));
    let view = Rect::new(well.x + 4.0 * s, well.y + 2.0 * s, well.w - 8.0 * s, well.h - 4.0 * s);
    let key = motion::key("update-notes", 0);
    let off = ui.scroll.view(key, view, notes_h + 36.0 * s);
    let keep = ui.hits.len();
    pen.clip = view.clip();
    pen.edge = ui.scroll.edges(key, 24.0 * s);
    let at = Rect::new(well.x + 20.0 * s, view.y + 16.0 * s - off, notes_w, 0.0);
    super::notes_view::draw(ui, pen, &release.notes, at, view, ink, fade);
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(keep, view);
    ui.scroll.indicator(pen, key, view, well.right() - 6.0 * s, ink, fade);

    let primary = primary(&status, &release);
    footer(ui, pen, Rect::new(x, foot_y, inner_w, FOOT * s), primary, skippable(&status), ink, fade);
    false
}

fn copy_chip(ui: &mut Ui, pen: &mut Pen, command: &str, row: Rect, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let w = (pen.measure(command, 12.5, 500) + 64.0 * s).min(row.w);
    let chip = Rect::new(row.x + (row.w - w) / 2.0, row.y, w, CHIP * s);
    let cy = chip.y + chip.h / 2.0;
    let hot = ui.hover("update-copy", 0, chip);
    let down = ui.press("update-copy", 0, chip);
    pen.panel(chip.scale_about_center(1.0 - 0.02 * down), &ink.button(chip.h / 2.0, s, hot, down).faded(fade));
    let keep = pen.clip;
    pen.clip = Rect::new(chip.x + 16.0 * s, chip.y, chip.w - 52.0 * s, chip.h).clip();
    pen.label_mid(command, chip.x + 18.0 * s, cy, 12.5, 500, ink.t((0.78 + 0.15 * hot) * fade));
    pen.clip = keep;
    pen.icon(Icon::COPY, chip.right() - 22.0 * s, cy, 15.0, ink.t((0.55 + 0.4 * hot) * fade));
    ui.hits.push((chip, Hit::RowKey(0, KeyCode::Char('c'))));
    ui.tip(chip, "Copy the command");
}

fn words(status: &Status, release: &Release, behind: usize) -> (String, String) {
    let version = release.version.as_str();
    let keep = "Updating takes a moment and keeps your settings, syncs and library.";
    let pitch = if behind > 1 {
        format!("You're {behind} releases behind. {keep}")
    } else {
        format!("Fresh features and fixes are ready. {keep}")
    };
    let headline = format!("Rhylo {version} is here");
    match status {
        Status::Checking => (headline, "Checking GitHub for the newest release…".into()),
        Status::Downloading { done, total, .. } if installing(release, *done, *total) => {
            let text = match release.origin.consent() {
                Some(c) => format!("Installing {}, {} when asked.", release.origin.name(), c.during),
                None => "Putting the new version in place, this only takes a moment.".into(),
            };
            (headline, text)
        }
        Status::Downloading { .. } => (headline, "Downloading in the background, keep listening while it finishes.".into()),
        Status::Installed { .. } => ("Ready when you are".into(), format!("Rhylo {version} is installed. Restart to start using it.")),
        Status::Failed(e) => (headline, format!("The update failed: {e}.")),
        _ if !release.installable() => (headline, release.origin.advice().into()),
        _ => (headline, release.origin.consent().map_or(pitch.clone(), |c| format!("{pitch} {}", c.after))),
    }
}

fn skippable(status: &Status) -> bool {
    matches!(status, Status::Available(_) | Status::Failed(_) | Status::Idle | Status::UpToDate)
}

fn installing(release: &Release, done: u64, total: u64) -> bool {
    release.installing() && total > 0 && done >= total
}

fn primary(status: &Status, release: &Release) -> Primary {
    match status {
        Status::Checking => Primary::Waiting("Checking…"),
        Status::Downloading { done, total, .. } if installing(release, *done, *total) => Primary::Waiting("Installing…"),
        Status::Downloading { done, total, .. } => {
            let frac = if *total > 0 { (*done as f32 / *total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let label = if *total > 0 { format!("Downloading {}%", (frac * 100.0).round() as u32) } else { "Downloading…".into() };
            Primary::Progress(frac, label)
        }
        Status::Installed { .. } => Primary::Go("Restart now", Icon::RESTART),
        Status::Failed(_) => Primary::Go("Try again", Icon::RETRY),
        _ if !release.installable() => Primary::Link(release.link(), release.link_label()),
        _ => Primary::Go("Update now", Icon::DOWNLOAD),
    }
}

fn versions(pen: &mut Pen, cx: f32, cy: f32, next: &str, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let old = format!("v{CURRENT}");
    let new = format!("v{next}");
    let ow = pen.measure(&old, 12.5, 600) + 22.0 * s;
    let nw = pen.measure(&new, 12.5, 700) + 22.0 * s;
    let gap = 34.0 * s;
    let total = ow + gap + nw;
    let a = Rect::new(cx - total / 2.0, cy - 13.0 * s, ow, 26.0 * s);
    let b = Rect::new(a.right() + gap, a.y, nw, a.h);
    pen.panel(a, &ink.button(a.h / 2.0, s, 0.0, 0.0).faded(fade));
    pen.label_mid_center(&old, a.x + a.w / 2.0, cy, 12.5, 600, ink.t(0.62 * fade));
    pen.icon(Icon::ARROW_RIGHT, a.right() + gap / 2.0, cy, 16.0, ink.t(0.5 * fade));
    pen.panel(b, &Panel { shadow: 6.0 * s, shadow_alpha: 0.22, ..ink.gloss(ink.a(0.88), b.h / 2.0, s) }.faded(fade));
    pen.label_mid_center(&new, b.x + b.w / 2.0, cy, 12.5, 700, ink.on_accent(fade));
}

fn footer(ui: &mut Ui, pen: &mut Pen, r: Rect, primary: Primary, skip: bool, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = r.y + r.h / 2.0;
    let (label, icon) = match &primary {
        Primary::Go(l, i) => (l.to_string(), Some(*i)),
        Primary::Link(_, label) => (label.to_string(), Some(Icon::EXTERNAL)),
        Primary::Progress(_, l) => (l.clone(), None),
        Primary::Waiting(l) => (l.to_string(), None),
    };
    let lw = pen.measure(&label, 14.0, 600);
    let want = (lw + if icon.is_some() { 26.0 * s } else { 0.0 } + 56.0 * s).max(if matches!(primary, Primary::Progress(..)) { 220.0 } else { 160.0 } * s);
    let pw = ui.motion.glide(motion::key("update-primary-w", 0), want, false);
    let b = Rect::new(r.right() - pw, r.y, pw, r.h);
    match &primary {
        Primary::Progress(frac, _) => {
            pen.panel(b, &ink.well(b.h / 2.0, s).faded(fade));
            let shown = ui.motion.glide(motion::key("update-progress", 0), *frac, false);
            let fill = Rect::new(b.x, b.y, b.w * shown, b.h).inset(3.0 * s);
            if fill.w > fill.h * 0.5 {
                pen.panel(fill, &ink.gloss(rgba(ink.bright(), 0.9 * fade), fill.h / 2.0, s));
            }
            pen.label_mid_center(&label, b.x + b.w / 2.0, cy, 14.0, 600, ink.t(0.95 * fade));
        }
        Primary::Waiting(_) => {
            pen.panel(b, &ink.button(b.h / 2.0, s, 0.0, 0.0).faded(fade));
            pen.label_mid_center(&label, b.x + b.w / 2.0, cy, 14.0, 600, ink.t(0.6 * fade));
        }
        Primary::Go(..) | Primary::Link(..) => {
            let hot = ui.hover("update-primary", 0, b);
            let down = ui.press("update-primary", 0, b);
            pen.panel(b.scale_about_center(1.0 - 0.03 * down), &Panel {
                shadow: (10.0 + 6.0 * hot - 6.0 * down) * s,
                shadow_alpha: 0.28,
                inset: down,
                ..ink.gloss(ink.a(0.86 + 0.1 * hot - 0.06 * down), b.h / 2.0, s)
            }.faded(fade));
            let on = ink.on_accent(fade);
            let iw = if icon.is_some() { 26.0 * s } else { 0.0 };
            let lx = b.x + (b.w - lw - iw) / 2.0;
            if let Some(i) = icon {
                pen.icon(i, lx + 9.0 * s, cy, 17.0, on);
            }
            pen.label_mid(&label, lx + iw, cy, 14.0, 600, on);
            let hit = match &primary {
                Primary::Link(url, _) => Hit::Link(url.clone()),
                _ => Hit::RowKey(0, KeyCode::Enter),
            };
            ui.hits.push((b, hit));
        }
    }

    let later = "Later";
    let lw2 = pen.measure(later, 14.0, 600) + 44.0 * s;
    let l = Rect::new(b.x - 10.0 * s - lw2, r.y, lw2, r.h);
    let hot = ui.hover("update-later", 0, l);
    let down = ui.press("update-later", 0, l);
    pen.panel(l.scale_about_center(1.0 - 0.03 * down), &ink.button(l.h / 2.0, s, hot, down).faded(fade));
    pen.label_mid_center(later, l.x + l.w / 2.0, cy, 14.0, 600, ink.t(0.9 * fade));
    ui.hits.push((l, Hit::Close));

    let k = ui.motion.toward(motion::key("update-skip-shown", 0), skip, motion::FADE, motion::FADE, EASE_OUT);
    if k <= 0.001 {
        return;
    }
    let text = "Skip this version";
    let sw = pen.measure(text, 13.5, 500) + 48.0 * s;
    if r.x + sw > l.x - 8.0 * s {
        return;
    }
    let sk = Rect::new(r.x, r.y, sw, r.h);
    let hot = ui.hover("update-skip", 0, sk);
    let down = ui.press("update-skip", 0, sk);
    if hot > 0.0 {
        pen.panel(sk.scale_about_center(1.0 - 0.03 * down), &ink.pane(sk.h / 2.0, s, 0.0).faded(hot * fade * k));
    }
    let color = ink.t((0.5 + 0.4 * hot) * fade * k);
    pen.icon(Icon::BELL_OFF, sk.x + 22.0 * s, cy, 15.0, color);
    pen.label_mid(text, sk.x + 36.0 * s, cy, 13.5, 500, color);
    if skip {
        ui.hits.push((sk, Hit::RowKey(0, KeyCode::Char('s'))));
        ui.tip(sk, "Don't remind me about this version again");
    }
}
