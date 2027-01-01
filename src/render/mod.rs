pub mod cell;
pub mod effects;
pub mod interlude;
pub mod lineanim;
pub mod pixel;
pub mod scroll;

use crate::anim::Rgb;
use crate::config::{AppearanceConfig, LyricsConfig, ScrollConfig, VisualStyle};
use crate::lyrics::process::Prepared;
use crate::theme::Theme;
use scroll::{ScrollMode, ScrollMotion};

#[derive(Debug, Clone, Default)]
pub struct Follow {
    pub manual: bool,
    pub direct: bool,
    pub offset: f64,
    pub held: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextLook {
    pub align: Option<TextAlign>,
    pub padding: Option<f32>,
    pub focus: Option<f32>,
    pub line_height: Option<f32>,
    pub letter_spacing: f32,
    pub italic: bool,
    pub highlight: Option<Rgb>,
    pub glow: Option<Rgb>,
    pub inactive: f32,
    pub shadow: f32,
    pub outline: f32,
}

impl TextLook {
    pub const APP: TextLook = TextLook {
        align: None,
        padding: None,
        focus: None,
        line_height: None,
        letter_spacing: 0.0,
        italic: false,
        highlight: None,
        glow: None,
        inactive: 1.0,
        shadow: 0.0,
        outline: 0.0,
    };
}

impl Default for TextLook {
    fn default() -> Self {
        Self::APP
    }
}

pub struct FrameInput<'a> {
    pub look: &'a TextLook,
    pub prepared: &'a Prepared,
    pub t: f64,
    pub length: f64,
    pub wall: f64,
    pub dt: f64,
    pub theme: &'a Theme,
    pub appearance: &'a AppearanceConfig,
    pub lyrics: &'a LyricsConfig,
    pub scroll: &'a ScrollConfig,
    pub follow: &'a Follow,
    pub screen_height: u16,
    pub show_cursor: bool,
    pub hover: &'a [(f64, f32)],
    pub press: Option<(f64, f32)>,
    pub credit_source: Option<&'a str>,
}

impl FrameInput<'_> {
    pub fn style(&self) -> VisualStyle {
        self.appearance.style
    }

    pub fn unsynced_offset(&self, extent: f64, total: f64, viewport: f64, margin: f64) -> f64 {
        unsynced_offset(self.t + self.follow.held, self.length, extent, total, viewport, margin)
    }

    pub fn scroll_motion(&self) -> ScrollMotion {
        let mode = match self.style() {
            VisualStyle::Rise => ScrollMode::chosen(self.scroll.staggered, self.scroll.smooth),
            VisualStyle::Flow => ScrollMode::flow(),
        };
        let unsynced = self.prepared.lyrics.kind == crate::lyrics::SyncKind::Static;
        ScrollMotion {
            mode: if unsynced { mode.as_one_page() } else { mode },
            speed: self.scroll.speed,
        }
    }

    pub fn scroll_target(&self, t: f64, motion: &ScrollMotion, distance_px: impl Fn(usize, usize) -> f64) -> (usize, f64) {
        let target = landing(self.prepared, t + self.follow.held + self.scroll.lead_ms as f64 / 1000.0, motion, distance_px);
        (target, self.prepared.silence_before(target))
    }
}

fn landing(prepared: &Prepared, at: f64, motion: &ScrollMotion, distance_px: impl Fn(usize, usize) -> f64) -> usize {
    let share = motion.arrival_share();
    prepared.scroll_landing(at, |from, to| share * motion.duration(distance_px(from, to), prepared.silence_before(to)))
}

fn unsynced_offset(t: f64, length: f64, extent: f64, total: f64, viewport: f64, margin: f64) -> f64 {
    let top = -margin;
    if extent + margin <= viewport || length <= 0.0 {
        return top;
    }
    let bottom = total - viewport + margin;
    top + (bottom - top) * (t / length).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Default)]
