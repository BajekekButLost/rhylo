use crossterm::event::KeyCode;

use super::dialogs::modal;
use super::icons::Icon;
use super::library_view::primary;
use super::motion::{self, EASE, EASE_OUT};
use super::paint::{NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color};
use super::previews::{FIRST_SLOT, Reel};
use super::syncs_view::dots;
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, Overlay};
use crate::covers::own::Shelf;
use crate::covers::store::Found;
use crate::ui::covers::{CoverPicker, Row, SAVE, Slot, Tile, View};
use crate::ui::draw::Target;

const TITLE: &str = "Choose animated artwork";
const IMAGE: Icon = Icon('\u{e0f6}');
const FOLDER: Icon = Icon('\u{e247}');
const LINK: Icon = Icon('\u{e102}');
const DROP: Icon = Icon('\u{e0c5}');
const ALERT: Icon = Icon('\u{e077}');

const TILE_MIN: f32 = 158.0;
const TILE_TEXT: f32 = 52.0;
const GAP: f32 = 18.0;
const HEAD: f32 = 50.0;
const FOOT: f32 = 44.0;
const RADIUS: f32 = 14.0;

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    let s = pen.scale;
    let size = ((full.w - 48.0 * s).min(1000.0 * s), (full.h - 48.0 * s).min(780.0 * s));
    let f = modal(ui, pen, full, size, TITLE, ink, open);
    ui.posters.keep();
    let foot = Rect::new(f.inner.x, f.inner.bottom() - FOOT * s, f.inner.w, FOOT * s);
    let body = Rect::new(f.inner.x, f.inner.y - 4.0 * s, f.inner.w, foot.y - f.inner.y - 4.0 * s);
    let list_w = body.w + 16.0 * s;
    let cols = (((list_w - 16.0 * s + GAP * s) / ((TILE_MIN + GAP) * s)).floor() as usize).max(1);
    let wall = app.wall();
    if let Overlay::Covers(p) = &mut app.overlay {
        p.columns = cols;
    }
    let app: &App = app;
    let Overlay::Covers(p) = &app.overlay else { return false };
    let mark = pen.layer.mark();
    let (view_in, view_dir) = ui.motion.enter(motion::key("covers-view", 0), (p.view == View::Add) as i64, motion::OPEN);
    match p.view {
        View::Grid => grid_page(ui, pen, p, body, foot, cols, wall, ink, f.fade),
        View::Add => add_page(ui, pen, p, body, foot, wall, ink, f.fade),
    }
    pen.layer.fade(mark, view_in);
    pen.layer.slide(mark, ((1.0 - view_in) * view_dir * 28.0 * s, 0.0));
    p.busy()
}

fn master(found: &Found) -> Option<Reel> {
    found.square.clone().or(found.tall.clone()).map(Reel::Master)
}

struct Face {
    title: String,
    sub: String,
    poster: Option<String>,
    reel: Option<Reel>,
    badge: Option<Icon>,
    tip: &'static str,
}

