use crossterm::event::KeyCode;

use super::dialogs::framed;
use super::icons::Icon;
use super::motion::{self, EASE_OUT};
use super::paint::{NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color, rgba};
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, Overlay};
use crate::providers::provider_name;
use crate::ui::draw::{self, Target};
use crate::ui::settings::{self, Direct, Item, Kind, Section, SettingsAction, SettingsState};
use crate::ui::settings_search::{self, Found, Search, Spot};

const SIDEBAR: f32 = 212.0;
const RAIL: f32 = 48.0;
const COLLAPSE_BELOW: f32 = 720.0;
const NAV_ROW: f32 = 38.0;
const CONTROL_W: f32 = 300.0;
const HERO: f32 = 172.0;
const NOTES_GAP: f32 = 30.0;
const NOTES_HEAD: f32 = 40.0;
const NOTES_PAD: f32 = 22.0;

const SEARCH_H: f32 = 34.0;
const SEARCH_GAP: f32 = 12.0;
const RESULT_ROW: f32 = 34.0;
const RESULT_HEAD: f32 = 26.0;
const RESULT_GAP: f32 = 10.0;
const FOUND_HOLD: f32 = 1.2;
const FOUND_FADE: f32 = 0.6;
const FOUND_MARGIN: f32 = 32.0;

struct RowBox {
    y: f32,
    h: f32,
    desc_h: f32,
}

#[derive(Default)]
pub struct Results {
    query: String,
    order: Vec<String>,
    ndi: Option<crate::config::NdiResolution>,
    list: Vec<Found>,
    opens: u32,
}

impl Results {
    fn refresh(&mut self, cfg: &crate::config::Config, state: &SettingsState) {
        let order = crate::providers::ordered_ids(cfg);
        let query = state.search.query();
        let ndi = cfg.ndi.enabled.then_some(cfg.ndi.resolution);
        if self.query != query || self.order != order || self.ndi != ndi {
            self.list = settings_search::search(cfg, state.pixel, query);
            self.query = query.to_string();
            self.order = order;
            self.ndi = ndi;
        }
    }
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    let s = pen.scale;
    let Overlay::Settings(state) = &app.overlay else { return false };
    let state = state.clone();
    let w = (full.w - 48.0 * s).min(1100.0 * s).min(full.w - 32.0 * s);
    let h = (full.h - 48.0 * s).min(780.0 * s).min(full.h - 32.0 * s);
    let k = ui.dock_k;
    let card = full.centered(w, h);
    let side = ui.dock;
    let lerp = |a: f32, b: f32| a + (b - a) * k;
    let area = Rect::new(lerp(card.x, side.x), lerp(card.y, side.y), lerp(card.w, side.w), lerp(card.h, side.h));
    let f = framed(ui, pen, area, "Settings", ink, open, 1.0 - k);
    let fade = f.fade;
    let dock = Rect::new(f.close.x - 40.0 * s, f.close.y, f.close.w, f.close.h);
    let dock_hot = ui.hover("dock", 0, dock);
    let dock_down = ui.press("dock", 0, dock);
    pen.panel(dock.scale_about_center(1.0 - 0.06 * dock_down), &ink.button(dock.w / 2.0, s, dock_hot, dock_down).faded(fade));
    let docked = ui.docked;
    let bottom = ui.dock_bottom > 0.5;
    let glyph = match (docked, bottom) {
        (true, false) => Icon::UNDOCK,
        (false, false) => Icon::DOCK_RIGHT,
        (true, true) => Icon::UNDOCK_BOTTOM,
        (false, true) => Icon::DOCK_BOTTOM,
    };
    pen.icon(glyph, dock.x + dock.w / 2.0, dock.y + dock.h / 2.0, 17.0, ink.t((0.72 + 0.26 * dock_hot) * fade));
    ui.hits.push((dock, Hit::Dock));
    ui.tip(dock, match (docked, bottom) {
        (true, _) => "Back to the middle",
        (false, false) => "Snap to the side and preview the lyrics",
        (false, true) => "Snap to the bottom and preview the lyrics",
    });
    let secs = state.sections(&app.cfg);
    let section = state.section.min(secs.len() - 1);
    let items = state.items(&app.cfg);
    let selected = state.item.min(items.len().saturating_sub(1));

    let narrow = f.inner.w < COLLAPSE_BELOW * s;
    if ui.nav_narrow != Some(narrow) {
        ui.nav_narrow = Some(narrow);
        ui.nav_choice = None;
    }
    let finding = state.search.active();
    let collapsed = ui.nav_choice.unwrap_or(narrow) && !finding && !state.search.focused;
    ui.nav_collapsed = collapsed;
    let fold = ui.motion.latch(motion::key("settings-nav-fold", 0), collapsed, motion::OPEN, motion::CLOSE, EASE_OUT);
    let label_alpha = (1.0 - fold * 1.6).clamp(0.0, 1.0);
    let nav_w = motion_mix(SIDEBAR, RAIL, fold) * s;
    let search = Rect::new(f.inner.x - 10.0 * s, f.inner.y, nav_w, SEARCH_H * s);
    search_bar(ui, pen, &state.search, search, label_alpha, ink, fade);
    let nav_top = search.bottom() + SEARCH_GAP * s;
    let nav = Rect::new(search.x, nav_top, nav_w, f.inner.bottom() - NAV_ROW * s - 12.0 * s - nav_top);
    let swap = ui.motion.latch(motion::key("settings-results", 0), finding, motion::FADE, motion::FADE, motion::EASE);
    if swap < 0.5 {
        categories(ui, pen, &secs, section, nav, collapsed, label_alpha, !finding, ink, fade * (1.0 - swap * 2.0));
    } else {
        results(ui, pen, app, &state, nav, finding, ink, fade * (swap * 2.0 - 1.0) * label_alpha);
    }
    fold_button(ui, pen, Rect::new(nav.x, f.inner.bottom() - (NAV_ROW - 4.0) * s, nav.w, (NAV_ROW - 4.0) * s), collapsed, label_alpha, ink, fade);
    pen.fill(Rect::new(nav.right() + 14.0 * s, f.inner.y, s.max(1.0), f.inner.h - 30.0 * s), ink.t(0.08 * fade), 0.0);