pub struct FrameInfo {
    pub base: f64,
    pub total: f64,
    pub viewport: f64,
    pub animating: bool,
    pub target: Option<usize>,
    pub cursor_item: Option<usize>,
    pub links: Vec<LinkSpan>,
    pub hits: Vec<Hit>,
    pub marks: Vec<Mark>,
}

#[derive(Debug, Clone, Copy)]
pub struct Mark {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub time: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub y: u16,
    pub x0: u16,
    pub x1: u16,
    pub time: f64,
}

pub fn push_px_hit(hits: &mut Vec<Hit>, rect: (f32, f32, f32, f32), cell: (f32, f32), clip_rows: (u16, u16), time: f64) {
    let (x0, y0, x1, y1) = rect;
    let (cw, ch) = cell;
    let r0 = (y0 / ch).floor().max(clip_rows.0 as f32) as u16;
    let r1 = ((y1 / ch).ceil() as u16).min(clip_rows.1);
    let c0 = (x0 / cw).floor().max(0.0) as u16;
    let c1 = (x1 / cw).ceil().max(0.0) as u16;
    for y in r0..r1 {
        hits.push(Hit { y, x0: c0, x1: c1, time });
    }
}

#[derive(Debug, Clone)]
pub struct LinkSpan {
    pub x: u16,
    pub y: u16,
    pub text: String,
    pub url: String,
    pub fg: Rgb,
    pub bg: Option<Rgb>,
    pub bold: bool,
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    use super::interlude::{InterludeSpace, travel};
    use super::scroll::{ScrollInput, ScrollMode, ScrollMotion, Scroller};
    use super::{Follow, FrameInfo, FrameInput, TextLook, landing, unsynced_offset};
    use crate::config::{AppearanceConfig, LyricsConfig, ScrollConfig};
    use crate::lyrics::process::jumble::jumbled;
    use crate::lyrics::process::{ItemKind, PrepareOptions, prepare};
    use crate::lyrics::{LyricLine, Lyrics, SyncKind, VocalGroup};
    use crate::theme::Theme;

    fn modes() -> [ScrollMode; 5] {
        [
            ScrollMode::chosen(false, false),
            ScrollMode::chosen(true, false),
            ScrollMode::chosen(false, true),
            ScrollMode::chosen(true, true),
            ScrollMode::flow(),
        ]
    }

    fn play(seed: u64, hold_background: bool, motion: ScrollMotion, skips: bool, reserve: bool) {
        let prepared = prepare(
            &jumbled(seed),
            PrepareOptions {
                interludes: true,
                interlude_threshold: 3.0,
                extend_lines: None,
                join_split_words: false,
                fix_background: false,
                background_interludes: seed.is_multiple_of(2),
                hold_background,
            },
        );
        let mut tops = Vec::new();
        let mut end = 0.0;
        for (i, item) in prepared.items.iter().enumerate() {
            tops.push(end);
            end += match item.kind {
                ItemKind::Interlude { .. } => 60.0,
                ItemKind::Line(_) => [75.0, 124.0, 173.0][(i as u64 + seed) as usize % 3],
            };
        }
        let (viewport, anchor) = (800.0, 320.0);
        let mut scroller = Scroller::default();
        let mut space = InterludeSpace::default();
        let mut previous: Vec<f64> = Vec::new();
        for frame in 0..5_400 {
            let now = frame as f64 / 60.0;
            let target = if skips {
                landing(&prepared, now + 0.25, &motion, |from, to| travel(&prepared, &tops, reserve, from, to))
            } else {
                prepared.scroll_target(now + 0.25)
            };
            let mut spacing = space.settle(&prepared, &tops, end, now, target, now, reserve);
            scroller.update(ScrollInput {
                now,
                dt: 1.0 / 60.0,
                desired: spacing.tops[target] - anchor,
                target,
                tops: &spacing.tops,
                motion,
                silence: 0.5,
                viewport,
                unit_px: 1.0,
                manual: false,
                direct: false,
            });
            if scroller.jumped() {
                space.snap();
            }
            space.show(&mut spacing, now);
            let places: Vec<f64> = (0..=target).map(|i| tops[i] - spacing.shift(i) - scroller.base() + scroller.item_offset(i, now)).collect();
            for (i, (place, before)) in places.iter().zip(&previous).enumerate() {
                assert!(*place <= before + 0.01, "seed {seed} {motion:?} skips {skips}: item {i} of {target} went {before} -> {place} at {now}");
            }
            previous = places;
        }
    }

