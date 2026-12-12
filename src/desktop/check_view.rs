use std::sync::Arc;

use super::motion::{self, EASE_OUT};
use super::paint::{Panel, Pen, Rect, TextAlign};
use super::ui::{Hit, Ink, Ui};
use crate::providers::spicy_sdk::ChallengeFrame;

const TITLE: &str = "Quick check";
const MESSAGE: &str = "Spicy Lyrics wants to make sure you're a person before it loads lyrics.";
const DISMISS: &str = "Not now";
const WIDTH: f32 = 440.0;
const PAD: f32 = 28.0;
const WELL: f32 = 12.0;
const FOOT: f32 = 40.0;

pub fn key() -> u64 {
    motion::key("spicy-check", 0)
}

pub fn draw(ui: &mut Ui, pen: &mut Pen, live: Option<Arc<ChallengeFrame>>, full: Rect, ink: &Ink) -> f32 {
    let s = pen.scale;
    let on = live.is_some();
    if let Some(f) = live {
        ui.check = Some(f);
    }
    let k = ui.motion.toward(key(), on, motion::OPEN, motion::CLOSE, EASE_OUT);
    ui.check_frame = None;
    let Some(frame) = ui.check.clone() else { return 0.0 };
    if k <= 0.0 {
        ui.check = None;
        pen.text.atlas.drop_live(key());
        return 0.0;
    }
    let fade = k.clamp(0.0, 1.0);
    pen.panel(full, &Panel { glass: 0.7 * fade, ..Panel::flat([0.0, 0.0, 0.0, 0.26], 0.0) });
    pen.chunk();
    if on {
        ui.hits.push((full, Hit::CheckArea));
    }

    let fw = (frame.width as f32 * s).round();
    let fh = (frame.height as f32 * s).round();
    let w = (WIDTH * s).max(fw + (PAD + WELL) * 2.0 * s).min(full.w - 32.0 * s);
    let text_w = w - PAD * 2.0 * s;
    let message_h = pen.shape(MESSAGE, 13.5, 500, Some(text_w), TextAlign::Left).height;
    let well_h = fh + WELL * 2.0 * s;
    let h = 58.0 * s + message_h + 20.0 * s + well_h + 22.0 * s + FOOT * s + 24.0 * s;
    let r = full.centered(w, h.min(full.h - 32.0 * s));
    let r = Rect::new(r.x.round(), r.y.round(), r.w, r.h);
    let mark = pen.layer.mark();
    pen.panel(r, &ink.panel(24.0 * s, s).faded(fade));
    if on {
        ui.hits.push((r, Hit::CheckArea));
    }
    let x = r.x + PAD * s;
    pen.label_mid(TITLE, x, r.y + 34.0 * s, 20.0, 700, ink.t(0.96 * fade));
    pen.paragraph(MESSAGE, Rect::new(x, r.y + 58.0 * s, text_w, message_h), 13.5, 500, ink.t(0.62 * fade), TextAlign::Left);

    let well_w = fw + WELL * 2.0 * s;
    let well = Rect::new((r.x + (r.w - well_w) / 2.0).round(), (r.y + 58.0 * s + message_h + 20.0 * s).round(), well_w, well_h);
    pen.panel(well, &ink.well(16.0 * s, s).faded(fade));
    let spot = Rect::new((well.x + WELL * s).round(), (well.y + WELL * s).round(), fw, fh);
    pen.live_image(key(), frame.seq, (frame.width, frame.height), &frame.rgba, spot, fade);
    if on {
        ui.hits.push((spot, Hit::CheckFrame));
        ui.check_frame = Some((spot, (frame.width, frame.height)));
    }

    let cy = r.bottom() - 24.0 * s - FOOT * s / 2.0;
    let bw = pen.measure(DISMISS, 14.0, 600) + 44.0 * s;
    let b = Rect::new(r.right() - PAD * s - bw, cy - FOOT * s / 2.0, bw, FOOT * s);
    let hot = ui.hover("spicy-check-dismiss", 0, b);
    let down = ui.press("spicy-check-dismiss", 0, b);
    pen.panel(b.scale_about_center(1.0 - 0.03 * down), &ink.button(b.h / 2.0, s, hot, down).faded(fade));
    pen.label_mid_center(DISMISS, b.x + b.w / 2.0, cy, 14.0, 600, ink.t(0.9 * fade));
    if on {
        ui.hits.push((b, Hit::CheckDismiss));
    }

    let settle = 1.0 - fade;
    pen.layer.transform(mark, (r.x + r.w / 2.0, r.y + r.h / 2.0), 1.0 - 0.04 * settle, (0.0, 12.0 * s * settle));
    pen.chunk();
    fade
}