    let body = Rect::new(nav.right() + 36.0 * s, f.inner.y, f.inner.right() - nav.right() - 36.0 * s, f.inner.h);
    let mut top = body.y;
    let mark = pen.layer.mark();
    let (sec_in, sec_dir) = ui.motion.enter(motion::key("settings-section", 0), section as i64, motion::OPEN);
    let page = state.page.as_ref().and_then(|id| crate::providers::KNOWN_PROVIDERS.iter().position(|p| p.id == id.as_str())).map_or(0, |i| i as i64 + 1);
    let (page_in, page_dir) = ui.motion.enter(motion::key("settings-page", 0), page, motion::OPEN);
    match &state.page {
        Some(id) => {
            let back = Rect::new(body.x - 8.0 * s, top - 4.0 * s, 34.0 * s, 34.0 * s);
            let hot = ui.hover("crumb", 0, back);
            let down = ui.press("crumb", 0, back);
            pen.panel(back.scale_about_center(1.0 - 0.04 * down), &ink.button(back.w / 2.0, s, hot, down).faded(fade));
            pen.icon(Icon::CHEVRON_LEFT, back.x + back.w / 2.0, back.y + back.h / 2.0, 18.0, ink.t(0.9 * fade));
            ui.hits.push((back, Hit::Target(Target::Back)));
            ui.tip(back, "Back to Providers");
            let bc = back.y + back.h / 2.0;
            pen.label_mid("Providers", back.right() + 12.0 * s, bc - 11.0 * s, 13.0, 500, ink.t(0.5 * fade));
            pen.label_mid(provider_name(id), back.right() + 12.0 * s, bc + 8.0 * s, 20.0, 700, ink.t(0.96 * fade));
            top += 56.0 * s;
        }
        None => {
            let w = pen.label(secs[section].title, body.x, top - 2.0 * s, 22.0, 700, ink.t(0.96 * fade));
            if secs[section].title == "Providers" {
                let x = body.x + w + 16.0 * s;
                pen.fitted_mid(
                    "Lyrics come from the first provider that has them.",
                    x,
                    top + 13.0 * s,
                    body.right() - x,
                    13.0,
                    500,
                    ink.t(0.5 * fade),
                );
            }
            top += 46.0 * s;
        }
    }

    let list = Rect::new(body.x, top, body.w, body.bottom() - top - 4.0 * s);
    let control_w = CONTROL_W.min(body.w * 0.42 / s) * s;
    let text_w = list.w - control_w - 56.0 * s;
    let mut boxes = Vec::with_capacity(items.len());
    let mut y = 0.0;
    let keyboard = ui.keyboard && !state.search.focused;
    let focus = ui.motion.toward(motion::key("settings-focus", 0), keyboard, motion::HOVER_IN, motion::HOVER_OUT, motion::EASE);
    for (i, it) in items.iter().enumerate() {
        let desc = row_desc(app, &state, &items, it, i, selected, keyboard);
        let desc_h = if desc.is_empty() { 0.0 } else { pen.shape(&desc, 12.5, 500, Some(text_w), TextAlign::Left).height };
        let h = (14.0 + 21.0) * s + if desc_h > 0.0 { desc_h + 4.0 * s } else { 0.0 } + 14.0 * s;
        let h = h.max(58.0 * s);
        boxes.push(RowBox { y, h, desc_h });
        y += h;
    }
    let total = y;
    let about = state.page.is_none() && secs[section].title == "About";
    let ndi = (state.page.is_none() && secs[section].title == crate::ui::ndi_settings::SECTION).then(|| ui.ndi.clone());
    let lead = match &ndi {
        Some(page) => super::ndi_view::height(pen, page, list.w),
        None if about => HERO * s,
        None => 0.0,
    };
    let updates = state.page.is_none() && secs[section].title == settings::UPDATES_SECTION;
    let notes_w = list.w - NOTES_PAD * 2.0 * s;
    let notes_h = match app.update_release().filter(|r| updates && !r.notes.is_empty()) {
        Some(r) => super::notes_view::height(ui, pen, &r.notes, notes_w, ink),
        None => 0.0,
    };
    let trail = if notes_h > 0.0 { (NOTES_GAP + NOTES_HEAD) * s + notes_h + NOTES_PAD * 2.0 * s } else { 0.0 };
    let sel_box = boxes.get(selected).map(|b| (b.y, b.h)).unwrap_or((0.0, 0.0));
    let scroll_key = motion::key(&format!("scroll-{section}-{}", state.page.as_deref().unwrap_or("")), 0);
    if keyboard {
        ui.scroll.reveal(scroll_key, lead + sel_box.0, lead + sel_box.0 + sel_box.1, list.h);
    }
    let found = state.search.opened.as_ref().is_some_and(|spot| is_open(&state, spot));
    if ui.results.opens != state.search.opens {
        ui.results.opens = state.search.opens;
        if found {
            let margin = FOUND_MARGIN * s;
            ui.scroll.extent(scroll_key, list.h, lead + total + trail);
            ui.scroll.reveal(scroll_key, lead + sel_box.0 - margin, lead + sel_box.0 + sel_box.1 + margin, list.h);
        }
    }
    let (held, _) = ui.motion.enter(motion::key("found-hold", 0), state.search.opens as i64, FOUND_HOLD);
    let flash = ui.motion.toward(motion::key("found-flash", 0), found && held < 0.999, motion::HOVER_IN, FOUND_FADE, motion::EASE);
    let offset = ui.scroll.view(scroll_key, list, lead + total + trail);
    let list_keep = ui.hits.len();