    #[test]
    fn playing_forward_never_moves_the_followed_line_down() {
        for seed in 0..60 {
            for (i, mode) in modes().into_iter().enumerate() {
                let motion = |speed: f64| ScrollMotion { mode, speed };
                play(seed, (seed + i as u64).is_multiple_of(2), motion(1.0), false, seed.is_multiple_of(5));
                if seed < 6 {
                    for hold_background in [false, true] {
                        play(seed, hold_background, motion(1.0), true, seed == 0);
                        play(seed, hold_background, motion(0.3), true, seed == 0);
                    }
                }
            }
        }
    }

    #[test]
    fn playing_forward_never_moves_the_landing_up_in_any_mode() {
        for seed in 0..60 {
            let prepared = prepare(
                &jumbled(seed),
                PrepareOptions {
                    interludes: true,
                    interlude_threshold: 3.0,
                    extend_lines: None,
                    join_split_words: false,
                    fix_background: false,
                    background_interludes: seed.is_multiple_of(3),
                    hold_background: seed.is_multiple_of(2),
                },
            );
            let tops: Vec<f64> = (0..prepared.items.len() as u64).map(|i| (i * 90 + i * seed % 7 * 10) as f64).collect();
            for mode in modes() {
                for speed in [0.25, 1.0, 3.0] {
                    let motion = ScrollMotion { mode, speed };
                    let share = motion.arrival_share();
                    let arrival = |from: usize, to: usize| {
                        assert!(from <= to);
                        share * motion.duration(travel(&prepared, &tops, false, from, to), prepared.silence_before(to))
                    };
                    let mut last = 0;
                    for frame in 0..1_800 {
                        let t = frame as f64 * 0.05;
                        let item = prepared.scroll_landing(t, arrival);
                        assert!(item >= last, "seed {seed} {motion:?}: {last} -> {item} at {t}");
                        assert!(item >= prepared.scroll_target(t), "seed {seed} {motion:?}: behind at {t}");
                        last = item;
                    }
                }
            }
        }
    }

    #[test]
    fn a_longer_way_to_a_short_line_makes_the_default_scroll_pass_it() {
        let line = |start: f64, end: f64| LyricLine {
            start,
            end,
            opposite: false,
            lead: VocalGroup::single("line".into(), start, end),
            background: vec![],
            background_only: false,
        };
        let lyrics = Lyrics { kind: SyncKind::Line, lines: vec![line(0.0, 2.0), line(1.0, 2.3), line(2.2, 5.0)], credits: Default::default(), language: None, instrumental: false };
        let prepared = prepare(&lyrics, PrepareOptions { interludes: false, interlude_threshold: 3.0, extend_lines: None, join_split_words: false, fix_background: false, background_interludes: false, hold_background: false });
        let lands = |mode: ScrollMode, height: f64| landing(&prepared, 2.0, &ScrollMotion { mode, speed: 1.0 }, |from, to| (to - from) as f64 * height);
        let [quick, _, smooth, both, flow] = modes();
        assert_eq!((lands(quick, 60.0), lands(quick, 2000.0)), (1, 2));
        for mode in [smooth, both, flow] {
            assert_eq!(lands(mode, 60.0), lands(mode, 2000.0), "{mode:?}");
        }
        assert_eq!((lands(smooth, 60.0), lands(both, 60.0)), (2, 2));
    }

