use super::icons::Icon;
use super::paint::{Pen, Rect};
use super::ui::{Hit, Ink, Ui};
use crate::app::{App, Overlay};

pub struct Frame {
    pub inner: Rect,
    pub fade: f32,
    pub close: Rect,
}

pub fn modal(ui: &mut Ui, pen: &mut Pen, full: Rect, (w, h): (f32, f32), title: &str, ink: &Ink, open: f32) -> Frame {
    let s = pen.scale;
    let w = w.min(full.w - 32.0 * s);
    let h = h.min(full.h - 32.0 * s);
    framed(ui, pen, full.centered(w, h), title, ink, open, 1.0)
}

pub fn framed(ui: &mut Ui, pen: &mut Pen, r: Rect, title: &str, ink: &Ink, open: f32, card: f32) -> Frame {
    let s = pen.scale;
    let fade = open.clamp(0.0, 1.0);
    if card > 0.001 {
        pen.panel(r, &ink.panel(24.0 * s, s).faded(fade * card));
    }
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
        close,
    }
}

pub fn overlay(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, open: f32) -> bool {
    match &app.overlay {
        Overlay::None | Overlay::Help => {
            ui.modal_rect = None;
            false
        }
        Overlay::Settings(_) => super::settings_view::draw(ui, pen, app, full, ink, open),
        Overlay::Players { .. } => super::players_view::draw(ui, pen, app, full, ink, open),
        Overlay::Syncs(_) => super::syncs_view::draw(ui, pen, app, full, ink, open),
        Overlay::Library(_) => super::library_view::draw(ui, pen, app, full, ink, open),
        Overlay::Covers(_) => super::covers_view::draw(ui, pen, app, full, ink, open),
        Overlay::Update(_) => super::update_view::draw(ui, pen, app, full, ink, open),
    }
}
