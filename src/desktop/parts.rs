use super::lyrics;
use super::paint::Rect;
use crate::anim::Rgb;
use crate::config::Config;
use crate::render::TextLook;

pub const STRIP_BELOW: f32 = 480.0;
pub const VOLUME_MIN_WIDTH: f32 = 650.0;
const EMBEDDED_VOLUME_MIN_WIDTH: f32 = 420.0;
const STRIP_COVER: f32 = 0.36;
const STRIP_TEXT: f32 = 44.0;
const STRIP_FOOT: f32 = 44.0;
const STRIP_GAP: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    pub cover: bool,
    pub art: bool,
    pub title: bool,
    pub progress: bool,
    pub buttons: bool,
    pub modes: bool,
    pub volume: bool,
    pub lyrics: bool,
    pub messages: bool,
}

impl Parts {
    pub fn of(cfg: &Config) -> Self {
        Self {
            cover: cfg.appearance.show_header,
            art: cfg.appearance.album_art,
            title: cfg.appearance.show_header,
            progress: cfg.appearance.show_progress,
            buttons: true,
            modes: true,
            volume: cfg.desktop.show_volume,
            lyrics: true,
            messages: true,
        }
    }

    pub fn header(&self) -> bool {
        self.cover || self.title
    }

    pub fn footer(&self) -> bool {
        self.progress || self.buttons || self.volume
    }

    pub fn only_lyrics(&self) -> bool {
        self.lyrics && !self.header() && !self.footer() && !self.modes && !self.messages
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Embed {
    pub parts: Parts,
    pub area: Rect,
    pub look: TextLook,
    pub ink: Option<Rgb>,
    pub lines: u16,
    pub inner_fade: [bool; 2],
    pub inner_fade_size: Option<f32>,
    pub idle_text: Option<String>,
    pub clear: bool,
}

pub fn volume_fits(embedded: bool, width: f32, s: f32) -> bool {
    width >= if embedded { EMBEDDED_VOLUME_MIN_WIDTH } else { VOLUME_MIN_WIDTH } * s
}

pub fn lines_area(cfg: &Config, look: &TextLook, lines: u16, within: Rect, room: Rect, s: f32) -> (Rect, Option<f32>) {
    if lines == 0 {
        return (within, None);
    }
    let font_px = (cfg.desktop.text_size * s).max(8.0);
    let (pitch, gap) = crate::render::pixel::line_pitch(cfg.appearance.style, font_px, look.line_height);
    let row = lyrics::row_height(cfg, s);
    let tall = ((pitch * lines as f32 / row).ceil() * row).min(room.h).max(font_px);
    let y = room.y + (room.h - tall) * look.focus.unwrap_or(0.5);
    (Rect::new(within.x, y, within.w, tall), Some(gap * 0.5))
}

pub fn edge_fade(area: Rect, s: f32) -> f32 {
    (area.h * 0.14).min(110.0 * s)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    pub cover: Option<Rect>,
    pub text: Option<Rect>,
    pub lyrics: Rect,
    pub foot: Option<Rect>,
}

impl Strip {
    pub fn wanted(parts: &Parts, area: Rect, s: f32) -> bool {
        !parts.header() || area.h < STRIP_BELOW * s
    }

    pub fn new(parts: &Parts, area: Rect, s: f32) -> Self {
        let pad = (area.h * 0.08).clamp(8.0 * s, 24.0 * s);
        let r = area.inset(pad);
        let cover = parts.cover.then(|| {
            let side = r.h.min(r.w * STRIP_COVER);
            Rect::new(r.x, r.y + (r.h - side) / 2.0, side, side)
        });
        let x = cover.map_or(r.x, |c| c.right() + 18.0 * s);
        let w = (r.right() - x).max(1.0);
        let text_h = if parts.title { STRIP_TEXT * s } else { 0.0 };
        let foot_h = if parts.footer() { STRIP_FOOT * s } else { 0.0 };
        let gap = STRIP_GAP * s;
        let (top, bottom) = if parts.lyrics {
            (r.y, r.bottom() - foot_h)
        } else {
            let between = if parts.title && parts.footer() { gap } else { 0.0 };
            let top = r.y + ((r.h - text_h - foot_h - between) / 2.0).max(0.0);
            (top, top + text_h + between)
        };
        let from = if parts.title { top + text_h + gap } else { r.y };
        let to = if parts.footer() { bottom - gap } else { r.bottom() };
        let (lx, lw) = if parts.header() { (x, w) } else { (area.x, area.w) };
        Self {
            cover,
            text: parts.title.then(|| Rect::new(x, top, w, text_h)),
            lyrics: Rect::new(lx, from, lw, (to - from).max(1.0)),
            foot: parts.footer().then(|| Rect::new(x, bottom, w, foot_h)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Parts = Parts {
        cover: true,
        art: true,
        title: true,
        progress: true,
        buttons: true,
        modes: true,
        volume: true,
        lyrics: true,
        messages: true,
    };

    #[test]
    fn a_strip_keeps_its_parts_apart() {
        let area = Rect::new(20.0, 10.0, 900.0, 200.0);
        let st = Strip::new(&ALL, area, 1.0);
        let (cover, text, foot) = (st.cover.unwrap(), st.text.unwrap(), st.foot.unwrap());
        assert!(cover.right() < text.x && cover.w == cover.h);
        assert!(text.bottom() <= st.lyrics.y && st.lyrics.bottom() <= foot.y);
        assert!(foot.bottom() <= area.bottom() && foot.right() <= area.right());
        assert!(st.lyrics.h > 60.0);
    }

    #[test]
    fn parts_left_out_give_their_room_away() {
        let area = Rect::new(0.0, 0.0, 900.0, 200.0);
        let bare = Parts { cover: false, title: false, ..ALL };
        let st = Strip::new(&bare, area, 1.0);
        assert!(st.cover.is_none() && st.text.is_none());
        assert_eq!((st.lyrics.x, st.lyrics.w), (0.0, 900.0));
        let card = Strip::new(&Parts { lyrics: false, ..ALL }, area, 1.0);
        let (text, foot) = (card.text.unwrap(), card.foot.unwrap());
        assert!(text.y > 20.0 && foot.bottom() < 180.0 && foot.y >= text.bottom());
        assert!(Strip::wanted(&bare, Rect::new(0.0, 0.0, 1920.0, 1080.0), 1.0));
        assert!(!Strip::wanted(&ALL, Rect::new(0.0, 0.0, 1920.0, 1080.0), 1.0));
        assert!(Strip::wanted(&ALL, area, 1.0));
    }

    #[test]
    fn only_lyrics_means_nothing_else() {
        let none = Parts { cover: false, art: false, title: false, progress: false, buttons: false, modes: false, volume: false, lyrics: true, messages: false };
        assert!(none.only_lyrics());
        assert!(!Parts { messages: true, ..none }.only_lyrics());
        assert!(!Parts { lyrics: false, ..none }.only_lyrics());
    }
}
