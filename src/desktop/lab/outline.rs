use super::Outline;
use crate::desktop::paint::{Color, Panel, Pen, Rect};
use crate::desktop::ui::{Hit, Ui};

const PART: Color = [0.35, 0.8, 1.0, 1.0];
const CLICK: Color = [1.0, 0.72, 0.3, 1.0];
const LYRIC_CLICK: Color = [1.0, 0.72, 0.3, 0.45];
const LINE: Color = [0.55, 1.0, 0.6, 1.0];
pub const COLORS: [Color; 3] = [PART, CLICK, LINE];

fn frame(pen: &mut Pen, r: Rect, color: Color) {
    if r.w < 1.0 || r.h < 1.0 {
        return;
    }
    pen.panel(r, &Panel {
        border: pen.scale.max(1.0),
        stroke: color,
        ..Panel::flat([color[0], color[1], color[2], 0.05 * color[3]], 0.0)
    });
}

pub fn draw(pen: &mut Pen, ui: &Ui, on: [bool; 3]) {
    pen.chunk();
    if on[Outline::Clicks as usize] {
        for (r, hit) in &ui.hits {
            frame(pen, *r, if matches!(hit, Hit::Lyric(_)) { LYRIC_CLICK } else { CLICK });
        }
    }
    if on[Outline::Lines as usize] {
        for r in ui.lyric_rects() {
            frame(pen, r, LINE);
        }
    }
    if on[Outline::Parts as usize] {
        let s = pen.scale;
        let mut tags: Vec<Rect> = Vec::new();
        for (name, r) in ui.part_rects() {
            frame(pen, r, PART);
            let w = pen.measure(name, 10.5, 600) + 10.0 * s;
            let mut tag = Rect::new(r.x, r.y, w, 17.0 * s);
            while let Some(taken) = tags.iter().find(|t| t.intersect(&tag).is_some()) {
                tag.y = taken.bottom();
            }
            tags.push(tag);
            pen.fill(tag, [0.05, 0.12, 0.18, 0.9], 0.0);
            pen.chunk();
            pen.label_mid(name, tag.x + 5.0 * s, tag.y + tag.h / 2.0, 10.5, 600, PART);
            pen.chunk();
        }
    }
    pen.chunk();
}
