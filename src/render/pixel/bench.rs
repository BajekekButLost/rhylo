use std::time::Instant;

use super::*;
use crate::config::{AppearanceConfig, LyricsConfig, ScrollConfig};
use crate::lyrics::process::{PrepareOptions, prepare};
use crate::lyrics::{Credits, Lyrics, Syllable};
use crate::render::{Follow, TextLook};
use crate::theme::Theme;

const WORDS: [&str; 12] = ["shadow", "silver", "morning", "river", "golden", "thunder", "paper", "lantern", "ocean", "static", "neon", "gravity"];
const COLUMN: (f32, f32) = (1072.0, 1030.0);
const ROW: f32 = 24.0;

pub fn song() -> Lyrics {
    let mut t = 1.0;
    let lines = (0..40)
        .map(|i| {
            let start = t;
            let syllables = (0..5 + i % 4)
                .map(|w| {
                    let from = t;
                    t += 0.2 + ((i * 7 + w * 3) % 10) as f64 * 0.03;
                    Syllable {
                        text: WORDS[(i * 5 + w) % WORDS.len()].into(),
                        start: from,
                        end: t,
                        part_of_word: false,
                        roman: None,
                        roman_part_of_word: false,
                    }
                })
                .collect();
            let line = LyricLine {
                start,
                end: t,
                opposite: false,
                lead: VocalGroup { syllables, start, end: t, ..Default::default() },
                background: Vec::new(),
                background_only: false,
            };
            t += 0.12;
            line
        })
        .collect();
    Lyrics {
        kind: SyncKind::Syllable,
        lines,
        credits: Credits::default(),
        language: None,
        instrumental: false,
    }
}

fn percentile(sorted: &[f64], share: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * share) as usize]
}

fn report(name: &str, mut ms: Vec<f64>) {
    if ms.is_empty() {
        return;
    }
    ms.sort_by(f64::total_cmp);
    let mean = ms.iter().sum::<f64>() / ms.len() as f64;
    println!("{name:<28} mean {mean:5.2}  median {:5.2}  p95 {:5.2}  max {:5.2}", percentile(&ms, 0.5), percentile(&ms, 0.95), percentile(&ms, 1.0));
}

#[test]
#[ignore]
fn lyric_frame_times() {
    let lyrics = song();
    let hz = 60.0;
    let cells = Rect::new(0, 0, (COLUMN.0 / ROW * 2.0) as u16, (COLUMN.1 / ROW) as u16);
    for (style, manual) in [(VisualStyle::Rise, false), (VisualStyle::Rise, true), (VisualStyle::Flow, false), (VisualStyle::Flow, true)] {
        let appearance = AppearanceConfig { style, font_scale: 2.0, font_weight: 700, ..Default::default() };
        let prepared = prepare(&lyrics, PrepareOptions { interludes: true, interlude_threshold: 3.0, extend_lines: (style == VisualStyle::Flow).then_some(bloom::MAX_END_OFFSET), join_split_words: false, fix_background: false, background_interludes: true, hold_background: false });
        let mut theme = Theme::build(&appearance, None, None);
        theme.paint = Background::None;
        let mut renderer = PixelRenderer::new(load_fonts());
        let (mut sung, mut scrolling) = (Vec::new(), Vec::new());
        for frame in 0..(20.0 * hz) as usize {
            let t = 3.0 + frame as f64 / hz;
            let input = FrameInput {
                look: &TextLook::APP,
                prepared: &prepared,
                t,
                length: 240.0,
                wall: t,
                dt: 1.0 / hz,
                theme: &theme,
                appearance: &appearance,
                lyrics: &LyricsConfig::default(),
                scroll: &ScrollConfig::default(),
                follow: &Follow { manual, direct: false, offset: (t - 3.0) * 20.0, held: 0.0 },
                screen_height: cells.height,
                show_cursor: true,
                hover: &[],
                press: None,
                credit_source: None,
            };
            let started = Instant::now();
            renderer.render(&input, 1, cells, cells, (ROW / 2.0, ROW));
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            if frame as f64 > hz {
                if renderer.scroller.is_animating() { &mut scrolling } else { &mut sung }.push(ms);
            }
        }
        let name = format!("{style:?}{}", if manual { " by hand" } else { "" });
        report(&format!("{name}: still"), sung);
        report(&format!("{name}: scrolling"), scrolling);
    }
}