fn face(p: &CoverPicker, tile: &Tile, shelf: &Shelf) -> Face {
    match tile {
        Tile::Automatic => Face {
            title: "Automatic".into(),
            sub: match &p.auto {
                None => "Looking for the best match".into(),
                Some(None) => "Nothing found for this album".into(),
                Some(Some(f)) => p.offers.iter().find(|o| o.found.album_id == f.album_id).map_or_else(|| "Found on Apple Music".into(), |o| o.name.clone()),
            },
            poster: None,
            reel: p.auto.as_ref().and_then(|f| f.as_ref()).and_then(master),
            badge: Some(Icon::SPARKLES),
            tip: "Let Rhylo pick the animated cover",
        },
        Tile::Still => Face {
            title: "Still cover".into(),
            sub: "No animation for this album".into(),
            poster: None,
            reel: None,
            badge: Some(IMAGE),
            tip: "Keep the still cover for this album",
        },
        Tile::Apple(o) => Face {
            title: o.name.clone(),
            sub: o.year.as_ref().map_or_else(|| o.artist.clone(), |y| format!("{} · {y}", o.artist)),
            poster: o.poster.clone(),
            reel: master(&o.found),
            badge: None,
            tip: "Use for this album",
        },
        Tile::Add => Face {
            title: "Add your own".into(),
            sub: "A video or GIF, from a file or link".into(),
            poster: None,
            reel: None,
            badge: None,
            tip: "Add your own artwork",
        },
        Tile::Own(a) => Face {
            title: a.album.clone(),
            sub: a.clip().map(|c| c.from.clone()).unwrap_or_default(),
            poster: Some(shelf.poster(&a.id).to_string_lossy().into_owned()),
            reel: a.clip().map(|c| Reel::Master(shelf.clip_path(&a.id, c).to_string_lossy().into_owned())),
            badge: None,
            tip: "Use for this album",
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn grid_page(ui: &mut Ui, pen: &mut Pen, p: &CoverPicker, body: Rect, foot: Rect, cols: usize, wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let who = format!("For {} by {}", p.subject.album, p.subject.artist());
    pen.fitted_mid(&who, body.x, body.y + 6.0 * s, body.w, 13.0, 500, ink.t(0.55 * fade));
    let bar = Rect::new(body.x, body.y + 26.0 * s, body.w, 38.0 * s);
    ui.hits.push((bar, Hit::Search));
    super::field::draw(ui, pen, super::field::Field {
        rect: bar,
        text: p.search.text(),
        placeholder: "Search Apple Music for an album",
        edit: p.searching.then_some(&p.search),
        secret: false,
        id: motion::key("covers-search", 0),
        alpha: fade,
        icon: Some(Icon::SEARCH),
        save: None,
        clear: Some(Hit::ClearSearch),
    }, ink);

    let tiles = p.tiles();
    let split = CoverPicker::own_start(&tiles);
    let top = bar.bottom() + 10.0 * s;
    let list = Rect::new(body.x - 8.0 * s, top, body.w + 16.0 * s, body.bottom() - top);
    let pad = 8.0 * s;
    let gap = GAP * s;
    let side = (list.w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    let step = side + (TILE_TEXT + 12.0) * s;
    let first_rows = split.div_ceil(cols) as f32;
    let own_top = pad + first_rows * step + HEAD * s;
    let spot = |i: usize| {
        let (at, y) = if i < split { (i, pad) } else { (i - split, own_top) };
        (pad + (at % cols) as f32 * (side + gap), y + (at / cols) as f32 * step)
    };
    let total = if split == tiles.len() { pad + first_rows * step } else { own_top + (tiles.len() - split).div_ceil(cols) as f32 * step };
    let key = motion::key("covers-grid", 0);
    if ui.keyboard && !p.searching {
        let (_, y) = spot(p.selected.min(tiles.len() - 1));
        ui.scroll.reveal(key, y - pad, y + step, list.h);
    }
    let off = ui.scroll.view(key, list, total);
    let keep = ui.hits.len();
    pen.clip = list.clip();
    pen.edge = ui.scroll.edges(key, 28.0 * s);

    let shelf = Shelf::default();
    for (i, tile) in tiles.iter().enumerate() {
        let (x, y) = spot(i);
        let r = Rect::new(list.x + x, list.y + y - off, side, side);
        if r.y + step < list.y || r.y > list.bottom() {
            continue;
        }
        let f = face(p, tile, &shelf);
        let look = Look {
            chosen: p.is_chosen(tile),
            focused: ui.keyboard && !p.searching && p.selected == i,
            confirming: matches!(tile, Tile::Own(a) if p.confirm_remove.as_deref() == Some(a.id.as_str())),
        };
        draw_tile(ui, pen, i, tile, &f, r, list, look, wall, ink, fade);
    }
    if p.pending && p.offers.is_empty() {
        for i in split..cols.max(split) {
            let (x, y) = (pad + i as f32 * (side + gap), pad);
            let r = Rect::new(list.x + x, list.y + y - off, side, side);
            let pulse = 0.5 + 0.5 * (wall * 3.2 - i as f64 * 0.6).sin() as f32;
            let k = fade * (0.45 + 0.4 * pulse);
            pen.panel(r, &ink.pane(RADIUS * s, s, 0.0).faded(k));
            pen.fill(Rect::new(r.x, r.bottom() + 13.0 * s, side * 0.62, 11.0 * s), ink.t(0.08 * k), 5.5 * s);
            pen.fill(Rect::new(r.x, r.bottom() + 33.0 * s, side * 0.4, 9.0 * s), ink.t(0.05 * k), 4.5 * s);
        }
    }
    if !p.own.is_empty() {
        let head = list.y + pad + first_rows * step + 20.0 * s - off;
        let w = pen.label_mid("Your artwork", list.x + pad, head, 16.0, 700, ink.t(0.94 * fade));
        pen.label_mid(&p.own.len().to_string(), list.x + pad + w + 10.0 * s, head, 13.0, 600, ink.t(0.45 * fade));
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(keep, list);
    ui.scroll.indicator(pen, key, list, list.right() + 2.0 * s, ink, fade);
    grid_foot(pen, p, ui.dropping, foot, wall, ink, fade);
}

struct Look {
    chosen: bool,
    focused: bool,
    confirming: bool,
}

#[allow(clippy::too_many_arguments)]
fn draw_tile(ui: &mut Ui, pen: &mut Pen, i: usize, tile: &Tile, f: &Face, base: Rect, list: Rect, look: Look, wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let area = Rect::new(base.x, base.y, base.w, base.h + TILE_TEXT * s);
    let visible = area.intersect(&list).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    let invited = ui.dropping && *tile == Tile::Add;
    let invite = ui.motion.toward(motion::key("cover-invited", i), invited, motion::FADE, motion::FADE, EASE);
    let hot = ui.hover("cover-tile", i, visible).max(invite);
    let down = ui.press("cover-tile", i, visible);
    let lift = hot * (1.0 - down);
    let r = Rect::new(base.x, base.y - 2.0 * s * lift, base.w, base.h).scale_about_center(1.0 - 0.015 * down);
    let radius = RADIUS * s;
    let ring = ui.motion.latch(motion::key("cover-chosen", i), look.chosen, motion::FADE, motion::FADE, EASE_OUT);
    let focus = if look.focused { ui.focus } else { 0.0 };
    let halo = ring.max(focus).max(invite);
    pen.panel(r, &Panel {
        shadow: (5.0 + 12.0 * lift) * s,
        shadow_alpha: 0.14 + 0.12 * lift,
        ..ink.pane(radius, s, hot)
    }
    .faded(fade));
    let still = matches!(tile, Tile::Automatic | Tile::Still);
    if let Some(slot) = ui.art.current().filter(|_| still) {
        pen.picture(r, radius, fade, 0.0, slot);
    } else if let Some(at) = f.poster.as_deref().and_then(|p| ui.posters.get(p)) {
        let source = motion::key(f.poster.as_deref().unwrap_or_default(), 0);
        let k = ui.motion.toward(source, true, motion::OPEN, motion::CLOSE, EASE_OUT);
        pen.poster(r, radius, fade * k, at);
    } else {
        let icon = if *tile == Tile::Add { Icon::PLUS } else { Icon::FILM };
        let size = if *tile == Tile::Add { 30.0 } else { 26.0 };
        pen.icon(icon, r.x + r.w / 2.0, r.y + r.h / 2.0, size, ink.t((0.42 + 0.4 * hot) * fade));
    }

    let under = ui.menu.is_none() && ui.cursor.is_some_and(|(x, y)| visible.contains(x, y));
    let playing = f.reel.as_ref().filter(|_| under || look.focused);
    if let Some(reel) = playing
        && ui.reels[0].is_none()
    {
        ui.reels[0] = Some(reel.clone());
    }
    if let Some(live) = ui.live_reels[0].clone() {
        ui.last_reel = Some(live);
    }
    let last = ui.last_reel.clone().filter(|(reel, _)| f.reel.as_ref() == Some(reel));
    if let Some((_, aspect)) = last {
        let on = playing.is_some() && ui.live_reels[0].is_some();
        let k = ui.motion.toward(motion::key("cover-live", i), on, motion::OPEN, motion::FADE, EASE);
        pen.video(r, radius, fade * k, FIRST_SLOT, aspect);
    }
    if halo > 0.0 {
        let o = r.inset(-3.0 * s);
        pen.panel(o, &Panel {
            border: 2.0 * s,
            stroke: ink.a(0.9),
            ..Panel::flat([0.0; 4], radius + 3.0 * s)
        }
        .faded(halo * fade));
    }
    if let Some(icon) = f.badge {
        let d = 30.0 * s;
        let b = Rect::new(r.x + 9.0 * s, r.bottom() - 9.0 * s - d, d, d);
        pen.panel(b, &Panel { fill: [0.0, 0.0, 0.0, 0.52], ..ink.gloss([0.0; 4], d / 2.0, s) }.faded(fade));
        pen.icon(icon, b.x + d / 2.0, b.y + d / 2.0, 15.0, ink.t(0.95 * fade));
        if *tile == Tile::Automatic && f.sub.starts_with("Looking") {
            dots(pen, b.right() + 8.0 * s, b.y + d / 2.0, ink.t(0.9 * fade), wall, false);
        }
    }
    if ring > 0.01 {
        let w = pen.measure("In use", 11.5, 700) + 32.0 * s;
        let b = Rect::new(r.x + 9.0 * s, r.y + 9.0 * s, w, 24.0 * s);
        pen.panel(b, &Panel { shadow: 6.0 * s, shadow_alpha: 0.25, ..ink.gloss(ink.a(0.92), b.h / 2.0, s) }.faded(ring * fade));
        pen.icon(Icon::CHECK, b.x + 14.0 * s, b.y + b.h / 2.0, 12.0, ink.on_accent(ring * fade));
        pen.label_mid("In use", b.x + 23.0 * s, b.y + b.h / 2.0, 11.5, 700, ink.on_accent(ring * fade));
    }
    let ty = base.bottom() + 18.0 * s;
    pen.fitted_mid(&f.title, base.x + 2.0 * s, ty, base.w - 4.0 * s, 14.0, 600, ink.t((0.9 + 0.08 * hot) * fade));
    let (sub, color) = if look.confirming { ("Click the bin again to delete", ink.a(fade)) } else { (f.sub.as_str(), ink.t(0.54 * fade)) };
    pen.fitted_mid(sub, base.x + 2.0 * s, ty + 19.0 * s, base.w - 4.0 * s, 12.5, 500, color);
    ui.hits.push((area, Hit::Target(Target::Row(i))));
    ui.tip(area, f.tip);

    let reveal = if look.confirming { 1.0 } else { hot.max(focus) };
    if matches!(tile, Tile::Own(_)) && reveal > 0.01 {
        let d = 32.0 * s;
        let bin = Rect::new(base.right() - 8.0 * s - d, base.y + 8.0 * s, d, d);
        let own = ui.hover("cover-bin", i, bin);
        let pressed = ui.press("cover-bin", i, bin);
        let b = bin.scale_about_center((0.86 + 0.14 * reveal) * (1.0 - 0.08 * pressed));
        let (panel, color) = if look.confirming {
            (ink.gloss(ink.a(0.88 + 0.1 * own), b.h / 2.0, s), ink.on_accent(fade))
        } else {
            (Panel { fill: [0.0, 0.0, 0.0, 0.52 + 0.2 * own], ..ink.gloss([0.0; 4], b.h / 2.0, s) }, ink.t((0.8 + 0.2 * own) * reveal * fade))
        };
        pen.panel(b, &panel.faded(reveal * fade));
        pen.icon(Icon::TRASH, b.x + b.w / 2.0, b.y + b.h / 2.0, 15.0, color);
        ui.hits.push((bin, Hit::RowKey(i, KeyCode::Char('d'))));
        ui.tip(bin, if look.confirming { "Click again to delete" } else { "Delete this artwork" });
    }
}

#[allow(clippy::too_many_arguments)]
fn grid_foot(pen: &mut Pen, p: &CoverPicker, dropping: bool, r: Rect, wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = r.y + r.h / 2.0 + 4.0 * s;
    if let Some(e) = &p.error {
        pen.icon(ALERT, r.x + 8.0 * s, cy, 16.0, ink.a(fade));
        pen.fitted_mid(e, r.x + 26.0 * s, cy, r.w - 26.0 * s, 13.0, 600, ink.t(0.9 * fade));
        return;
    }
    if p.pending {
        dots(pen, r.x + 2.0 * s, cy, ink.a(fade), wall, false);
        pen.fitted_mid("Searching Apple Music", r.x + 30.0 * s, cy, r.w - 30.0 * s, 13.0, 500, ink.t(0.6 * fade));
        return;
    }
    if dropping {
        pen.fitted_mid("Drop it to use it as your own artwork", r.x, cy, r.w, 13.0, 600, ink.t(0.85 * fade));
        return;
    }
    let text = match p.offers.len() {
        0 => format!("Apple Music has no animated covers for “{}”. Try another search, or add your own.", p.term),
        1 => "1 animated cover on Apple Music. Point at it to preview it, click it to use it.".into(),
        n => format!("{n} animated covers on Apple Music. Point at one to preview it, click it to use it."),
    };
    pen.fitted_mid(&text, r.x, cy, r.w, 13.0, 500, ink.t(0.5 * fade));
}

#[allow(clippy::too_many_arguments)]
fn add_page(ui: &mut Ui, pen: &mut Pen, p: &CoverPicker, body: Rect, foot: Rect, wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let back = Rect::new(body.x - 6.0 * s, body.y, 36.0 * s, 36.0 * s);
    let hot = ui.hover("covers-back", 0, back);
    let down = ui.press("covers-back", 0, back);
    pen.panel(back.scale_about_center(1.0 - 0.05 * down), &ink.button(back.w / 2.0, s, hot, down).faded(fade));
    pen.icon(Icon::CHEVRON_LEFT, back.x + back.w / 2.0 - s, back.y + back.h / 2.0, 18.0, ink.t((0.8 + 0.2 * hot) * fade));
    ui.hits.push((back, Hit::Target(Target::Back)));
    ui.tip(back, "Back to the covers");
    let cy = back.y + back.h / 2.0;
    let x = back.right() + 14.0 * s;
    let w = pen.label_mid("Add your own", x, cy, 18.0, 700, ink.t(0.96 * fade));
    let room = body.right() - x - w - 30.0 * s;
    if room > 60.0 * s {
        let album = pen.fit(&format!("For {}", p.subject.album), 13.0, 500, room);
        pen.label_mid_right(&album, body.right(), cy, 13.0, 500, ink.t(0.55 * fade));
    }

    let top = back.bottom() + 14.0 * s;
    let list = Rect::new(body.x - 4.0 * s, top, body.w + 8.0 * s, body.bottom() - top);
    let gap = 16.0 * s;
    let across = list.w > 600.0 * s;
    let inner = list.w - 8.0 * s;
    let card_w = if across { (inner - gap) / 2.0 } else { inner };
    let extra = 132.0 * s;
    let room = if across { list.h - 8.0 * s - extra } else { 220.0 * s };
    let show = room.min(card_w - 36.0 * s).clamp(150.0 * s, 380.0 * s);
    let card_h = show + extra;
    let total = if across { card_h } else { card_h * 2.0 + gap } + 8.0 * s;
    let key = motion::key("covers-add", 0);
    let place = |i: usize| if across { (i as f32 * (card_w + gap), 0.0) } else { (0.0, i as f32 * (card_h + gap)) };
    if ui.keyboard && p.selected < SAVE {
        let (_, y) = place(p.selected / 2);
        ui.scroll.reveal(key, y, y + card_h + 8.0 * s, list.h);
    }
    let off = ui.scroll.view(key, list, total);
    let keep = ui.hits.len();
    pen.clip = list.clip();
    pen.edge = ui.scroll.edges(key, 28.0 * s);
    for i in 0..2 {
        if let Slot::Ready(d) = &p.slots[i].slot {
            ui.reels[i] = Some(Reel::Draft(d.path.clone(), d.clip.clone()));
        }
    }
    for i in 0..2 {
        let (x, y) = place(i);
        slot_card(ui, pen, p, i, Rect::new(list.x + 4.0 * s + x, list.y + 4.0 * s + y - off, card_w, card_h), show, wall, ink, fade);
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(keep, list);
    ui.scroll.indicator(pen, key, list, list.right() + 6.0 * s, ink, fade);

    let label = if p.saving { "Saving" } else if p.waiting { "Waiting for the video" } else { "Use artwork" };
    let bw = pen.measure(label, 14.0, 600) + 64.0 * s;
    let button = Rect::new(foot.right() - bw, foot.y + foot.h / 2.0 - 17.0 * s, bw, 42.0 * s);
    let focused = p.selected == SAVE && ui.keyboard;
    primary(ui, pen, button, label, Icon::CHECK, p.ready() && !p.saving, focused, "covers-save", ink, fade);
    ui.hits.push((button, Hit::Target(Target::Row(SAVE))));
    let cy = button.y + button.h / 2.0;
    let room = button.x - foot.x - 20.0 * s;
    match &p.error {
        Some(e) => {
            pen.icon(ALERT, foot.x + 8.0 * s, cy, 16.0, ink.a(fade));
            pen.fitted_mid(e, foot.x + 26.0 * s, cy, room - 26.0 * s, 13.0, 600, ink.t(0.9 * fade));
        }
        None => {
            pen.fitted_mid("One is enough: Rhylo crops it to fill the other shape.", foot.x, cy, room, 13.0, 500, ink.t(0.55 * fade));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn slot_card(ui: &mut Ui, pen: &mut Pen, p: &CoverPicker, i: usize, card: Rect, show: f32, wall: f64, ink: &Ink, fade: f32) {
    let s = pen.scale;
    pen.panel(card, &ink.pane(18.0 * s, s, 0.0).faded(fade));
    let form = &p.slots[i];
    let w = if i == 0 { show } else { show * 0.75 };
    let r = Rect::new(card.x + (card.w - w) / 2.0, card.y + 18.0 * s, w, show);
    let radius = RADIUS * s;
    let cx = r.x + r.w / 2.0;
    let mid = r.y + r.h / 2.0;
    let open = ui.dropping && matches!(form.slot, Slot::Empty | Slot::Failed(_));
    let invite = ui.motion.toward(motion::key("cover-invite", i), open, motion::FADE, motion::FADE, EASE);
    let well = ink.well(radius, s);
    pen.panel(r, &Panel {
        fill: mix_color(well.fill, ink.a(0.2), invite),
        stroke: mix_color(well.stroke, ink.a(0.9), invite),
        border: well.border * (1.0 + invite),
        ..well
    }
    .faded(fade));
    let live = ui.live_reels[i].as_ref().filter(|(reel, _)| ui.reels[i].as_ref() == Some(reel)).map(|(_, a)| *a);
    let other = 1 - i;
    let borrowed = ui.live_reels[other].as_ref().filter(|(reel, _)| ui.reels[other].as_ref() == Some(reel)).map(|(_, a)| *a);
    match &form.slot {
        Slot::Ready(_) => {
            let k = ui.motion.toward(motion::key("cover-slot", i), live.is_some(), motion::OPEN, motion::CLOSE, EASE_OUT);
            if let Some(aspect) = live {
                pen.video(r, radius, fade * k, FIRST_SLOT + i as u32, aspect);
            } else {
                dots(pen, cx - 7.5 * s, mid, ink.t(0.8 * fade), wall, false);
            }
        }
        Slot::Busy => {
            dots(pen, cx - 7.5 * s, mid - 10.0 * s, ink.a(fade), wall, false);
            let text = if form.text.starts_with("http") { "Downloading" } else { "Opening" };
            pen.label_mid_center(text, cx, mid + 14.0 * s, 13.0, 600, ink.t(0.75 * fade));
        }
        Slot::Failed(e) => {
            pen.icon(ALERT, cx, mid - 26.0 * s, 24.0, ink.a(fade));
            pen.paragraph(e, Rect::new(r.x + 14.0 * s, mid - 4.0 * s, r.w - 28.0 * s, 60.0 * s), 13.0, 600, ink.t(0.88 * fade), TextAlign::Center);
        }
        Slot::Empty => match borrowed {
            Some(aspect) => {
                pen.video(r, radius, 0.6 * fade, FIRST_SLOT + other as u32, aspect);
                let text = if i == 0 { "Cropped from the tall one" } else { "Cropped from the square one" };
                let text = pen.fit(text, 12.0, 600, r.w - 40.0 * s);
                let w = pen.measure(&text, 12.0, 600) + 22.0 * s;
                let b = Rect::new(cx - w / 2.0, r.bottom() - 36.0 * s, w, 24.0 * s);
                pen.panel(b, &Panel { fill: [0.0, 0.0, 0.0, 0.6], ..ink.gloss([0.0; 4], b.h / 2.0, s) }.faded(fade));
                pen.label_mid_center(&text, cx, b.y + b.h / 2.0, 12.0, 600, ink.t(0.95 * fade));
            }
            None => {
                pen.icon(DROP, cx, mid - 22.0 * s, 26.0, ink.t(0.5 * fade));
                pen.paragraph("Drop a video or GIF here", Rect::new(r.x + 14.0 * s, mid + 4.0 * s, r.w - 28.0 * s, 44.0 * s), 13.0, 500, ink.t(0.6 * fade), TextAlign::Center);
            }
        },
    }
    if !matches!(form.slot, Slot::Empty) {
        let d = 30.0 * s;
        let b = Rect::new(r.right() - 8.0 * s - d, r.y + 8.0 * s, d, d);
        let hot = ui.hover("cover-clear", i, b);
        let down = ui.press("cover-clear", i, b);
        pen.panel(b.scale_about_center(1.0 - 0.06 * down), &Panel { fill: [0.0, 0.0, 0.0, 0.52 + 0.2 * hot], ..ink.gloss([0.0; 4], d / 2.0, s) }.faded(fade));
        pen.icon(Icon::CLOSE, b.x + d / 2.0, b.y + d / 2.0, 15.0, ink.t((0.8 + 0.2 * hot) * fade));
        ui.hits.push((b, Hit::RowKey(i * 2, KeyCode::Delete)));
        ui.tip(b, "Remove");
    }

    let x = card.x + 18.0 * s;
    let cw = card.w - 36.0 * s;
    let ty = r.bottom() + 24.0 * s;
    let name = if i == 0 { "Square" } else { "Tall" };
    let lw = pen.label_mid(name, x, ty, 15.0, 700, ink.t(0.95 * fade));
    let hint = match (&form.slot, i) {
        (Slot::Ready(d), _) => format!("{} × {}", d.clip.width, d.clip.height),
        (_, 0) => "Shown next to the lyrics".into(),
        _ => "Recommended for the immersive cover".into(),
    };
    pen.fitted_mid(&hint, x + lw + 10.0 * s, ty, cw - lw - 10.0 * s, 12.5, 500, ink.t(0.54 * fade));

    let row = i * 2;
    let label = "Choose file";
    let bw = pen.measure(label, 13.0, 600) + 48.0 * s;
    let b = Rect::new(x, ty + 22.0 * s, bw, 38.0 * s);
    let hot = ui.hover("cover-browse", i, b);
    let down = ui.press("cover-browse", i, b);
    let focused = ui.keyboard && p.selected == row;
    debug_assert!(matches!(crate::ui::covers::ROWS[row], Row::Browse(slot) if slot == i));
    if focused {
        let o = b.inset(-3.0 * s);
        pen.panel(o, &Panel { stroke: ink.a(0.8), border: 2.0 * s, ..Panel::flat([0.0; 4], o.h / 2.0) }.faded(ui.focus * fade));
    }
    let shape = b.scale_about_center(1.0 - 0.02 * down);
    pen.panel(shape, &ink.button(shape.h / 2.0, s, hot, down).faded(fade));
    pen.icon(FOLDER, b.x + 19.0 * s, b.y + b.h / 2.0, 15.0, ink.t((0.75 + 0.2 * hot) * fade));
    pen.label_mid(label, b.x + 33.0 * s, b.y + b.h / 2.0, 13.0, 600, ink.t(0.94 * fade));
    ui.hits.push((b, Hit::Target(Target::Row(row))));

    let field = Rect::new(b.right() + 10.0 * s, b.y, x + cw - b.right() - 10.0 * s, b.h);
    let edit = p.editing.as_ref().filter(|_| p.selected == row + 1);
    if edit.is_none() {
        ui.hits.push((field, Hit::Target(Target::Row(row + 1))));
    }
    if ui.keyboard && p.selected == row + 1 && edit.is_none() {
        let o = field.inset(-3.0 * s);
        pen.panel(o, &Panel { stroke: ink.a(0.8), border: 2.0 * s, ..Panel::flat([0.0; 4], 13.0 * s) }.faded(ui.focus * fade));
    }
    super::field::draw(ui, pen, super::field::Field {
        rect: field,
        text: &form.text,
        placeholder: "Link or file path",
        edit,
        secret: false,
        id: motion::key("covers-field", i),
        alpha: fade,
        icon: Some(LINK),
        save: Some(Hit::RowKey(row + 1, KeyCode::Enter)),
        clear: None,
    }, ink);
}
