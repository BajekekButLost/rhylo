use super::icons::Icon;
use super::motion::{self, EASE_OUT};
use super::paint::{Color, NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color, rgba, with_alpha};
use super::ui::{Hit, Ink, Ui};
use crate::app::App;
use crate::config::PlayerMode;
use crate::player::{PlayerInfo, Status};
use crate::ui::draw;

const WIDTH: f32 = 312.0;
const HEAD: f32 = 44.0;
const ROW: f32 = 52.0;
const PAD: f32 = 6.0;
const SEP: f32 = 13.0;
const EMPTY: f32 = 128.0;
const RADIUS: f32 = 18.0;
const EDGE: f32 = 12.0;
const MAX_H: f32 = 460.0;

pub struct Face {
    pub rect: Rect,
    pub icon: Icon,
    pub label: String,
    pub color: Color,
    pub hot: f32,
    pub down: f32,
    pub alpha: f32,
}

#[derive(Default)]
pub struct Popover {
    pub open: bool,
    pub focus: usize,
    pub k: f32,
    pub face: Option<Face>,
    pub area: Option<Rect>,
}

impl Popover {
    pub fn show(&mut self, app: &App) {
        self.open = true;
        self.focus = draw::player_rows(app).iter().position(|r| r.chosen).unwrap_or(0);
    }

    pub fn covers(&self, at: Option<(f32, f32)>) -> bool {
        self.k > 0.0 && self.area.zip(at).is_some_and(|(r, (x, y))| r.contains(x, y))
    }
}

enum Badge {
    Icon(Icon),
    Letter(String),
}

