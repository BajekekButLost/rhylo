use super::paint::{Pen, Rect, TextAlign};
use super::ui::{Ctx, Hit, Ink, Ui};
use crate::app::{App, Overlay};
use crate::ui::draw::Target;

pub fn overlay(ui: &mut Ui, pen: &mut Pen, app: &mut App, full: Rect, ink: &Ink, ctx: &Ctx, open: f32) -> bool {
    let s = pen.scale;
    let title = match &app.overlay {
        Overlay::None => return false,
        Overlay::Help => "Keys",
        Overlay::Settings(_) => "Settings",
        Overlay::Players { .. } => "Players",
        Overlay::Syncs(_) => "Syncs",
        Overlay::Library(_) => "Library",
    };
    let r = full.centered(520.0 * s, 240.0 * s).scale_about_center(0.94 + 0.06 * open.min(1.0));
    pen.panel(r, &ink.panel(22.0 * s, s));
    pen.paragraph(title, r.pad(28.0 * s, 26.0 * s), 22.0, 700, ink.t(0.95), TextAlign::Left);
    ui.modal_rect = Some(r);
    ui.hits.push((r, Hit::Modal));
    ui.hits.push((Rect::new(r.x, r.bottom() - 48.0 * s, r.w, 48.0 * s), Hit::Target(Target::Back)));
    let _ = ctx;
    false
}

pub fn guide(ui: &mut Ui, pen: &mut Pen, app: &mut App, r: Rect, ink: &Ink, ctx: &Ctx) -> bool {
    let s = pen.scale;
    let panel = r.inset(14.0 * s);
    pen.panel(panel, &ink.panel(22.0 * s, s));
    if let Some(g) = app.guide.as_ref() {
        pen.paragraph(g.step.title(), panel.pad(26.0 * s, 26.0 * s), 22.0, 700, ink.t(0.95), TextAlign::Left);
    }
    ui.hits.push((Rect::new(panel.x, panel.bottom() - 48.0 * s, panel.w, 48.0 * s), Hit::Guide(Target::Row(0))));
    let _ = ctx;
    false
}
