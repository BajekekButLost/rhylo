use super::motion::{self, EASE_OUT};
use super::paint::{Panel, Pen, Rect};
use super::ui::{Hit, Ink, Ui};
use crate::ui::keys::Action;

const ITEM: f32 = 32.0;
const SEPARATOR: f32 = 9.0;
const PAD: f32 = 6.0;
const BUTTON_H: f32 = 24.0;
const BUTTON_GAP: f32 = 4.0;
const BUTTON_TEXT: f32 = 12.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    App(Action),
    CopyLine,
    CopyTitle,
    Artwork,
    Fullscreen,
    Performance,
}

pub struct Entry {
    pub label: String,
    pub command: Option<Command>,
    pub buttons: Vec<Button>,
}

pub struct Button {
    pub label: String,
    pub command: Command,
    pub current: bool,
    pub keep_open: bool,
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
        self.entries.get(i).and_then(|e| e.as_ref()).and_then(|e| e.command)
    }

    pub fn button(&self, i: usize, j: usize) -> Option<&Button> {
        self.entries.get(i).and_then(|e| e.as_ref()).and_then(|e| e.buttons.get(j))
    }
}

pub fn entry(label: &str, command: Command) -> Option<Entry> {
    Some(Entry {
        label: label.to_string(),
        command: Some(command),
        buttons: Vec::new(),
    })
}

pub fn row(label: &str, buttons: Vec<Button>) -> Option<Entry> {
    Some(Entry {
        label: label.to_string(),
        command: None,
        buttons,
    })
}

pub fn button(label: &str, command: Command, current: bool, keep_open: bool) -> Button {
    Button {
        label: label.to_string(),
        command,
        current,
        keep_open,
    }
}

fn button_w(pen: &mut Pen, b: &Button) -> f32 {
    pen.measure(&b.label, BUTTON_TEXT, 600) + 20.0 * pen.scale
}

fn buttons_w(pen: &mut Pen, e: &Entry) -> f32 {
    let s = pen.scale;
    e.buttons.iter().map(|b| button_w(pen, b) + BUTTON_GAP * s).sum::<f32>()
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, full: Rect, ink: &Ink) -> bool {
    let open = ui.menu.as_ref().is_some_and(|m| m.open);
    let k = ui.motion.toward(motion::key("context-menu", 0), open, motion::POP_IN, motion::POP_OUT, EASE_OUT);
    let Some(menu) = ui.menu.take() else { return false };
    if k <= 0.0 && !open {
        return false;
    }
    let s = pen.scale;
    let width = menu
        .entries
        .iter()
        .flatten()
        .map(|e| pen.measure(&e.label, 13.5, 500) + if e.buttons.is_empty() { 0.0 } else { buttons_w(pen, e) + 20.0 * s })
        .fold(0.0f32, f32::max)
        + 28.0 * s;
    let width = width.max(200.0 * s);
    let height: f32 = menu.entries.iter().map(|e| if e.is_some() { ITEM } else { SEPARATOR }).sum::<f32>() * s + PAD * 2.0 * s;
    let (x, y) = menu.at;
    let x = if x + width > full.right() - 6.0 * s { (x - width).max(full.x + 6.0 * s) } else { x };
    let y = if y + height > full.bottom() - 6.0 * s { (y - height).max(full.y + 6.0 * s) } else { y };
    let rect = Rect::new(x, y, width, height);
    let fade = k.min(1.0);
    let shown = rect;
    let mark = pen.layer.mark();
    let origin = (menu.at.0.clamp(rect.x, rect.right()), menu.at.1.clamp(rect.y, rect.bottom()));
    pen.panel(shown, &Panel { shadow: 18.0 * s, ..ink.panel(14.0 * s, s) }.faded(fade));
    if open {
        ui.hits.push((rect, Hit::MenuArea));
    }
    let mut cy = shown.y + PAD * s;
    for (i, e) in menu.entries.iter().enumerate() {
        match e {
            Some(e) => {
                let r = Rect::new(shown.x + PAD * s, cy, shown.w - PAD * 2.0 * s, ITEM * s);
                let mid = r.y + r.h / 2.0;
                if e.buttons.is_empty() {
                    let hot = if open { ui.hover("menu-item", i, r) } else { 0.0 };
                    let down = if open { ui.press("menu-item", i, r) } else { 0.0 };
                    if hot > 0.0 {
                        pen.panel(r.scale_about_center(1.0 - 0.015 * down), &Panel { fill: ink.a(0.3 + 0.1 * down), ..ink.tinted(8.0 * s, s, 1.0) }.faded(hot * fade));
                    }
                    pen.label_mid(&e.label, r.x + 10.0 * s, mid, 13.5, 500, ink.t((0.86 + 0.14 * hot) * fade));
                    if open {
                        ui.hits.push((r, Hit::Menu(i)));
                    }
                } else {
                    pen.label_mid(&e.label, r.x + 10.0 * s, mid, 13.5, 500, ink.t(0.86 * fade));
                    let mut x = r.right() - 4.0 * s - buttons_w(pen, e) + BUTTON_GAP * s;
                    for (j, b) in e.buttons.iter().enumerate() {
                        let w = button_w(pen, b);
                        let br = Rect::new(x, mid - BUTTON_H * s / 2.0, w, BUTTON_H * s);
                        let hot = if open && !b.current { ui.hover("menu-button", i * 8 + j, br) } else { 0.0 };
                        let down = if open && !b.current { ui.press("menu-button", i * 8 + j, br) } else { 0.0 };
                        let look = if b.current { ink.gloss(ink.a(0.88), BUTTON_H * s / 2.0, s) } else { ink.button(BUTTON_H * s / 2.0, s, hot, down) };
                        pen.panel(br.scale_about_center(1.0 - 0.04 * down), &look.faded(fade));
                        let color = if b.current { ink.on_accent(fade) } else { ink.t((0.78 + 0.2 * hot) * fade) };
                        pen.label_mid_center(&b.label, br.x + br.w / 2.0, mid, BUTTON_TEXT, 600, color);
                        if open && !b.current {
                            ui.hits.push((br, Hit::MenuButton(i, j)));
                        }
                        x += w + BUTTON_GAP * s;
                    }
                }
                cy += ITEM * s;
            }
            None => {
                pen.fill(Rect::new(shown.x + 12.0 * s, cy + SEPARATOR * s / 2.0, shown.w - 24.0 * s, s.max(1.0)), ink.t(0.1 * fade), 0.0);
                cy += SEPARATOR * s;
            }
        }
    }
    pen.layer.transform(mark, origin, if open { 0.92 + 0.08 * fade } else { 0.96 + 0.04 * fade }, (0.0, 0.0));
    let busy = k > 0.0 && k < 1.0;
    if open || k > 0.0 {
        ui.menu = Some(menu);
    }
    busy
}
