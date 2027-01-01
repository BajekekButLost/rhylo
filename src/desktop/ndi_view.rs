use super::icons::Icon;
use super::motion;
use super::paint::{Panel, Pen, Rect, TextAlign, mix_color};
use super::ui::{Hit, Ink, Ui};

const PAD: f32 = 20.0;
const GAP: f32 = 12.0;
const AFTER: f32 = 22.0;
const BUTTON_H: f32 = 34.0;
const DOT: f32 = 10.0;
const TITLE_H: f32 = 24.0;
const DETAIL: f32 = 13.0;
const GROUP_HEAD: f32 = 30.0;
const ROW: f32 = 24.0;
const STACK_BELOW: f32 = 520.0;
const COLUMNS_FROM: f32 = 560.0;
const LABEL_SHARE: f32 = 0.42;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Start,
    Stop,
    Restart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Off,
    Busy,
    Ready,
    Live,
    Failed,
}

impl Tone {
    fn buttons(self) -> &'static [(Command, &'static str, Icon)] {
        match self {
            Tone::Off => &[(Command::Start, "Start", Icon::PLAY)],
            Tone::Busy => &[(Command::Stop, "Stop", Icon::STOP)],
            Tone::Ready | Tone::Live => &[(Command::Restart, "Restart", Icon::RESTART), (Command::Stop, "Stop", Icon::STOP)],
            Tone::Failed => &[(Command::Restart, "Retry", Icon::RETRY)],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub title: &'static str,
    pub icon: Icon,
    pub rows: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub tone: Tone,
    pub title: String,
    pub detail: String,
    pub groups: Vec<Group>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            tone: Tone::Off,
            title: "Stopped".into(),
            detail: "NDI is on, but the stream is stopped. It starts again with the app.".into(),
            groups: Vec::new(),
        }
    }
}

struct Plan {
    head: Rect,
    detail: Rect,
    buttons: Vec<Rect>,
    groups: Vec<Rect>,
    height: f32,
}

fn places(heights: &[f32], width: f32, gap: f32, columns: usize) -> (Vec<Rect>, f32) {
    let columns = columns.max(1);
    let w = (width - gap * (columns - 1) as f32) / columns as f32;
    let mut ends = vec![0.0f32; columns];
    let mut out = Vec::with_capacity(heights.len());
    for h in heights {
        let at = (0..columns).min_by(|a, b| ends[*a].total_cmp(&ends[*b])).unwrap_or(0);
        out.push(Rect::new(at as f32 * (w + gap), ends[at], w, *h));
        ends[at] += h + gap;
    }
    let tall = ends.iter().fold(0.0f32, |a, b| a.max(*b));
    (out, (tall - gap).max(0.0))
}

fn plan(pen: &mut Pen, page: &Page, w: f32) -> Plan {
    let s = pen.scale;
    let pad = PAD * s;
    let widths: Vec<f32> = page.tone.buttons().iter().map(|(_, label, _)| pen.measure(label, 13.0, 600) + 50.0 * s).collect();
    let row: f32 = widths.iter().sum::<f32>() + 8.0 * s * (widths.len() - 1) as f32;
    let stacked = w < STACK_BELOW * s;
    let text_x = pad + (DOT + 14.0) * s;
    let text_w = (w - text_x - pad - if stacked { 0.0 } else { row + 20.0 * s }).max(1.0);
    let detail_h = pen.shape(&page.detail, DETAIL, 500, Some(text_w), TextAlign::Left).height;
    let text_h = TITLE_H * s + 4.0 * s + detail_h;
    let inner = if stacked { text_h + 14.0 * s + BUTTON_H * s } else { text_h.max(BUTTON_H * s) };
    let head = Rect::new(0.0, 0.0, w, inner + pad * 2.0);
    let (mut x, y) = if stacked { (text_x, pad + text_h + 14.0 * s) } else { (w - pad - row, head.h / 2.0 - BUTTON_H * s / 2.0) };
    let buttons = widths
        .iter()
        .map(|bw| {
            let r = Rect::new(x, y, *bw, BUTTON_H * s);
            x += bw + 8.0 * s;
            r
        })
        .collect();
    let heights: Vec<f32> = page.groups.iter().map(|g| (GROUP_HEAD + ROW * g.rows.len() as f32) * s + pad * 1.6).collect();
    let (mut groups, tall) = places(&heights, w, GAP * s, if w >= COLUMNS_FROM * s { 2 } else { 1 });
    let top = head.h + GAP * s;
    groups.iter_mut().for_each(|g| g.y += top);
    Plan {
        detail: Rect::new(text_x, pad + (TITLE_H + 4.0) * s, text_w, detail_h),
        buttons,
        height: head.h + if groups.is_empty() { 0.0 } else { GAP * s + tall } + AFTER * s,
        groups,
        head,
    }
}