    let defaults = crate::config::Config::default();
    let card = Rect::new(list.x, list.y - offset + lead, list.w, total);
    let clip = [list.x - 2.0 * s, list.y - 8.0 * s, list.right() + 2.0 * s, list.bottom()];
    pen.clip = clip;
    pen.edge = ui.scroll.edges(scroll_key, 28.0 * s);
    if about {
        hero(ui, pen, Rect::new(list.x, list.y - offset, list.w, lead), ink, fade);
    }
    if let Some(page) = &ndi {
        super::ndi_view::draw(ui, pen, page, Rect::new(list.x, list.y - offset, list.w, lead), list, ink, fade);
    }
    pen.panel(card, &ink.pane(18.0 * s, s, 0.0).faded(fade));
    let sel_y = ui.motion.glide(motion::key("sel-y", section), sel_box.0, false);
    let sel_h = ui.motion.glide(motion::key("sel-h", section), sel_box.1, false);
    let mark_k = if found { focus.max(flash) } else { focus };
    if !items.is_empty() && mark_k > 0.0 {
        let (y, h) = if found { sel_box } else { (sel_y, sel_h) };
        let r = Rect::new(card.x + 4.0 * s, card.y + y + 4.0 * s, card.w - 8.0 * s, h - 8.0 * s);
        pen.panel(r, &ink.tinted(14.0 * s, s, 0.0).faded(mark_k * fade));
    }
    for (i, (it, b)) in items.iter().zip(&boxes).enumerate() {
        let r = Rect::new(card.x, card.y + b.y, card.w, b.h);
        if r.bottom() < list.y || r.y > list.bottom() {
            continue;
        }
        if i > 0 {
            pen.fill(Rect::new(r.x + 18.0 * s, r.y, r.w - 36.0 * s, s.max(1.0)), ink.t(0.06 * fade), 0.0);
        }
        let visible = Rect::new(r.x, r.y.max(list.y), r.w, (r.bottom().min(list.bottom()) - r.y.max(list.y)).max(0.0));
        let hot = ui.hover("set-row", i, visible);
        let dim = if i == selected { 1.0 - mark_k } else { 1.0 };
        if hot > 0.0 && dim > 0.0 && !matches!(it.kind, Kind::Info) {
            let down = ui.press("set-row", i, visible);
            let pane = Rect::new(r.x + 4.0 * s, r.y + 4.0 * s, r.w - 8.0 * s, r.h - 8.0 * s).scale_about_center(1.0 - 0.006 * down);
            pen.panel(pane, &Panel { inset: 0.35 * down, ..ink.pane(14.0 * s, s, 0.0) }.faded(hot * dim * fade));
        }
        let row_hit = match &it.kind {
            Kind::Toggle { .. } | Kind::Text { .. } | Kind::Action(_) | Kind::Provider(_) | Kind::Preset { .. } => Hit::Key(i, KeyCode::Enter),
            _ => Hit::Target(Target::Row(i)),
        };
        ui.hits.push((visible, row_hit));
        let is_sel = i == selected;
        let focused = is_sel && keyboard;
        let label_y = r.y + 14.0 * s;
        let lx = r.x + 20.0 * s;
        let info = matches!(it.kind, Kind::Info);
        let label_weight = if info || focused { 600 } else { 500 };
        let label_color = ink.t((if focused || info { 0.97 } else { 0.86 }) * fade);
        if b.desc_h > 0.0 {
            pen.fitted(&it.label, lx, label_y, text_w, 15.0, label_weight, label_color);
        } else {
            pen.fitted_mid(&it.label, lx, r.y + r.h / 2.0, text_w, 15.0, label_weight, label_color);
        }
        if b.desc_h > 0.0 {
            let desc = row_desc(app, &state, &items, it, i, selected, keyboard);
            let accent = is_sel && (state.confirm.is_some() || state.editing.is_some());
            let color = if accent { ink.a(0.95 * fade) } else { ink.t(0.6 * fade) };
            pen.paragraph(&desc, Rect::new(lx, label_y + 23.0 * s, text_w, b.desc_h), 12.5, 500, color, TextAlign::Left);
        }
        let ctl = Rect::new(r.right() - 20.0 * s - control_w, r.y, control_w, r.h);
        let locked = crate::overrides::item_lock(it).is_some();
        let alpha = if locked { 0.45 } else { 1.0 } * fade;
        let left = control(ui, pen, app, &state, it, i, focused, ctl, ink, alpha);
        if locked {
            pen.icon(Icon::LOCK, left - 18.0 * s, r.y + r.h / 2.0, 14.0, ink.t(0.5 * fade));
        } else if !is_default(&app.cfg, &defaults, &it.kind) {
            let show = hot.max(if is_sel && keyboard { 1.0 } else { 0.0 });
            if show > 0.01 {
                let b = Rect::new(left - 12.0 * s - 28.0 * s, r.y + r.h / 2.0 - 14.0 * s, 28.0 * s, 28.0 * s);
                let own = ui.hover("reset", i, b);
                let down = ui.press("reset", i, b);
                if own > 0.0 {
                    pen.panel(b.scale_about_center(1.0 - 0.08 * down), &ink.button(b.w / 2.0, s, 1.0, down).faded(own * fade));
                }
                pen.icon(Icon::RESET, b.x + b.w / 2.0, b.y + b.h / 2.0, 15.0, ink.t((0.35 + 0.55 * own) * show * fade));
                ui.hits.push((b, Hit::Key(i, KeyCode::Char('r'))));
                ui.tip(b, "Reset to default");
            }
        }
    }
    if notes_h > 0.0
        && let Some(r) = app.update_release()
    {
        let top = card.bottom() + NOTES_GAP * s;
        let cy = top + 12.0 * s;
        let lw = pen.label_mid("What's new", card.x + 4.0 * s, cy, 17.0, 700, ink.t(0.95 * fade));
        let since = match r.notes.len() {
            1 => format!("Since v{}", crate::update::CURRENT),
            n => format!("{n} releases since v{}", crate::update::CURRENT),
        };
        pen.fitted_mid(&since, card.x + 4.0 * s + lw + 12.0 * s, cy + 1.0 * s, card.w - lw - 20.0 * s, 13.0, 500, ink.t(0.5 * fade));
        let pane = Rect::new(card.x, top + NOTES_HEAD * s, card.w, notes_h + NOTES_PAD * 2.0 * s);
        pen.panel(pane, &ink.pane(18.0 * s, s, 0.0).faded(fade));
        let at = Rect::new(pane.x + NOTES_PAD * s, pane.y + NOTES_PAD * s, notes_w, 0.0);
        super::notes_view::draw(ui, pen, &r.notes, at, list, ink, fade);
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    pen.layer.fade(mark, sec_in.min(page_in));
    let shift = ((1.0 - page_in) * page_dir * 28.0 * s, (1.0 - sec_in) * sec_dir * 16.0 * s);
    pen.layer.slide(mark, shift);
    ui.clip_hits(list_keep, list);
    ui.scroll.indicator(pen, scroll_key, list, list.right() + 8.0 * s, ink, fade);
    false
}

fn search_bar(ui: &mut Ui, pen: &mut Pen, search: &Search, r: Rect, label_alpha: f32, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let rail = 1.0 - label_alpha;
    if rail > 0.0 {
        let hot = ui.hover("nav-search", 0, r);
        let down = ui.press("nav-search", 0, r);
        if hot > 0.0 {
            pen.panel(r.scale_about_center(1.0 - 0.02 * down), &ink.pane(12.0 * s, s, 0.0).faded(hot * rail * fade));
        }
        pen.icon(Icon::SEARCH, r.x + 24.0 * s, r.y + r.h / 2.0, 17.0, ink.t((0.62 + 0.18 * hot) * rail * fade));
        ui.tip(r, "Search settings");
    }
    ui.hits.push((r, Hit::Search));
    if label_alpha > 0.0 {
        super::field::draw(ui, pen, super::field::Field {
            rect: r,
            text: search.edit.text(),
            placeholder: "Search settings",
            edit: search.focused.then_some(&search.edit),
            secret: false,
            id: motion::key("settings-search", 0),
            alpha: label_alpha * fade,
            icon: Some(Icon::SEARCH),
            save: None,
            clear: Some(Hit::ClearSearch),
        }, ink);
    }
}

#[allow(clippy::too_many_arguments)]
fn categories(ui: &mut Ui, pen: &mut Pen, secs: &[Section], section: usize, nav: Rect, collapsed: bool, label_alpha: f32, live: bool, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let nav_key = motion::key("settings-nav", 0);
    let nav_total = secs.len() as f32 * NAV_ROW * s;
    if ui.keyboard {
        ui.scroll.reveal(nav_key, section as f32 * NAV_ROW * s, (section as f32 + 1.0) * NAV_ROW * s, nav.h);
    }
    let nav_off = ui.scroll.view(nav_key, nav, nav_total);
    let nav_keep = ui.hits.len();
    pen.clip = nav.clip();
    pen.edge = ui.scroll.edges(nav_key, 28.0 * s);
    let mut hots = Vec::with_capacity(secs.len());
    for (i, sec) in secs.iter().enumerate() {
        let r = Rect::new(nav.x, nav.y - nav_off + i as f32 * NAV_ROW * s, nav.w, (NAV_ROW - 4.0) * s);
        let hot = ui.hover("nav", i, r);
        let down = ui.press("nav", i, r);
        if hot > 0.0 && i != section {
            pen.panel(r.scale_about_center(1.0 - 0.02 * down), &ink.pane(12.0 * s, s, 0.0).faded(hot * fade));
        }
        hots.push(hot);
        if live {
            ui.hits.push((r, Hit::Target(Target::Section(i))));
        }
        if collapsed {
            ui.tip(r, sec.title);
        }
    }
    let pill_y = ui.motion.glide(motion::key("nav-pill", 0), section as f32 * NAV_ROW * s, false);
    let pill = Rect::new(nav.x, nav.y - nav_off + pill_y, nav.w, (NAV_ROW - 4.0) * s);
    pen.panel(pill, &ink.tinted(12.0 * s, s, 0.0).faded(fade));
    pen.fill(Rect::new(pill.x + 4.0 * s, pill.y + 9.0 * s, 3.0 * s, pill.h - 18.0 * s), ink.a(0.9 * fade), 2.0 * s);
    for (i, sec) in secs.iter().enumerate() {
        let r = Rect::new(nav.x, nav.y - nav_off + i as f32 * NAV_ROW * s, nav.w, (NAV_ROW - 4.0) * s);
        let on = i == section;
        let lit = ui.motion.latch(motion::key("nav-on", i), on, motion::FADE, motion::FADE, motion::EASE);
        let hot = hots[i];
        let color = ink.t((0.62 + 0.18 * hot * (1.0 - lit) + 0.38 * lit) * fade);
        pen.icon(Icon::section(sec.title), r.x + 24.0 * s, r.y + r.h / 2.0, 17.0, mix_color(color, ink.a(fade), lit));
        if label_alpha > 0.0 {
            let [cr, cg, cb, ca] = color;
            pen.label_mid(sec.title, r.x + 44.0 * s, r.y + r.h / 2.0, 14.0, if on { 600 } else { 500 }, [cr, cg, cb, ca * label_alpha]);
        }
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(nav_keep, nav);
    ui.scroll.indicator(pen, nav_key, nav, nav.right() + 5.0 * s, ink, fade);
}

#[allow(clippy::too_many_arguments)]
fn results(ui: &mut Ui, pen: &mut Pen, app: &App, state: &SettingsState, nav: Rect, live: bool, ink: &Ink, fade: f32) {
    let s = pen.scale;
    if live {
        ui.results.refresh(&app.cfg, state);
    }
    let shown = std::mem::take(&mut ui.results);
    let pad = 12.0 * s;
    let text_w = nav.w - pad * 2.0;
    if shown.list.is_empty() {
        let line = format!("No settings match “{}”", shown.query);
        pen.paragraph(&line, Rect::new(nav.x + pad, nav.y + 6.0 * s, text_w, nav.h), 13.0, 500, ink.t(0.55 * fade), TextAlign::Left);
        ui.results = shown;
        return;
    }
    let mut y = 0.0;
    let mut heads: Vec<(f32, &str)> = Vec::new();
    let mut rows: Vec<(f32, f32)> = Vec::with_capacity(shown.list.len());
    for found in &shown.list {
        let top = y;
        if heads.last().is_none_or(|(_, g)| *g != found.group) {
            y += if heads.is_empty() { 0.0 } else { RESULT_GAP * s };
            heads.push((y, &found.group));
            y += RESULT_HEAD * s;
        }
        rows.push((top, y));
        y += RESULT_ROW * s;
    }
    let key = motion::key(&format!("settings-found-{}", shown.query), 0);
    let picking = ui.keyboard && state.search.focused;
    if picking && let Some((top, row)) = rows.get(state.search.pick) {
        ui.scroll.extent(key, nav.h, y);
        ui.scroll.reveal(key, *top, row + RESULT_ROW * s, nav.h);
    }
    let off = ui.scroll.view(key, nav, y);
    let keep = ui.hits.len();
    pen.clip = nav.clip();
    pen.edge = ui.scroll.edges(key, 28.0 * s);
    for (top, group) in &heads {
        let cy = nav.y - off + top + RESULT_HEAD * s / 2.0;
        pen.fitted_mid(&group.to_uppercase(), nav.x + pad, cy, text_w, 11.0, 700, ink.t(0.5 * fade));
    }
    for (i, (found, (_, top))) in shown.list.iter().zip(&rows).enumerate() {
        let r = Rect::new(nav.x, nav.y - off + top, nav.w, (RESULT_ROW - 2.0) * s);
        if r.bottom() < nav.y || r.y > nav.bottom() {
            continue;
        }
        let on = is_open(state, &found.spot);
        let hot = ui.hover("found", i, r);
        let down = ui.press("found", i, r);
        let picked = state.search.focused && i == state.search.pick;
        let look = if picked { hot.max(0.8) } else { hot };
        if on {
            pen.panel(r, &ink.tinted(10.0 * s, s, 0.0).faded(fade));
        } else if look > 0.0 {
            pen.panel(r.scale_about_center(1.0 - 0.02 * down), &ink.pane(10.0 * s, s, 0.0).faded(look * fade));
        }
        let color = ink.t(if on { 1.0 } else { 0.78 + 0.18 * look } * fade);
        pen.fitted_mid(&found.label, r.x + pad, r.y + r.h / 2.0, text_w, 13.5, if on { 600 } else { 500 }, color);
        if live {
            ui.hits.push((r, Hit::Found(i)));
            if pen.measure(&found.label, 13.5, 500) > text_w {
                ui.tip(r, &found.label);
            }
        }
    }
    pen.clip = NO_CLIP;
    pen.edge = [0.0; 2];
    ui.clip_hits(keep, nav);
    ui.scroll.indicator(pen, key, nav, nav.right() + 5.0 * s, ink, fade);
    ui.results = shown;
}

fn is_open(state: &SettingsState, spot: &Spot) -> bool {
    state.search.opened.as_ref() == Some(spot) && state.section == spot.section && state.page == spot.page && state.item == spot.item
}

fn hero(ui: &Ui, pen: &mut Pen, r: Rect, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let size = 84.0 * s;
    let cx = r.x + r.w / 2.0;
    let top = r.y + 6.0 * s;
    ui.logo(pen, Rect::new(cx - size / 2.0, top, size, size), fade);
    let name_y = top + size + 30.0 * s;
    pen.label_mid_center("Rhylo", cx, name_y, 22.0, 700, ink.t(0.97 * fade));
    let line = format!("Version {}", env!("CARGO_PKG_VERSION"));
    pen.label_mid_center(&line, cx, name_y + 25.0 * s, 13.0, 500, ink.t(0.55 * fade));
}

fn row_desc(app: &App, state: &settings::SettingsState, items: &[Item], it: &Item, i: usize, selected: usize, keyboard: bool) -> String {
    if i == selected && (state.confirm.is_some() || state.editing.is_some()) {
        return draw::settings_desc(app, state, items, selected);
    }
    if matches!(it.kind, Kind::Action(SettingsAction::Update)) {
        let notes = app.update_release().is_some_and(|r| !r.notes.is_empty());
        return if notes { app.update.brief() } else { app.update.desc() };
    }
    if matches!(it.kind, Kind::Provider(_)) && (i != selected || !keyboard) {
        return String::new();
    }
    it.desc.clone()
}

#[allow(clippy::too_many_arguments)]
fn control(ui: &mut Ui, pen: &mut Pen, app: &App, state: &settings::SettingsState, it: &Item, i: usize, is_sel: bool, ctl: Rect, ink: &Ink, alpha: f32) -> f32 {
    let s = pen.scale;
    let cy = ctl.y + ctl.h / 2.0;
    let cfg = &app.cfg;
    match &it.kind {
        Kind::Toggle { get, .. } => {
            let on = get(cfg);
            let r = Rect::new(ctl.right() - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
            switch(ui, pen, r, on, motion::key(&it.label, 7), ink, alpha);
            ui.hits.push((r, Hit::Set(i, Direct::Choose(if on { 0 } else { 1 }))));
            r.x
        }
        Kind::Choice { options, get, .. } => {
            let cur = get(cfg);
            let widths: Vec<f32> = options.iter().map(|o| pen.measure(o, 13.0, 600) + 26.0 * s).collect();
            let total: f32 = widths.iter().sum::<f32>() + 8.0 * s;
            if options.len() <= 4 && total <= ctl.w {
                segmented(ui, pen, ctl, cy, options, &widths, total, cur, &|j| Hit::Set(i, Direct::Choose(j)), &it.label, ink, alpha);
                ctl.right() - total
            } else {
                let n = options.len();
                stepper(ui, pen, ctl, cy, options[cur.min(n - 1)], i, ((cur + n - 1) % n, (cur + 1) % n), ink, alpha)
            }
        }
        Kind::Number { .. } => {
            let track_w = (ctl.w - 84.0 * s).clamp(50.0 * s, 190.0 * s);
            let track = Rect::new(ctl.right() - 74.0 * s - track_w, cy - 2.0 * s, track_w, 4.0 * s);
            slider(ui, pen, cfg, it, i, track, is_sel, ink, alpha, Hit::Slider(i, track))
        }
        Kind::Text { get, placeholder, secret, .. } => {
            let r = Rect::new(ctl.right() - ctl.w.min(300.0 * s), cy - 17.0 * s, ctl.w.min(300.0 * s), 34.0 * s);
            let edit = state.editing.as_ref().filter(|_| state.item == i);
            let value = if get(cfg).is_empty() { String::new() } else { settings::value_text(cfg, &it.kind) };
            if edit.is_none() {
                ui.hits.push((r, Hit::Key(i, KeyCode::Enter)));
            }
            super::field::draw(ui, pen, super::field::Field {
                rect: r,
                text: &value,
                placeholder,
                edit,
                secret: *secret,
                id: motion::key(&it.label, 13),
                alpha,
                icon: None,
                save: Some(Hit::Key(i, KeyCode::Enter)),
                clear: None,
            }, ink);
            r.x
        }
        Kind::Provider(id) => {
            let on = cfg.providers.is_enabled(id);
            let pos = crate::providers::ordered_ids(cfg).iter().position(|p| p == id).map(|p| p + 1).unwrap_or(0);
            let chev = Rect::new(ctl.right() - 28.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s);
            pen.icon(Icon::CHEVRON_RIGHT, chev.x + chev.w / 2.0, cy, 18.0, ink.t(0.5 * alpha));
            let sw = Rect::new(chev.x - 12.0 * s - 44.0 * s, cy - 13.0 * s, 44.0 * s, 26.0 * s);
            switch(ui, pen, sw, on, motion::key(id, 17), ink, alpha);
            ui.hits.push((sw, Hit::Key(i, KeyCode::Char(' '))));
            let count = crate::providers::ordered_ids(cfg).len();
            let mut x = sw.x - 10.0 * s;
            for (j, (icon, code, usable)) in [(Icon::CHEVRON_DOWN, 'J', pos < count), (Icon::CHEVRON_UP, 'K', pos > 1)].into_iter().enumerate() {
                let b = Rect::new(x - 28.0 * s, cy - 14.0 * s, 28.0 * s, 28.0 * s);
                x = b.x - 2.0 * s;
                let hot = ui.hover("reorder", i * 2 + j, b);
                let down = ui.press("reorder", i * 2 + j, b);
                if usable && hot > 0.0 {
                    pen.panel(b.scale_about_center(1.0 - 0.08 * down), &ink.button(b.w / 2.0, s, 1.0, down).faded(hot * alpha));
                }
                let a = if usable { 0.45 + 0.5 * hot } else { 0.15 };
                pen.icon(icon, b.x + b.w / 2.0, cy, 16.0, ink.t(a * alpha));
                if usable {
                    ui.hits.push((b, Hit::Key(i, KeyCode::Char(code))));
                    ui.tip(b, if code == 'K' { "Move up" } else { "Move down" });
                }
            }
            let badge = format!("#{pos}");
            let bw = pen.measure(&badge, 12.0, 700) + 16.0 * s;
            let b = Rect::new(x - 8.0 * s - bw, cy - 11.0 * s, bw, 22.0 * s);
            pen.panel(b, &ink.button(11.0 * s, s, 0.0, 0.0).faded(alpha));
            pen.label_mid_center(&badge, b.x + b.w / 2.0, cy, 12.0, 700, ink.t(0.75 * alpha));
            b.x
        }
        Kind::Preset { .. } => {
            let text = settings::value_text(cfg, &it.kind);
            stepper_text(pen, ctl, cy, &text, ink, alpha).x
        }
        Kind::Action(a) => {
            let label = match a {
                SettingsAction::Update => app.update.value(),
                SettingsAction::ClearCache | SettingsAction::ClearSpicyCheck | SettingsAction::ClearLogs => "Clear".into(),
                SettingsAction::CopyLog | SettingsAction::CopyPreviousLog => "Copy".into(),
                SettingsAction::ClearCovers => match app.covers_usage {
                    Some(0) | None => "Clear".into(),
                    Some(bytes) => format!("Clear {}", crate::covers::store::human_size(bytes)),
                },
                SettingsAction::ResetDefaults => "Reset".into(),
                SettingsAction::PickPlayer => "Choose".into(),
                SettingsAction::Onboarding => "Start".into(),
            };
            let danger = matches!(
                a,
                SettingsAction::ClearCache
                    | SettingsAction::ClearCovers
                    | SettingsAction::ResetDefaults
                    | SettingsAction::ClearSpicyCheck
                    | SettingsAction::ClearLogs
            );
            let tw = pen.measure(&label, 13.0, 600).min(ctl.w - 30.0 * s);
            let r = Rect::new(ctl.right() - tw - 30.0 * s, cy - 16.0 * s, tw + 30.0 * s, 32.0 * s);
            let hot = ui.hover("button", i, r);
            let down = ui.press("button", i, r);
            let r = r.scale_about_center(1.0 - 0.03 * down);
            let look = if danger { ink.tinted(r.h / 2.0, s, hot) } else { ink.button(r.h / 2.0, s, hot, down) };
            pen.panel(r, &Panel { inset: down, ..look }.faded(alpha));
            let shown = pen.fit(&label, 13.0, 600, ctl.w - 30.0 * s);
            pen.label_mid_center(&shown, r.x + r.w / 2.0, r.y + r.h / 2.0, 13.0, 600, ink.t(0.95 * alpha));
            ui.hits.push((r, Hit::Key(i, KeyCode::Enter)));
            r.x
        }
        Kind::Info => ctl.right(),
    }
}

fn is_default(cfg: &crate::config::Config, d: &crate::config::Config, kind: &Kind) -> bool {
    match kind {
        Kind::Toggle { get, .. } => get(cfg) == get(d),
        Kind::Choice { get, .. } => get(cfg) == get(d),
        Kind::Number { get, .. } => (get(cfg) - get(d)).abs() < 1e-9,
        Kind::Text { get, .. } => get(cfg) == get(d),
        _ => true,
    }
}

fn fold_button(ui: &mut Ui, pen: &mut Pen, r: Rect, collapsed: bool, label_alpha: f32, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let hot = ui.hover("nav-fold", 0, r);
    let down = ui.press("nav-fold", 0, r);
    if hot > 0.0 {
        pen.panel(r.scale_about_center(1.0 - 0.02 * down), &ink.pane(12.0 * s, s, 0.0).faded(hot * fade));
    }
    let color = ink.t((0.5 + 0.4 * hot) * fade);
    pen.icon(if collapsed { Icon::EXPAND } else { Icon::COLLAPSE }, r.x + 24.0 * s, r.y + r.h / 2.0, 17.0, color);
    if label_alpha > 0.0 {
        pen.clip = r.clip();
        pen.label_mid("Collapse", r.x + 44.0 * s, r.y + r.h / 2.0, 14.0, 500, ink.t((0.5 + 0.4 * hot) * fade * label_alpha));
        pen.clip = NO_CLIP;
    }
    ui.hits.push((r, Hit::NavCollapse));
    ui.tip(r, if collapsed { "Expand the sidebar" } else { "Collapse the sidebar" });
}

fn motion_mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn switch(ui: &mut Ui, pen: &mut Pen, r: Rect, on: bool, key: u64, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let t = ui.motion.latch(key, on, motion::FADE, motion::FADE, EASE_OUT);
    let hot = ui.hover("switch", key as usize, r);
    let down = ui.press("switch", key as usize, r);
    let well = ink.well(r.h / 2.0, s);
    pen.panel(r, &Panel {
        fill: mix_color(ink.t(0.1 + 0.05 * hot), ink.a(0.92), t),
        stroke: ink.rim(well.stroke[3] + 0.25 * t + 0.08 * hot),
        sheen: well.sheen + 0.1 * t,
        ..well
    }.faded(alpha));
    let k = r.h - 6.0 * s;
    let stretch = 4.0 * s * down;
    let x = motion_mix(r.x + 3.0 * s, r.right() - 3.0 * s - k - stretch, t);
    pen.panel(Rect::new(x, r.y + 3.0 * s, k + stretch, k), &ink.knob(k / 2.0, s).faded(alpha));
}

#[allow(clippy::too_many_arguments)]
pub fn slider(ui: &mut Ui, pen: &mut Pen, cfg: &crate::config::Config, it: &Item, i: usize, track: Rect, is_sel: bool, ink: &Ink, alpha: f32, hit: Hit) -> f32 {
    let s = pen.scale;
    let Kind::Number { min, max, get, .. } = &it.kind else { return track.x };
    let cy = track.y + track.h / 2.0;
    let v = get(cfg);
    let frac = if max > min { ((v - min) / (max - min)).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let text = settings::value_text(cfg, &it.kind);
    pen.label_mid_right(&text, track.right() + 74.0 * s, cy, 13.0, 600, if is_sel { ink.a(alpha) } else { ink.t(0.75 * alpha) });
    let zone = Rect::new(track.x - 10.0 * s, cy - 14.0 * s, track.w + 20.0 * s, 28.0 * s);
    let hot = ui.hover("slider", i, zone);
    let dragging = ui.dragging.is_some_and(|(row, _)| row == i);
    let lift = ui.motion.hover(motion::key("slider-drag", i), dragging);
    let shown = ui.motion.glide(motion::key(&it.label, 11), frac * track.w, dragging) / track.w.max(1.0);
    let bar = Rect::new(track.x, cy - 3.5 * s, track.w, 7.0 * s);
    pen.panel(bar, &ink.well(bar.h / 2.0, s).faded(alpha));
    let lit = Rect::new(bar.x, bar.y, bar.w * shown, bar.h).inset(1.0 * s);
    if lit.w > 0.5 {
        pen.panel(lit, &ink.gloss(rgba(ink.bright(), 0.95 * alpha), lit.h / 2.0, s));
    }
    let k = (16.0 + 2.0 * hot + 4.0 * lift) * s;
    pen.panel(Rect::new(track.x + track.w * shown - k / 2.0, cy - k / 2.0, k, k), &ink.knob(k / 2.0, s).faded(alpha));
    ui.hits.push((zone, hit));
    track.x - k / 2.0
}

#[allow(clippy::too_many_arguments)]
pub fn segmented(ui: &mut Ui, pen: &mut Pen, ctl: Rect, cy: f32, options: &[&str], widths: &[f32], total: f32, cur: usize, hit: &dyn Fn(usize) -> Hit, label: &str, ink: &Ink, alpha: f32) {
    let s = pen.scale;
    let r = Rect::new(ctl.right() - total, cy - 17.0 * s, total, 34.0 * s);
    pen.panel(r, &ink.well(r.h / 2.0, s).faded(alpha));
    let mut x = r.x + 4.0 * s;
    let mut spans = Vec::with_capacity(options.len());
    for w in widths {
        spans.push((x, *w));
        x += w;
    }
    let (sx, sw) = spans[cur.min(spans.len() - 1)];
    let px = ui.motion.glide(motion::key(label, 21), sx - r.x, false);
    let pw = ui.motion.glide(motion::key(label, 22), sw, false);
    let knob_h = r.h - 8.0 * s;
    pen.panel(Rect::new(r.x + px, r.y + 4.0 * s, pw, knob_h), &Panel {
        shadow: 6.0 * s,
        shadow_alpha: 0.25,
        ..ink.gloss(ink.a(0.88), knob_h / 2.0, s)
    }.faded(alpha));
    for (j, (o, (x, w))) in options.iter().zip(spans).enumerate() {
        let seg = Rect::new(x, r.y, w, r.h);
        let hot = ui.hover(label, 100 + j, seg);
        let on = j == cur;
        let lit = ui.motion.latch(motion::key(label, 200 + j), on, motion::FADE, motion::FADE, motion::EASE);
        let color = mix_color(ink.t((0.65 + 0.3 * hot) * alpha), ink.on_accent(alpha), lit);
        pen.label_mid_center(o, x + w / 2.0, cy, 13.0, 600, color);
        ui.hits.push((seg, hit(j)));
    }
}

#[allow(clippy::too_many_arguments)]
fn stepper(ui: &mut Ui, pen: &mut Pen, ctl: Rect, cy: f32, value: &str, row: usize, (prev, next): (usize, usize), ink: &Ink, alpha: f32) -> f32 {
    let s = pen.scale;
    let r = stepper_text(pen, ctl, cy, value, ink, alpha);
    let left = Rect::new(r.x, r.y, 32.0 * s, r.h);
    let right = Rect::new(r.right() - 32.0 * s, r.y, 32.0 * s, r.h);
    for (j, (b, icon, target)) in [(left, Icon::CHEVRON_LEFT, prev), (right, Icon::CHEVRON_RIGHT, next)].into_iter().enumerate() {
        let hot = ui.hover("stepper", row * 2 + j, b);
        let down = ui.press("stepper", row * 2 + j, b);
        if hot > 0.0 {
            let b = b.inset(3.0 * s).scale_about_center(1.0 - 0.08 * down);
            pen.panel(b, &ink.button(b.h / 2.0, s, 1.0, down).faded(hot * alpha));
        }
        pen.icon(icon, b.x + b.w / 2.0, cy, 16.0, ink.a(alpha));
        ui.hits.push((b, Hit::Set(row, Direct::Choose(target))));
    }
    r.x
}

fn stepper_text(pen: &mut Pen, ctl: Rect, cy: f32, value: &str, ink: &Ink, alpha: f32) -> Rect {
    let s = pen.scale;
    let w = (pen.measure(value, 13.0, 600) + 84.0 * s).max(150.0 * s).min(ctl.w);
    let r = Rect::new(ctl.right() - w, cy - 17.0 * s, w, 34.0 * s);
    pen.panel(r, &ink.well(r.h / 2.0, s).faded(alpha));
    let shown = pen.fit(value, 13.0, 600, w - 72.0 * s);
    pen.label_mid_center(&shown, r.x + r.w / 2.0, cy, 13.0, 600, ink.t(0.92 * alpha));
    r
}
