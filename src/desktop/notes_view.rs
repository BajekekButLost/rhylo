use super::icons::Icon;
use super::paint::{Color, Pen, Rect, Run, rgba};
use super::ui::{Hit, Ink, Ui};
use crate::release_notes::{Block, Span, Style};
use crate::update::Notes;

const BODY: f32 = 13.5;
const HEAD: f32 = 11.5;
const ROW: f32 = 30.0;

pub fn height(ui: &mut Ui, pen: &mut Pen, notes: &[Notes], w: f32, ink: &Ink) -> f32 {
    walk(ui, pen, notes, Rect::new(0.0, 0.0, w, 0.0), None, ink, 0.0)
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, notes: &[Notes], at: Rect, view: Rect, ink: &Ink, fade: f32) -> f32 {
    walk(ui, pen, notes, at, Some(view), ink, fade)
}

fn runs<'a>(spans: &'a [Span], base: f32, ink: &Ink, fade: f32) -> (Vec<Run<'a>>, Vec<Color>) {
    spans
        .iter()
        .map(|sp| match sp.style {
            Style::Plain => (Run { text: &sp.text, weight: 500, mono: false }, ink.t(base * fade)),
            Style::Bold => (Run { text: &sp.text, weight: 600, mono: false }, ink.t(0.98 * fade)),
            Style::Code => (Run { text: &sp.text, weight: 500, mono: true }, rgba(ink.bright(), 0.95 * fade)),
            Style::Ref => (Run { text: &sp.text, weight: 500, mono: false }, ink.t(0.36 * fade)),
        })
        .unzip()
}

fn walk(ui: &mut Ui, pen: &mut Pen, notes: &[Notes], at: Rect, view: Option<Rect>, ink: &Ink, fade: f32) -> f32 {
    let s = pen.scale;
    let x = at.x;
    let w = at.w;
    let mut y = at.y;
    let seen = |top: f32, h: f32| view.is_some_and(|v| top + h >= v.y - 4.0 * s && top <= v.bottom() + 4.0 * s);
    for (i, n) in notes.iter().enumerate() {
        if i > 0 {
            y += 18.0 * s;
            if seen(y, 1.0) {
                pen.fill(Rect::new(x, y, w, s.max(1.0)), ink.t(0.08 * fade), 0.0);
            }
            y += 18.0 * s;
        }
        let row = Rect::new(x, y, w, ROW * s);
        if seen(row.y, row.h) {
            version_row(ui, pen, n, row, i == 0 && notes.len() > 1, ink, fade);
        }
        y += row.h + 10.0 * s;
        if n.blocks.is_empty() {
            let shaped = pen.shape("No notes for this release.", BODY, 500, Some(w), super::paint::TextAlign::Left);
            if seen(y, shaped.height) {
                pen.shaped(&shaped, x, y, ink.t(0.42 * fade));
            }
            y += shaped.height;
            continue;
        }
        for (j, b) in n.blocks.iter().enumerate() {
            match b {
                Block::Heading(title) => {
                    if j > 0 {
                        y += 10.0 * s;
                    }
                    let text = title.to_uppercase();
                    let shaped = pen.shape(&text, HEAD, 700, Some(w), super::paint::TextAlign::Left);
                    if seen(y, shaped.height) {
                        pen.shaped(&shaped, x, y, rgba(ink.bright(), 0.95 * fade));
                    }
                    y += shaped.height + 6.0 * s;
                }
                Block::Item { depth, spans } => {
                    let indent = (18.0 + 16.0 * *depth as f32) * s;
                    let (r, colors) = runs(spans, 0.8, ink, fade);
                    let shaped = pen.rich(&r, BODY, 500, (w - indent).max(40.0 * s));
                    if seen(y, shaped.height) {
                        let base = shaped.glyphs.first().map(|g| g.baseline).unwrap_or(shaped.line_height * 0.8);
                        let cy = y + base - shaped.cap * 0.42;
                        let k = if *depth == 0 { 5.0 } else { 4.0 } * s;
                        let dx = x + indent - 14.0 * s;
                        let color = if *depth == 0 { rgba(ink.bright(), 0.85 * fade) } else { ink.t(0.4 * fade) };
                        pen.fill(Rect::new(dx, cy - k / 2.0, k, k), color, k / 2.0);
                        pen.shaped_runs(&shaped, x + indent, y, &colors);
                    }
                    y += shaped.height + 6.0 * s;
                }
                Block::Text(spans) => {
                    let (r, colors) = runs(spans, 0.68, ink, fade);
                    let shaped = pen.rich(&r, BODY, 500, w);
                    if seen(y, shaped.height) {
                        pen.shaped_runs(&shaped, x, y, &colors);
                    }
                    y += shaped.height + 8.0 * s;
                }
            }
        }
        y -= 6.0 * s;
    }
    y - at.y
}

fn version_row(ui: &mut Ui, pen: &mut Pen, n: &Notes, r: Rect, latest: bool, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let cy = r.y + r.h / 2.0;
    let link = Rect::new(r.right() - 30.0 * s, cy - 15.0 * s, 30.0 * s, 30.0 * s);
    let mut tx = r.x;
    tx += pen.fitted_mid(&format!("Version {}", n.version), tx, cy, link.x - tx - 8.0 * s, 16.0, 700, ink.t(0.96 * fade));
    if latest {
        let label = "Latest";
        let cw = pen.measure(label, 11.0, 700) + 18.0 * s;
        let chip = Rect::new(tx + 10.0 * s, cy - 10.0 * s, cw, 20.0 * s);
        if chip.right() < link.x - 8.0 * s {
            pen.panel(chip, &ink.tinted(chip.h / 2.0, s, 0.0).faded(fade));
            pen.label_mid_center(label, chip.x + chip.w / 2.0, cy, 11.0, 700, ink.t(0.95 * fade));
            tx = chip.right();
        }
    }
    if let Some(date) = &n.date {
        let room = link.x - tx - 20.0 * s;
        if room > 40.0 * s {
            pen.fitted_mid(date, tx + 12.0 * s, cy, room, 12.5, 500, ink.t(0.42 * fade));
        }
    }
    let slot = super::motion::key(&n.version, 0) as usize;
    let hot = ui.hover("notes-link", slot, link);
    let down = ui.press("notes-link", slot, link);
    if hot > 0.0 {
        pen.panel(link.scale_about_center(1.0 - 0.06 * down), &ink.button(link.w / 2.0, s, hot, down).faded(hot * fade));
    }
    pen.icon(Icon::EXTERNAL, link.x + link.w / 2.0, cy, 15.0, ink.t((0.45 + 0.5 * hot) * fade));
    ui.hits.push((link, Hit::Link(n.url.clone())));
    ui.tip(link, "Open on GitHub");
}