struct Row<'a> {
    badge: Badge,
    title: &'a str,
    tag: Option<&'a str>,
    line: Vec<(String, bool)>,
    chosen: bool,
    glow: bool,
    status: Option<Status>,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn blend(a: &Panel, b: &Panel, t: f32) -> Panel {
    Panel {
        fill: mix_color(a.fill, b.fill, t),
        radius: lerp(a.radius, b.radius, t),
        border: lerp(a.border, b.border, t),
        stroke: mix_color(a.stroke, b.stroke, t),
        shadow: lerp(a.shadow, b.shadow, t),
        shadow_alpha: lerp(a.shadow_alpha, b.shadow_alpha, t),
        glass: lerp(a.glass, b.glass, t),
        rim: lerp(a.rim, b.rim, t),
        sheen: lerp(a.sheen, b.sheen, t),
        cap: if a.cap > 0.0 && b.cap > 0.0 { lerp(a.cap, b.cap, t) } else { a.cap.max(b.cap) },
        inset: lerp(a.inset, b.inset, t),
    }
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &App, full: Rect, ink: &Ink) {
    let k = ui.popover.k;
    let face = ui.popover.face.as_ref().map(|f| (f.rect, f.icon, f.label.clone(), f.color, (f.hot, f.down, f.alpha)));
    let Some((chip, icon, label, color, (hot, down, alpha))) = face.filter(|_| k > 0.0) else {
        ui.popover.area = None;
        return;
    };
    let s = pen.scale;
    let open = ui.popover.open;
    let players = &app.players;
    let n = players.len();
    let body = ROW + SEP + if n == 0 { EMPTY } else { n as f32 * ROW } + PAD;
    let room = (chip.bottom() - full.y - EDGE * s).max(chip.h);
    let want = ((HEAD + body) * s).min(MAX_H * s).min(room);
    let h = ui.motion.glide(motion::key("player-pop-h", 0), want, !open || k < 1.0);
    let w = (WIDTH * s).max(chip.w).min(full.w - EDGE * s * 2.0);
    let x = chip.x.min(full.right() - EDGE * s - w).max(full.x + EDGE * s);
    let panel = Rect::new(x, chip.bottom() - h, w, h);

    let kw = (k / 0.8).min(1.0);
    let sh = lerp(chip.h, panel.h, k);
    let shape = Rect::new(lerp(chip.x, panel.x, kw), chip.bottom() - sh, lerp(chip.w, panel.w, kw), sh);
    ui.popover.area = Some(shape);
    let from = ink.bar_chip(chip.h / 2.0, s, hot, down);
    let to = Panel {
        shadow: 22.0 * s,
        shadow_alpha: 0.34,
        ..ink.panel(RADIUS * s, s)
    };
    let look = Panel {
        radius: lerp(chip.h / 2.0, RADIUS * s, k).min(shape.h / 2.0).min(shape.w / 2.0),
        ..blend(&from, &to, k)
    };
    pen.chunk();
    pen.panel(shape, &look.faded(lerp(alpha, 1.0, k)));

    let leave = (1.0 - k / 0.3).clamp(0.0, 1.0);
    if leave > 0.0 {
        pen.clip = shape.clip();
        let at = Rect::new(shape.x, shape.bottom() - chip.h, chip.w, chip.h);
        ui.status_content(pen, at, Some(icon), &label, with_alpha(color, color[3] * leave));
        pen.clip = NO_CLIP;
    }

    let fade = EASE_OUT.ease(((k - 0.4) / 0.6).clamp(0.0, 1.0));
    if open {
        ui.hits.push((panel, Hit::PlayerArea));
    }
    let key = motion::key("player-pop-list", 0);
    let list = Rect::new(panel.x, panel.y + HEAD * s, panel.w, panel.h - HEAD * s);
    let total = body * s;
    let pad = PAD * s;
    let top = |i: usize| if i == 0 { 0.0 } else { (ROW + SEP + (i - 1) as f32 * ROW) * s };
    let focus = ui.popover.focus.min(n);
    if ui.keyboard && open {
        ui.scroll.reveal(key, top(focus), top(focus) + ROW * s + pad, list.h);
    }
    let off = ui.scroll.view(key, list, total);
    if fade <= 0.001 {
        return;
    }
    let mark = pen.layer.mark();
    pen.clip = shape.clip();
    let cy = panel.y + HEAD * s / 2.0 + 3.0 * s;
    pen.label_mid("Players", panel.x + 16.0 * s, cy, 14.0, 700, ink.t(0.95 * fade));
    if n > 0 {
        let count = if n == 1 { "1 running".to_string() } else { format!("{n} running") };
        pen.label_mid_right(&count, panel.right() - 16.0 * s, cy, 11.5, 500, ink.t(0.45 * fade));
    }

    let Some(view) = list.intersect(&shape) else {
        pen.clip = NO_CLIP;
        return;
    };
    pen.clip = view.clip();
    pen.edge = ui.scroll.edges(key, 18.0 * s);
    let keep = ui.hits.len();
    let rx = panel.x + pad;
    let rw = panel.w - pad * 2.0;
    let origin = list.y - off;
    let rows = draw::player_rows(app);

    let auto_on = app.cfg.player.mode == PlayerMode::Auto;
    let following = rows.iter().skip(1).position(|r| r.following).and_then(|i| players.get(i)).map(|p| p.display_name());
    let auto_line = match (&following, auto_on) {
        (Some(name), true) => vec![("Following ".to_string(), false), (name.clone(), true)],
        _ => vec![("Follows whichever player is active".to_string(), false)],
    };
    let auto = Rect::new(rx, origin, rw, ROW * s);
    row(
        ui,
        pen,
        auto,
        Row {
            badge: Badge::Icon(Icon::RADAR),
            title: "Automatic",
            tag: None,
            line: auto_line,
            chosen: auto_on,
            glow: auto_on,
            status: None,
        },
        (0, open),
        ink,
        fade,
    );
    if open {
        ui.hits.push((auto, Hit::PlayerPick(0)));
        let preferred = app.cfg.player.preferred.join(", ");
        if !preferred.is_empty() {
            ui.tip(auto, &format!("Prefers {preferred}"));
        }
    }

    let sep_y = origin + (ROW + SEP / 2.0) * s;
    pen.fill(Rect::new(rx + 10.0 * s, sep_y, rw - 20.0 * s, s.max(1.0)), ink.t(0.09 * fade), 0.0);

    if n == 0 {
        empty(pen, Rect::new(rx, origin + top(1), rw, EMPTY * s), app.player_error.as_deref(), ink, fade);
    }
    for (i, p) in players.iter().enumerate() {
        let Some(info) = rows.get(i + 1) else { continue };
        let slot = motion::key(&p.bus, 0) as usize;
        let y = ui.motion.glide(motion::key("player-pop-y", slot), top(i + 1), !open || k < 1.0);
        let arrive = ui.motion.toward(motion::key("player-pop-in", slot), true, motion::OPEN, motion::CLOSE, EASE_OUT);
        let r = Rect::new(rx, origin + y + (1.0 - arrive) * 6.0 * s, rw, ROW * s);
        if r.bottom() < view.y || r.y > view.bottom() {
            continue;
        }
        row(
            ui,
            pen,
            r,
            Row {
                badge: Badge::Letter(initial(&info.name)),
                title: &info.name,
                tag: (info.following && auto_on).then_some("Following"),
                line: line(p),
                chosen: info.chosen,
                glow: p.status == Status::Playing,
                status: Some(p.status),
            },
            (slot, open),
            ink,
            fade * arrive,
        );
        if open {
            ui.hits.push((r, Hit::PlayerPick(i + 1)));
            ui.tip(r, &meta(p));
        }
    }

    if open && ui.focus > 0.0 {
        let fy = ui.motion.glide(motion::key("player-pop-focus", 0), top(focus), false);
        let ring = Rect::new(rx - 2.0 * s, origin + fy - 2.0 * s, rw + 4.0 * s, ROW * s + 4.0 * s);
        pen.panel(ring, &Panel {
            border: 2.0 * s,
            stroke: ink.a(0.85 * ui.focus * fade),
            ..Panel::flat([0.0; 4], 14.0 * s)
        });
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(keep, view);
    ui.scroll.indicator(pen, key, view, view.right() - 5.0 * s, ink, fade);
    pen.layer.slide(mark, (0.0, (1.0 - fade) * 8.0 * s));
}

fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

fn line(p: &PlayerInfo) -> Vec<(String, bool)> {
    let word = match p.status {
        Status::Playing => "Playing",
        Status::Paused => "Paused",
        Status::Stopped => "Stopped",
    };
    let rest = match &p.now_playing {
        Some(np) => format!("  ·  {np}"),
        None => "  ·  Nothing loaded".to_string(),
    };
    vec![(word.to_string(), p.status == Status::Playing), (rest, false)]
}

fn meta(p: &PlayerInfo) -> String {
    let mut out = p.process.clone().unwrap_or_else(|| p.short_bus().to_string());
    if let Some(pid) = p.pid {
        out.push_str(&format!("  ·  pid {pid}"));
    }
    out
}

fn row(ui: &mut Ui, pen: &mut Pen, r: Rect, c: Row, (slot, live): (usize, bool), ink: &Ink, fade: f32) {
    let s = pen.scale;
    if fade <= 0.001 {
        return;
    }
    let hot = if live { ui.hover("player-pop-row", slot, r) } else { 0.0 };
    let down = if live { ui.press("player-pop-row", slot, r) } else { 0.0 };
    let lit = ui.motion.latch(motion::key("player-pop-chosen", slot), c.chosen, motion::FADE, motion::FADE, EASE_OUT);
    let glow = ui.motion.latch(motion::key("player-pop-glow", slot), c.glow, motion::FADE, motion::FADE, EASE_OUT);
    let b = r.scale_about_center(1.0 - 0.02 * down);
    let cy = b.y + b.h / 2.0;
    pen.panel(b, &Panel {
        fill: mix_color(ink.t(0.075 * hot), ink.a(0.2 + 0.07 * hot), lit),
        border: s.max(1.0),
        stroke: ink.rim(0.12 * hot + 0.22 * lit),
        rim: 1.0,
        sheen: 0.02 * (hot + lit).min(1.0),
        inset: 0.35 * down,
        ..Panel::flat([0.0; 4], 13.0 * s)
    }
    .faded(fade));

    let badge = Rect::new(b.x + 9.0 * s, cy - 17.0 * s, 34.0 * s, 34.0 * s);
    let plain = ink.button(badge.w / 2.0, s, hot, 0.0);
    pen.panel(badge, &Panel {
        fill: mix_color(plain.fill, ink.a(0.34), glow),
        stroke: mix_color(plain.stroke, ink.rim(0.42), glow),
        ..plain
    }
    .faded(fade));
    let mark = mix_color(ink.t(0.68 * fade), ink.t(0.98 * fade), glow);
    let (bx, by) = (badge.x + badge.w / 2.0, badge.y + badge.h / 2.0);
    match &c.badge {
        Badge::Icon(i) => pen.icon(*i, bx, by, 16.0, mark),
        Badge::Letter(l) => {
            pen.label_mid_center(l, bx, by, 14.0, 700, mark);
        }
    }
    if let Some(status) = c.status.filter(|s| *s != Status::Stopped) {
        let ring = Rect::new(badge.right() - 10.0 * s, badge.bottom() - 10.0 * s, 11.0 * s, 11.0 * s);
        pen.fill(ring, rgba(ink.tint, 0.92 * fade), ring.w / 2.0);
        let dot = ring.inset(2.0 * s);
        let color = if status == Status::Playing { rgba(ink.bright(), fade) } else { ink.t(0.5 * fade) };
        pen.fill(dot, color, dot.w / 2.0);
    }

    let check = Rect::new(b.right() - 12.0 * s - 20.0 * s, cy - 10.0 * s, 20.0 * s, 20.0 * s);
    let tx = badge.right() + 11.0 * s;
    let right = check.x - 10.0 * s;
    let title_y = cy - 8.5 * s;
    let line_y = cy + 9.5 * s;
    let tag_w = c.tag.map(|t| pen.measure(t, 10.5, 700) + 14.0 * s).unwrap_or(0.0);
    let title_max = (right - tx - if tag_w > 0.0 { tag_w + 6.0 * s } else { 0.0 }).max(40.0 * s);
    let tw = pen.fitted_mid(c.title, tx, title_y, title_max, 13.5, 600, ink.t(0.96 * fade));
    if let Some(t) = c.tag {
        let chip = Rect::new(tx + tw + 6.0 * s, title_y - 8.0 * s, tag_w, 16.0 * s);
        pen.panel(chip, &ink.tinted(chip.h / 2.0, s, 0.0).faded(fade));
        pen.label_mid_center(t, chip.x + chip.w / 2.0, title_y, 10.5, 700, ink.t(0.92 * fade));
    }
    let mut lx = tx;
    for (text, strong) in &c.line {
        let room = right - lx;
        if room < 16.0 * s {
            break;
        }
        let color = if *strong { rgba(ink.bright(), 0.95 * fade) } else { ink.t(0.55 * fade) };
        lx += pen.fitted_mid(text, lx, line_y, room, 11.5, if *strong { 600 } else { 500 }, color);
    }

    let idle = hot * (1.0 - lit);
    if idle > 0.001 {
        pen.panel(check, &Panel {
            stroke: ink.rim(0.3),
            ..ink.well(check.w / 2.0, s)
        }
        .faded(fade * idle));
    }
    if lit > 0.001 {
        let d = check.w * (0.6 + 0.4 * lit);
        let dot = Rect::new(check.x + (check.w - d) / 2.0, check.y + (check.h - d) / 2.0, d, d);
        pen.panel(dot, &Panel {
            shadow: 6.0 * s,
            shadow_alpha: 0.3,
            ..ink.gloss(ink.a(0.92), d / 2.0, s)
        }
        .faded(fade * lit));
        pen.icon(Icon::CHECK, check.x + check.w / 2.0, cy, 12.0 * (0.7 + 0.3 * lit), ink.on_accent(fade * lit));
    }
}

fn empty(pen: &mut Pen, r: Rect, error: Option<&str>, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cx = r.x + r.w / 2.0;
    let lens = Rect::new(cx - 19.0 * s, r.y + 12.0 * s, 38.0 * s, 38.0 * s);
    pen.panel(lens, &ink.button(lens.w / 2.0, s, 0.0, 0.0).faded(fade));
    pen.icon(Icon::PLAYER, cx, lens.y + lens.h / 2.0, 17.0, ink.t(0.7 * fade));
    pen.label_mid_center("No players running", cx, lens.bottom() + 16.0 * s, 13.5, 600, ink.t(0.92 * fade));
    let text = error.unwrap_or("Start music in any app that supports MPRIS and it shows up here.");
    let body = Rect::new(r.x + 22.0 * s, lens.bottom() + 30.0 * s, r.w - 44.0 * s, 36.0 * s);
    pen.paragraph(text, body, 11.5, 500, ink.t(0.5 * fade), TextAlign::Center);
}
