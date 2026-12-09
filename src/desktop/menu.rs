use super::motion::{self, EASE_OUT};
use super::paint::{Panel, Pen, Rect, with_alpha};
use super::ui::{Hit, Ink, Ui};
use crate::ui::keys::Action;

const ITEM: f32 = 32.0;
const SEPARATOR: f32 = 9.0;
const PAD: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    App(Action),
    CopyLine,
    CopyTitle,
    Fullscreen,
}

pub struct Entry {
    pub label: String,
    pub command: Command,
}

pub struct Menu {
    pub at: (f32, f32),
    pub entries: Vec<Option<Entry>>,
    pub open: bool,
}

impl Menu {
    pub fn new(at: (f32, f32), entries: Vec<Option<Entry>>) -> Self {
        let mut entries: Vec<Option<Entry>> = entries.into_iter().fold(Vec::new(), |mut out, e| {
            if e.is_some() || out.last().is_some_and(|l: &Option<Entry>| l.is_some()) {
                out.push(e);
            }
            out
        });
        while entries.last().is_some_and(|e| e.is_none()) {
            entries.pop();
        }
        Self { at, entries, open: true }
    }

    pub fn command(&self, i: usize) -> Option<Command> {
        self.entries.get(i).and_then(|e| e.as_ref()).map(|e| e.command)
    }
}

pub fn entry(label: &str, command: Command) -> Option<Entry> {
    Some(Entry {
        label: label.to_string(),
        command,
    })
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, full: Rect, ink: &Ink) -> bool {
    let open = ui.menu.as_ref().is_some_and(|m| m.open);
    let k = ui.motion.toward(motion::key("context-menu", 0), open, 0.14, 0.1, EASE_OUT);
    let Some(menu) = ui.menu.take() else { return false };
    if k <= 0.0 && !open {
        return false;
    }
    let s = pen.scale;
    let width = menu
        .entries
        .iter()
        .flatten()
        .map(|e| pen.measure(&e.label, 13.5, 500))
        .fold(0.0f32, f32::max)
        + 28.0 * s;
    let width = width.max(200.0 * s);
    let height: f32 = menu.entries.iter().map(|e| if e.is_some() { ITEM } else { SEPARATOR }).sum::<f32>() * s + PAD * 2.0 * s;
    let (x, y) = menu.at;
    let x = if x + width > full.right() - 6.0 * s { (x - width).max(full.x + 6.0 * s) } else { x };
    let y = if y + height > full.bottom() - 6.0 * s { (y - height).max(full.y + 6.0 * s) } else { y };
    let rect = Rect::new(x, y, width, height);
    let fade = k.min(1.0);
    let shown = Rect::new(rect.x, rect.y - (1.0 - fade) * 6.0 * s, rect.w, rect.h).scale_about_center(0.97 + 0.03 * fade);
    pen.panel(shown, &Panel {
        fill: [0.07, 0.07, 0.1, 0.8 * fade],
        stroke: with_alpha(ink.stroke, fade),
        shadow: 22.0 * s,
        shadow_alpha: 0.34 * fade,
        glass: fade,
        ..ink.panel(12.0 * s, s)
    });
    if open {
        ui.hits.push((rect, Hit::MenuArea));
    }
    let mut cy = shown.y + PAD * s;
    for (i, e) in menu.entries.iter().enumerate() {
        match e {
            Some(e) => {
                let r = Rect::new(shown.x + PAD * s, cy, shown.w - PAD * 2.0 * s, ITEM * s);
                let hot = if open { ui.hover("menu-item", i, r) } else { 0.0 };
                if hot > 0.0 {
                    pen.fill(r, ink.a(0.28 * hot * fade), 7.0 * s);
                }
                pen.label_mid(&e.label, r.x + 10.0 * s, r.y + r.h / 2.0, 13.5, 500, ink.t((0.86 + 0.14 * hot) * fade));
                if open {
                    ui.hits.push((r, Hit::Menu(i)));
                }
                cy += ITEM * s;
            }
            None => {
                pen.fill(Rect::new(shown.x + 12.0 * s, cy + SEPARATOR * s / 2.0, shown.w - 24.0 * s, s.max(1.0)), ink.t(0.1 * fade), 0.0);
                cy += SEPARATOR * s;
            }
        }
    }
    let busy = k > 0.0 && k < 1.0;
    if open || k > 0.0 {
        ui.menu = Some(menu);
    }
    busy
}