    fn overlap_bases(mut render: impl FnMut(&FrameInput, Rect) -> FrameInfo) -> Vec<f64> {
        let lines = [(10.0, 20.0), (12.0, 14.0), (18.0, 22.0)].map(|(start, end)| LyricLine {
            start,
            end,
            opposite: false,
            lead: VocalGroup::single("line".into(), start, end),
            background: vec![],
            background_only: false,
        });
        let lyrics = Lyrics { kind: SyncKind::Line, lines: lines.to_vec(), credits: Default::default(), language: None, instrumental: false };
        let prepared = prepare(&lyrics, PrepareOptions { interludes: false, interlude_threshold: 3.0, extend_lines: None, join_split_words: false, fix_background: false, background_interludes: false, hold_background: false });
        let appearance = AppearanceConfig::default();
        let theme = Theme::build(&appearance, None, None);
        [11.0, 13.0, 15.0, 17.0, 19.0, 21.0, 13.0]
            .iter()
            .enumerate()
            .map(|(frame, &t)| {
                let input = FrameInput {
                    look: &TextLook::APP,
                    prepared: &prepared,
                    t,
                    length: 30.0,
                    wall: frame as f64 * 2.0,
                    dt: 1.0 / 60.0,
                    theme: &theme,
                    appearance: &appearance,
                    lyrics: &LyricsConfig::default(),
                    scroll: &ScrollConfig::default(),
                    follow: &Follow::default(),
                    screen_height: 20,
                    show_cursor: false,
                    hover: &[],
                    press: None,
                    credit_source: None,
                };
                render(&input, Rect::new(0, 0, 60, 20)).base
            })
            .collect()
    }

    #[test]
    fn both_renderers_hold_the_scroll_during_a_short_overlap() {
        let mut cell = super::cell::CellRenderer::default();
        let mut pixel = super::pixel::PixelRenderer::new(super::pixel::load_fonts());
        let cell = overlap_bases(|input, area| cell.render(input, 1, area, &mut Buffer::empty(area)));
        let pixel = overlap_bases(|input, area| pixel.render(input, 1, area, area, (10.0, 22.0)).info);
        for bases in [cell, pixel] {
            assert!(bases[..4].iter().all(|b| *b == bases[0]), "{bases:?}");
            assert!(bases[4] > bases[0], "{bases:?}");
            assert_eq!(bases[5], bases[4]);
            assert_eq!(bases[6], bases[0]);
        }
    }

    #[test]
    fn unsynced_lyrics_that_fit_stay_at_the_top() {
        assert_eq!(unsynced_offset(100.0, 200.0, 19.0, 19.0, 20.0, 1.0), -1.0);
        assert_eq!(unsynced_offset(100.0, 200.0, 5.0, 5.0, 20.0, 1.0), -1.0);
    }

    #[test]
    fn unsynced_padding_does_not_count_towards_fitting() {
        assert_eq!(unsynced_offset(100.0, 200.0, 18.0, 21.0, 20.0, 1.0), -1.0);
    }

    #[test]
    fn unsynced_lyrics_scroll_from_top_to_bottom() {
        assert_eq!(unsynced_offset(0.0, 200.0, 50.0, 50.0, 20.0, 1.0), -1.0);
        assert_eq!(unsynced_offset(100.0, 200.0, 50.0, 50.0, 20.0, 1.0), 15.0);
        assert_eq!(unsynced_offset(250.0, 200.0, 50.0, 50.0, 20.0, 1.0), 31.0);
        assert_eq!(unsynced_offset(200.0, 200.0, 48.0, 50.0, 20.0, 1.0), 31.0);
    }

    #[test]
    fn unsynced_lyrics_wait_for_a_length() {
        assert_eq!(unsynced_offset(100.0, 0.0, 50.0, 50.0, 20.0, 1.0), -1.0);
    }
}
