use super::icons::Icon;
use super::motion;
use super::paint::{Panel, Pen, Rect, mix_color};
use super::ui::{Hit, Ink, Ui};
use crate::ui::textedit::TextEdit;

pub const SIZE: f32 = 13.5;
pub const WEIGHT: u16 = 500;

pub struct Field<'a> {
    pub rect: Rect,
    pub text: &'a str,
    pub placeholder: &'a str,
    pub edit: Option<&'a TextEdit>,
    pub secret: bool,
    pub id: u64,
    pub alpha: f32,
    pub icon: Option<Icon>,
    pub save: Option<Hit>,
}

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub id: u64,
    pub area: Rect,
    pub origin: f32,
    pub secret: bool,
}

pub fn shown(text: &str, secret: bool) -> String {
    if secret { "•".repeat(text.chars().count()) } else { text.to_string() }
}

pub fn shown_index(text: &str, at: usize, secret: bool) -> usize {
    if secret { text[..at].chars().count() * '•'.len_utf8() } else { at }
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, f: Field, ink: &Ink) -> Rect {
    let s = pen.scale;
    let r = f.rect;
    let a = f.alpha;
    let editing = f.edit.is_some();
    let focus = ui.motion.hover(motion::key("field-focus", f.id as usize), editing);
    let hot = ui.hover("field-hot", f.id as usize, r);
    let well = ink.well(10.0 * s, s);
    pen.panel(r, &Panel {
        fill: ink.t(0.05 + 0.03 * hot),
        border: (1.0 + focus) * s,
        stroke: mix_color(well.stroke, ink.a(0.9), focus),
        rim: 1.0 - focus,
        ..well
    }.faded(a));
    ui.fields.push(r);
    let cy = r.y + r.h / 2.0;
    let mut tx = r.x + 12.0 * s;
    if let Some(icon) = f.icon {
        pen.icon(icon, r.x + 18.0 * s, cy, 15.0, ink.t((0.45 + 0.3 * focus) * a));
        tx = r.x + 34.0 * s;
    }
    let inset = 5.0 * s;
    let save_d = r.h - inset * 2.0;
    let save = Rect::new(r.right() - inset - save_d, r.y + inset, save_d, save_d);
    let right = if editing && f.save.is_some() { save.x - 8.0 * s } else { r.right() - 12.0 * s };
    let area = Rect::new(tx, r.y + 2.0 * s, (right - tx).max(1.0), r.h - 4.0 * s);
    let Some(edit) = f.edit else {
        let (text, dim) = if f.text.is_empty() { (f.placeholder.to_string(), true) } else { (shown(f.text, f.secret), false) };
        let fitted = pen.fit(&text, SIZE, WEIGHT, area.w);
        pen.label_mid(&fitted, tx, cy, SIZE, WEIGHT, ink.t(if dim { 0.38 } else { 0.92 } * a));
        ui.field_scroll.remove(&f.id);
        return area;
    };
    let text = shown(edit.text(), f.secret);
    let at = |pen: &mut Pen, i: usize| pen.measure(&text[..shown_index(edit.text(), i, f.secret)], SIZE, WEIGHT);
    let caret = at(pen, edit.cursor());
    let full = pen.measure(&text, SIZE, WEIGHT);
    let mut off = ui.field_scroll.get(&f.id).copied().unwrap_or((full - area.w + 4.0 * s).max(0.0));
    if caret - off > area.w - 3.0 * s {
        off = caret - area.w + 3.0 * s;
    }
    if caret - off < 0.0 {
        off = caret;
    }
    off = off.clamp(0.0, (full - area.w + 4.0 * s).max(0.0));
    ui.field_scroll.insert(f.id, off);
    let origin = tx - off;
    let keep = pen.clip;
    pen.clip = [area.x - 1.0 * s, area.y, area.right() + 2.0 * s, area.bottom()];
    if let Some((x0, x1)) = edit.selection() {
        let (sx0, sx1) = (at(pen, x0), at(pen, x1));
        pen.fill(Rect::new(origin + sx0, cy - 10.0 * s, (sx1 - sx0).max(1.0), 20.0 * s), ink.a(0.38 * a), 3.0 * s);
    }
    if text.is_empty() {
        pen.label_mid(f.placeholder, tx, cy, SIZE, WEIGHT, ink.t(0.3 * a));
    } else {
        pen.label_mid(&text, origin, cy, SIZE, WEIGHT, ink.t(0.94 * a));
    }
    pen.fill(Rect::new(origin + caret - 1.0 * s, cy - 9.0 * s, 2.0 * s, 18.0 * s), ink.a(a), 1.0 * s);
    pen.clip = keep;
    ui.placed_fields.push(Placed { id: f.id, area, origin, secret: f.secret });
    if let Some(hit) = f.save {
        let hot = ui.hover("field-save", f.id as usize, save);
        let down = ui.press("field-save", f.id as usize, save);
        pen.panel(save.scale_about_center(1.0 - 0.08 * down), &ink.gloss(ink.a(0.75 + 0.2 * hot), save.h / 2.0, s).faded(focus * a));
        pen.icon(Icon::CHECK, save.x + save.w / 2.0, save.y + save.h / 2.0, 14.0, ink.on_accent(focus * a));
        ui.hits.push((save, hit));
        ui.tip(save, "Save");
    }
    area
}

pub fn index_at(pen: &mut Pen, text: &str, secret: bool, x: f32) -> usize {
    let shown = shown(text, secret);
    let mut best = (0usize, f32::MAX);
    let mut chars: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    chars.push(text.len());
    for i in chars {
        let w = pen.measure(&shown[..shown_index(text, i, secret)], SIZE, WEIGHT);
        let d = (w - x).abs();
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}