pub fn height(pen: &mut Pen, page: &Page, w: f32) -> f32 {
    plan(pen, page, w).height
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, page: &Page, at: Rect, view: Rect, ink: &Ink, fade: f32) {
    let s = pen.scale;
    let p = plan(pen, page, at.w);
    let moved = |r: &Rect| Rect::new(r.x + at.x, r.y + at.y, r.w, r.h);
    let head = moved(&p.head);
    pen.panel(head, &ink.pane(18.0 * s, s, 0.0).faded(fade));
    let title_y = head.y + (PAD + TITLE_H / 2.0) * s;
    let live = ui.motion.latch(motion::key("ndi-live", 0), page.tone == Tone::Live, motion::FADE, motion::FADE, motion::EASE);
    let strong = match page.tone {
        Tone::Off => 0.28,
        Tone::Busy | Tone::Failed => 0.5,
        Tone::Ready | Tone::Live => 0.75,
    };
    let (cx, d) = (head.x + (PAD + DOT / 2.0) * s, DOT * s);
    if live > 0.0 {
        let halo = d * 2.2;
        pen.fill(Rect::new(cx - halo / 2.0, title_y - halo / 2.0, halo, halo), ink.a(0.22 * live * fade), halo / 2.0);
    }
    pen.fill(Rect::new(cx - d / 2.0, title_y - d / 2.0, d, d), mix_color(ink.t(strong * fade), ink.a(fade), live), d / 2.0);
    let detail = moved(&p.detail);
    pen.fitted_mid(&page.title, detail.x, title_y, detail.w, 17.0, 700, ink.t(0.96 * fade));
    pen.paragraph(&page.detail, detail, DETAIL, 500, ink.t(0.6 * fade), TextAlign::Left);
    for ((command, label, icon), r) in page.tone.buttons().iter().zip(&p.buttons) {
        let r = moved(r);
        let Some(visible) = r.intersect(&view) else { continue };
        let index = *command as usize;
        let hot = ui.hover("ndi-button", index, visible);
        let down = ui.press("ndi-button", index, visible);
        let face = r.scale_about_center(1.0 - 0.03 * down);
        let look = if *command == Command::Stop { ink.button(face.h / 2.0, s, hot, down) } else { ink.tinted(face.h / 2.0, s, hot) };
        pen.panel(face, &Panel { inset: down, ..look }.faded(fade));
        let cy = face.y + face.h / 2.0;
        pen.icon(*icon, face.x + 20.0 * s, cy, 15.0, ink.t(0.9 * fade));
        pen.label_mid(label, face.x + 34.0 * s, cy, 13.0, 600, ink.t(0.95 * fade));
        ui.hits.push((visible, Hit::Ndi(*command)));
    }
    for (g, r) in page.groups.iter().zip(&p.groups) {
        let r = moved(r);
        if r.intersect(&view).is_some() {
            group(pen, g, r, ink, fade);
        }
    }
}

fn group(pen: &mut Pen, g: &Group, r: Rect, ink: &Ink, fade: f32) {
    let s = pen.scale;
    pen.panel(r, &ink.pane(18.0 * s, s, 0.0).faded(fade));
    let pad = PAD * s;
    let top = r.y + pad * 0.8;
    let cy = top + 10.0 * s;
    pen.icon(g.icon, r.x + pad + 7.0 * s, cy, 15.0, ink.a(0.95 * fade));
    pen.fitted_mid(g.title, r.x + pad + 24.0 * s, cy, r.w - pad * 2.0 - 24.0 * s, 13.5, 700, ink.t(0.92 * fade));
    let inner = r.w - pad * 2.0;
    for (i, (label, value)) in g.rows.iter().enumerate() {
        let cy = top + (GROUP_HEAD + ROW * (i as f32 + 0.5)) * s;
        if value.is_empty() {
            pen.fitted_mid(label, r.x + pad, cy, inner, 13.0, 500, ink.t(0.82 * fade));
            continue;
        }
        let lw = pen.fitted_mid(label, r.x + pad, cy, inner * LABEL_SHARE, 13.0, 500, ink.t(0.55 * fade));
        let shown = pen.fit(value, 13.0, 600, inner - lw - 14.0 * s);
        pen.figures(&shown, r.right() - pad, cy, 13.0, 600, ink.t(0.9 * fade), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_fill_the_shorter_column() {
        let (r, tall) = places(&[100.0, 40.0, 40.0, 30.0], 410.0, 10.0, 2);
        assert_eq!((r[0].x, r[0].y, r[0].w), (0.0, 0.0, 200.0));
        assert_eq!((r[1].x, r[1].y), (210.0, 0.0));
        assert_eq!((r[2].x, r[2].y), (210.0, 50.0));
        assert_eq!((r[3].x, r[3].y), (210.0, 100.0));
        assert_eq!(tall, 130.0);
        let (one, tall) = places(&[100.0, 40.0], 300.0, 10.0, 1);
        assert_eq!((one[1].y, one[1].w, tall), (110.0, 300.0, 150.0));
        assert_eq!(places(&[], 300.0, 10.0, 2).1, 0.0);
    }

    #[test]
    fn a_failed_stream_can_be_retried_and_a_live_one_stopped() {
        let commands = |t: Tone| t.buttons().iter().map(|b| b.0).collect::<Vec<_>>();
        assert_eq!(commands(Tone::Off), [Command::Start]);
        assert_eq!(commands(Tone::Failed), [Command::Restart]);
        assert_eq!(commands(Tone::Live), [Command::Restart, Command::Stop]);
        assert_eq!(commands(Tone::Busy), [Command::Stop]);
    }
}
