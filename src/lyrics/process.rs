use std::ops::Range;

use super::{background, Lyrics, Syllable, SyncKind, VocalGroup};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    NotSung,
    Active,
    Sung,
}

pub fn state(t: f64, start: f64, end: f64) -> State {
    if t < start {
        State::NotSung
    } else if t >= end {
        State::Sung
    } else {
        State::Active
    }
}

pub fn progress(t: f64, start: f64, end: f64) -> f64 {
    if end <= start {
        return if t >= start { 1.0 } else { 0.0 };
    }
    ((t - start) / (end - start)).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ItemKind {
    Line(usize),
    Interlude { start: f64, end: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub kind: ItemKind,
    pub start: f64,
    pub end: f64,
    pub opposite: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct PrepareOptions {
    pub interludes: bool,
    pub interlude_threshold: f64,
    pub extend_lines: Option<f64>,
    pub join_split_words: bool,
    pub fix_background: bool,
    pub background_interludes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ScrollStep {
    at: f64,
    item: usize,
}

#[derive(Debug, Clone)]
pub struct Prepared {
    pub lyrics: Lyrics,
    pub items: Vec<Item>,
    steps: Vec<ScrollStep>,
}

#[derive(Debug, Clone)]
pub struct WordSpan {
    pub syllables: Range<usize>,
    pub start: f64,
    pub end: f64,
    pub letters: usize,
}

pub fn words(group: &VocalGroup) -> Vec<WordSpan> {
    let mut out = Vec::new();
    let mut begin = 0;
    for (i, s) in group.syllables.iter().enumerate() {
        if !s.part_of_word || i + 1 == group.syllables.len() {
            let range = begin..i + 1;
            let syl = &group.syllables[range.clone()];
            out.push(WordSpan {
                start: syl.first().map(|s| s.start).unwrap_or(0.0),
                end: syl.last().map(|s| s.end).unwrap_or(0.0),
                letters: syl.iter().map(|s| letter_count(&s.text)).sum(),
                syllables: range,
            });
            begin = i + 1;
        }
    }
    out
}

pub fn syllable_spans(group: &VocalGroup) -> Vec<WordSpan> {
    group
        .syllables
        .iter()
        .enumerate()
        .map(|(i, s)| WordSpan {
            syllables: i..i + 1,
            start: s.start,
            end: s.end,
            letters: letter_count(&s.text),
        })
        .collect()
}

pub fn letter_count(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

pub fn is_rtl(text: &str) -> bool {
    text.chars().any(|c| {
        let c = c as u32;
        (0x0590..=0x08FF).contains(&c) || (0xFB1D..=0xFDFF).contains(&c) || (0xFE70..=0xFEFF).contains(&c)
    })
}

pub fn is_unspaced(text: &str) -> bool {
    text.chars().any(|c| {
        let c = c as u32;
        (0x3040..=0x30FF).contains(&c)
            || (0x3400..=0x9FFF).contains(&c)
            || (0xAC00..=0xD7AF).contains(&c)
            || (0x0E00..=0x0E7F).contains(&c)
            || (0xF900..=0xFAFF).contains(&c)
    })
}

pub fn spring_emphasis(s: &Syllable) -> bool {
    s.end - s.start >= 1.0 && letter_count(&s.text) >= 1 && !is_rtl(&s.text)
}

pub fn bloom_emphasis(group: &VocalGroup, word: &WordSpan, background: bool) -> bool {
    if background || word.end - word.start < 1.0 || !(2..=7).contains(&word.letters) {
        return false;
    }
    !group.syllables[word.syllables.clone()]
        .iter()
        .any(|s| is_rtl(&s.text))
}

fn join_group(group: &mut VocalGroup) {
    let mut out: Vec<Syllable> = Vec::new();
    let mut run: Vec<Syllable> = Vec::new();
    let flush = |run: &mut Vec<Syllable>, out: &mut Vec<Syllable>| {
        if run.is_empty() {
            return;
        }
        let blocked = run.len() == 1
            || run.iter().any(|s| {
                is_unspaced(&s.text) || s.text.contains(' ') || s.text.ends_with('-') || s.text.ends_with('/')
            });
        if blocked {
            out.append(run);
            return;
        }
        let first = run.first().cloned().unwrap();
        let last = run.last().cloned().unwrap();
        let roman = if run.iter().all(|s| s.roman.is_some()) {
            Some(run.iter().filter_map(|s| s.roman.clone()).collect::<String>())
        } else {
            None
        };
        out.push(Syllable {
            text: run.iter().map(|s| s.text.as_str()).collect(),
            start: first.start,
            end: last.end,
            part_of_word: last.part_of_word,
            roman,
            roman_part_of_word: last.roman_part_of_word,
        });
        run.clear();
    };
    for s in group.syllables.drain(..) {
        let continues = s.part_of_word;
        run.push(s);
        if !continues {
            flush(&mut run, &mut out);
        }
    }
    flush(&mut run, &mut out);
    group.syllables = out;
}

pub fn prepare(source: &Lyrics, opts: PrepareOptions) -> Prepared {
    let mut lyrics = source.clone();
    if opts.fix_background {
        background::split_background(&mut lyrics);
    }
    lyrics.sort();
    if opts.join_split_words && lyrics.kind == SyncKind::Syllable {
        for line in &mut lyrics.lines {
            join_group(&mut line.lead);
            for bg in &mut line.background {
                join_group(bg);
            }
        }
    }
    let mut items = Vec::new();
    if lyrics.kind == SyncKind::Static {
        for (i, _) in lyrics.lines.iter().enumerate() {
            items.push(Item {
                kind: ItemKind::Line(i),
                start: 0.0,
                end: 0.0,
                opposite: false,
            });
        }
        return Prepared::new(lyrics, items);
    }
    let n = lyrics.lines.len();
    if let Some(max) = opts.extend_lines {
        for i in 0..n.saturating_sub(1) {
            let next_start = lyrics.lines[i + 1].start;
            let line = &mut lyrics.lines[i];
            let gap = next_start - line.end;
            if gap > 0.0 && gap < opts.interlude_threshold {
                line.end = next_start.min(line.end + max);
            }
        }
    }
    let threshold = opts.interlude_threshold;
    let mut sung_until = 0.0f64;
    for i in 0..n {
        let line = &lyrics.lines[i];
        if opts.interludes {
            let (prev_end, next_start) = if opts.background_interludes {
                (if i == 0 { 0.0 } else { lyrics.lines[i - 1].end }, line.start)
            } else {
                (sung_until, line.background.iter().map(|b| b.start).fold(line.start, f64::min))
            };
            if next_start - prev_end >= threshold {
                items.push(Item {
                    kind: ItemKind::Interlude {
                        start: prev_end,
                        end: next_start,
                    },
                    start: prev_end,
                    end: next_start,
                    opposite: line.opposite,
                });
            }
        }
        sung_until = sung_until.max(line.end).max(line.full_end());
        items.push(Item {
            kind: ItemKind::Line(i),
            start: line.start,
            end: line.full_end(),
            opposite: line.opposite,
        });
    }
    Prepared::new(lyrics, items)
}

impl Prepared {
    fn new(lyrics: Lyrics, items: Vec<Item>) -> Self {
        let mut prepared = Self { lyrics, items, steps: Vec::new() };
        prepared.steps = prepared.scroll_steps();
        prepared
    }

    fn scroll_steps(&self) -> Vec<ScrollStep> {
        let mut times: Vec<f64> = self.items.iter().flat_map(|it| [it.start, it.end]).collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let mut steps = vec![ScrollStep { at: f64::NEG_INFINITY, item: self.scroll_target(f64::NEG_INFINITY) }];
        for at in times {
            let item = self.scroll_target(at);
            if steps.last().is_some_and(|s| s.item != item) {
                steps.push(ScrollStep { at, item });
            }
        }
        steps
    }

    pub fn scroll_landing(&self, t: f64, arrival: impl Fn(usize) -> f64) -> usize {
        let mut from = 0;
        loop {
            let Some(step) = self.steps.get(from) else { return 0 };
            let mut land = from;
            if self.items.get(step.item).is_some_and(|it| it.start < step.at) {
                while let Some(next) = self.steps.get(land + 1)
                    && next.item > self.steps[land].item
                    && next.at - step.at < arrival(self.steps[land].item)
                {
                    land += 1;
                }
            }
            match self.steps.get(land + 1) {
                Some(next) if next.at <= t => from = land + 1,
                _ => return self.steps[land].item,
            }
        }
    }

    pub fn silence_before(&self, item: usize) -> f64 {
        let Some(it) = self.items.get(item) else { return 0.5 };
        let prev_end = item.checked_sub(1).map_or(0.0, |p| self.items[p].end);
        (it.start - prev_end).max(0.0)
    }

    pub fn active_items(&self, t: f64) -> impl Iterator<Item = usize> + '_ {
        self.items
            .iter()
            .enumerate()
            .filter(move |(_, it)| t >= it.start && t < it.end)
            .map(|(i, _)| i)
    }

    pub fn scroll_target(&self, t: f64) -> usize {
        if self.items.is_empty() {
            return 0;
        }
        if self.lyrics.kind == SyncKind::Static {
            return 0;
        }
        let active: Vec<usize> = self.active_items(t).collect();
        match active.as_slice() {
            [] => self
                .items
                .iter()
                .rposition(|it| it.start <= t)
                .unwrap_or(0),
            [one] => *one,
            [first, .., last] => {
                let first_end = self.items[*first].end;
                let lookahead = self.items.get(first + 2).map(|it| it.start).unwrap_or(f64::MAX);
                if first_end <= lookahead { *first } else { *last }
            }
        }
    }

    pub fn all_sung(&self, t: f64) -> bool {
        self.items.last().map(|it| t >= it.end).unwrap_or(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Credits, LyricLine};

    fn line(start: f64, end: f64, text: &str) -> LyricLine {
        LyricLine {
            start,
            end,
            opposite: false,
            lead: VocalGroup::single(text.into(), start, end),
            background: vec![],
            background_only: false,
        }
    }

    fn opts() -> PrepareOptions {
        PrepareOptions {
            interludes: true,
            interlude_threshold: 3.0,
            extend_lines: None,
            join_split_words: false,
            fix_background: false,
            background_interludes: false,
        }
    }

    #[test]
    fn inserts_interludes() {
        let l = Lyrics {
            kind: SyncKind::Line,
            lines: vec![line(5.0, 7.0, "a"), line(7.5, 8.0, "b"), line(15.0, 16.0, "c")],
            credits: Credits::default(),
            language: None,
            instrumental: false,
        };
        let p = prepare(&l, opts());
        assert_eq!(p.items.len(), 5);
        assert!(matches!(p.items[0].kind, ItemKind::Interlude { .. }));
        assert!(matches!(p.items[3].kind, ItemKind::Interlude { .. }));
        assert_eq!(p.scroll_target(7.2), 1);
        assert_eq!(p.scroll_target(10.0), 3);
    }

    fn sung(times: &[(f64, f64)]) -> Prepared {
        let l = Lyrics {
            kind: SyncKind::Line,
            lines: times.iter().map(|&(start, end)| line(start, end, "a")).collect(),
            credits: Credits::default(),
            language: None,
            instrumental: false,
        };
        prepare(&l, opts())
    }

    fn landings(p: &Prepared, arrival: f64, times: &[f64]) -> Vec<usize> {
        times.iter().map(|t| p.scroll_landing(*t, |_| arrival)).collect()
    }

    #[test]
    fn a_line_that_ends_during_the_scroll_is_skipped() {
        let p = sung(&[(0.0, 2.0), (1.0, 2.3), (2.2, 5.0)]);
        assert_eq!(p.scroll_target(2.1), 1);
        assert_eq!(landings(&p, 0.5, &[1.9, 2.0, 2.2, 2.3, 4.0]), [0, 2, 2, 2, 2]);
        assert_eq!(landings(&p, 0.2, &[1.9, 2.0, 2.2, 2.3, 4.0]), [0, 1, 1, 2, 2]);
    }

    #[test]
    fn the_next_line_may_start_during_the_scroll() {
        let soon = sung(&[(0.0, 2.0), (1.0, 2.2), (2.4, 5.0)]);
        assert_eq!(landings(&soon, 0.5, &[1.9, 2.0, 2.3, 2.4]), [0, 2, 2, 2]);
        let later = sung(&[(0.0, 2.0), (1.0, 2.2), (3.0, 5.0)]);
        assert_eq!(landings(&later, 0.5, &[1.9, 2.0, 2.5, 3.0]), [0, 1, 1, 2]);
    }

    #[test]
    fn one_scroll_passes_every_line_that_ends_during_it() {
        let p = sung(&[(0.0, 2.0), (1.0, 2.1), (2.05, 2.3), (2.25, 2.45), (2.4, 6.0), (6.0, 7.0)]);
        assert_eq!(landings(&p, 0.5, &[1.9, 2.0, 2.1, 2.35, 2.5, 6.0]), [0, 4, 4, 4, 4, 5]);
    }

    #[test]
    fn short_lines_sung_one_after_another_are_not_skipped() {
        let p = sung(&[(0.0, 2.0), (2.0, 2.3), (2.3, 2.6), (2.6, 5.0)]);
        assert_eq!(landings(&p, 0.5, &[1.9, 2.0, 2.3, 2.6]), [0, 1, 2, 3]);
    }

    #[test]
    fn a_short_line_before_a_break_is_skipped() {
        let p = sung(&[(0.0, 2.0), (1.0, 2.3), (9.0, 10.0)]);
        assert!(matches!(p.items[2].kind, ItemKind::Interlude { .. }));
        assert_eq!(landings(&p, 0.5, &[1.9, 2.0, 2.3, 9.0]), [0, 2, 2, 3]);
    }

    #[test]
    fn landings_never_flicker() {
        let p = sung(&[(0.0, 2.0), (1.0, 2.3), (2.2, 2.5), (2.4, 2.9), (2.8, 3.0), (2.9, 6.0), (5.0, 6.4), (6.3, 9.0)]);
        for arrival in [0.1, 0.3, 0.5, 1.0, 4.0] {
            let mut changes: Vec<(f64, usize)> = vec![(f64::NEG_INFINITY, 0)];
            for i in 0..9000 {
                let t = i as f64 / 1000.0;
                let item = p.scroll_landing(t, |_| arrival);
                let (at, last) = changes[changes.len() - 1];
                if item != last {
                    assert!(item > last);
                    assert!(t - at >= arrival - 2e-3, "{arrival}: {changes:?} then {item} at {t}");
                    changes.push((t, item));
                }
            }
            assert_eq!(changes.last().unwrap().1, 7);
        }
    }

    #[test]
    fn extended_lines_stop_at_their_cap() {
        let l = Lyrics {
            kind: SyncKind::Line,
            lines: vec![line(1.0, 2.0, "a"), line(4.0, 5.0, "b"), line(5.3, 6.0, "c")],
            credits: Credits::default(),
            language: None,
            instrumental: false,
        };
        let capped = prepare(&l, PrepareOptions { extend_lines: Some(0.5), ..opts() });
        assert_eq!(capped.lyrics.lines[0].end, 2.5);
        assert_eq!(capped.lyrics.lines[1].end, 5.3);
        let full = prepare(&l, PrepareOptions { extend_lines: Some(f64::INFINITY), ..opts() });
        assert_eq!(full.lyrics.lines[0].end, 4.0);
    }

    #[test]
    fn interludes_wait_for_background_vocals() {
        let mut first = line(5.0, 7.0, "a");
        first.background.push(VocalGroup::single("(echo)".into(), 7.0, 11.0));
        let l = Lyrics {
            kind: SyncKind::Syllable,
            lines: vec![first, line(15.0, 16.0, "b"), line(16.5, 17.0, "c"), line(20.5, 21.0, "d")],
            credits: Credits::default(),
            language: None,
            instrumental: false,
        };
        let p = prepare(&l, opts());
        let gaps: Vec<(f64, f64)> = p.items.iter().filter(|i| matches!(i.kind, ItemKind::Interlude { .. })).map(|i| (i.start, i.end)).collect();
        assert_eq!(gaps, vec![(0.0, 5.0), (11.0, 15.0), (17.0, 20.5)]);
        let mut l = l;
        l.lines[0].background[0].end = 13.0;
        let p = prepare(&l, opts());
        assert!(!p.items.iter().any(|i| matches!(i.kind, ItemKind::Interlude { start, .. } if start > 10.0 && start < 15.0)));
        let p = prepare(&l, PrepareOptions { background_interludes: true, ..opts() });
        assert!(p.items.iter().any(|i| matches!(i.kind, ItemKind::Interlude { start, end } if start == 7.0 && end == 15.0)));
    }

    #[test]
    fn interlude_ends_when_opening_background_starts() {
        let mut first = line(6.0, 7.0, "lead");
        first.background.push(VocalGroup::single("(intro)".into(), 4.0, 5.5));
        let l = Lyrics {
            kind: SyncKind::Syllable,
            lines: vec![first],
            credits: Credits::default(),
            language: None,
            instrumental: false,
        };
        let p = prepare(&l, opts());
        assert_eq!(p.items.len(), 2);
        assert!((p.items[0].end - 4.0).abs() < 1e-9);
        assert!((p.items[1].start - 4.0).abs() < 1e-9);
        assert_eq!(p.scroll_target(4.5), 1);
    }

    #[test]
    fn groups_words() {
        let mut g = VocalGroup::single("al".into(), 0.0, 1.0);
        g.syllables[0].part_of_word = true;
        g.syllables.push(Syllable {
            text: "pha".into(),
            start: 1.0,
            end: 2.0,
            part_of_word: false,
            roman: None,
            roman_part_of_word: false,
        });
        let w = words(&g);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].letters, 5);
        join_group(&mut g);
        assert_eq!(g.syllables.len(), 1);
        assert_eq!(g.syllables[0].text, "alpha");
    }
}
