use std::ops::Range;

use super::{background, LyricLine, Lyrics, Syllable, SyncKind, VocalGroup};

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
    pub hold_background: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollStop {
    pub item: usize,
    pub at: f64,
    pub waited: bool,
}

#[derive(Debug, Clone)]
pub struct Prepared {
    pub lyrics: Lyrics,
    pub items: Vec<Item>,
    pub stops: Vec<ScrollStop>,
}

const EARLIEST_SWAP_SECS: f64 = 5.0;

fn without_early_strays(items: &[Item]) -> Vec<Item> {
    let mut latest = f64::NEG_INFINITY;
    items
        .iter()
        .map(|it| {
            let start = if latest - it.start > EARLIEST_SWAP_SECS { latest } else { it.start };
            latest = latest.max(start);
            Item { start, ..*it }
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct FocusEnd {
    hold: f64,
    sung: f64,
}

fn focus_ends(items: &[Item], lines: &[LyricLine], full: &[f64], primary: &[f64], hold_background: bool) -> Vec<FocusEnd> {
    let mut next_start = f64::MAX;
    let mut ends: Vec<FocusEnd> = Vec::with_capacity(items.len());
    for it in items.iter().rev() {
        let background_only = matches!(it.kind, ItemKind::Line(i) if lines[i].background_only);
        let hold = match it.kind {
            ItemKind::Interlude { end, .. } => end,
            ItemKind::Line(i) if hold_background => full[i],
            ItemKind::Line(i) => full[i].min(primary[i].max(next_start)),
        };
        let sung = match it.kind {
            ItemKind::Line(i) if !hold_background && !background_only => primary[i],
            _ => hold,
        };
        ends.push(FocusEnd { hold, sung });
        if !background_only {
            next_start = next_start.min(it.start);
        }
    }
    ends.reverse();
    ends
}

fn sung_within(items: &[Item], ends: &[FocusEnd], inner: usize, outer: usize) -> bool {
    let lines = matches!((items[inner].kind, items[outer].kind), (ItemKind::Line(_), ItemKind::Line(_)));
    let start = items[inner].start;
    lines && items[outer].start <= start && start < ends[outer].hold && ends[inner].sung <= ends[outer].hold
}

fn handover(items: &[Item], ends: &[FocusEnd], from: usize, to: usize) -> ScrollStop {
    let start = items[to].start;
    let end = ends[from].hold;
    let singing = |i: usize| start >= items[i].start && start < ends[i].hold;
    let waits = to == from + 1
        && singing(from)
        && !(0..from).any(singing)
        && items.get(to + 1).is_none_or(|next| end <= next.start);
    ScrollStop { item: to, at: if waits { end } else { start }, waited: waits }
}

fn scroll_stops(items: &[Item], ends: &[FocusEnd]) -> Vec<ScrollStop> {
    let mut stops: Vec<ScrollStop> = Vec::new();
    let mut held = false;
    for (i, it) in items.iter().enumerate() {
        let Some(from) = stops.last().map(|s| s.item) else {
            stops.push(ScrollStop { item: i, at: it.start, waited: false });
            continue;
        };
        held = !held && sung_within(items, ends, i, from);
        if !held {
            let stop = handover(items, ends, from, i);
            while stops.last().is_some_and(|s| s.at >= stop.at) {
                stops.pop();
            }
            stops.push(stop);
        }
    }
    stops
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
        return Prepared { lyrics, items, stops: Vec::new() };
    }
    let n = lyrics.lines.len();
    let full_ends: Vec<f64> = lyrics.lines.iter().map(|l| l.full_end()).collect();
    let primary_ends: Vec<f64> = lyrics.lines.iter().map(|l| l.primary_end()).collect();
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
    let followed = without_early_strays(&items);
    let ends = focus_ends(&followed, &lyrics.lines, &full_ends, &primary_ends, opts.hold_background);
    let stops = scroll_stops(&followed, &ends);
    Prepared { lyrics, items, stops }
}

impl Prepared {
    pub fn scroll_target(&self, t: f64) -> usize {
        self.stops.iter().rfind(|s| s.at <= t).map_or(0, |s| s.item)
    }

    pub fn next_stop(&self, t: f64) -> Option<f64> {
        self.stops.iter().map(|s| s.at).find(|at| *at > t)
    }

    pub fn scroll_landing(&self, t: f64, arrival: impl Fn(usize, usize) -> f64) -> usize {
        let mut item = 0;
        let mut next = 0;
        while let Some(stop) = self.stops.get(next)
            && stop.at <= t
        {
            let mut land = next;
            while let Some(after) = self.stops.get(land + 1)
                && stop.waited
                && after.at - stop.at < arrival(item, self.stops[land].item)
            {
                land += 1;
            }
            item = self.stops[land].item;
            next = land + 1;
        }
        item
    }

    pub fn silence_before(&self, item: usize) -> f64 {
        let Some(it) = self.items.get(item) else { return 0.5 };
        let sung_until = self.items[..item].iter().map(|p| p.end).fold(0.0, f64::max);
        (it.start - sung_until).max(0.0)
    }

    pub fn all_sung(&self, t: f64) -> bool {
        self.items.last().map(|it| t >= it.end).unwrap_or(true)
    }
}

#[cfg(test)]
pub mod jumble {
    use crate::lyrics::{Credits, LyricLine, Lyrics, SyncKind, VocalGroup};

    struct Dice(u64);

    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (z ^ (z >> 31)) as f64 / u64::MAX as f64
        }

        fn between(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.roll()
        }

        fn chance(&mut self, p: f64) -> bool {
            self.roll() < p
        }
    }

    pub fn jumbled(seed: u64) -> Lyrics {
        let mut dice = Dice(seed);
        let mut lines = Vec::new();
        let mut at = dice.between(0.0, 6.0);
        for _ in 0..24 {
            let length = if dice.chance(0.2) { dice.between(4.0, 15.0) } else { dice.between(0.05, 3.0) };
            let start = if dice.chance(0.1) { (at - dice.between(0.0, 3.0)).max(0.0) } else { at };
            let end = if dice.chance(0.05) { start } else { start + length };
            let mut line = LyricLine {
                start,
                end,
                opposite: false,
                lead: VocalGroup::single("lead".into(), start, end),
                background: Vec::new(),
                background_only: dice.chance(0.08),
            };
            if !line.background_only && dice.chance(0.25) {
                let from = (start + dice.between(-1.0, length)).max(0.0);
                let until = from + dice.between(0.2, 6.0);
                line.background.push(VocalGroup::single("(back)".into(), from, until));
                if dice.chance(0.5) {
                    line.lead.end = end.max(until);
                    line.end = line.lead.end;
                }
            }
            lines.push(line);
            at += match dice.roll() {
                r if r < 0.1 => 0.0,
                r if r < 0.5 => dice.between(0.0, length),
                r if r < 0.9 => length,
                _ => length + dice.between(3.0, 9.0),
            };
        }
        Lyrics {
            kind: SyncKind::Syllable,
            lines,
            credits: Credits::default(),
            language: None,
            instrumental: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::jumble::jumbled;
    use super::*;
    use crate::lyrics::Credits;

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
            hold_background: false,
        }
    }

    fn timed(times: &[(f64, f64)]) -> Lyrics {
        Lyrics {
            kind: SyncKind::Line,
            lines: times.iter().map(|&(start, end)| line(start, end, "a")).collect(),
            credits: Credits::default(),
            language: None,
            instrumental: false,
        }
    }

    fn scroll_moves(p: &Prepared) -> Vec<(f64, usize)> {
        let mut moves: Vec<(f64, usize)> = Vec::new();
        for step in 0..1000 {
            let t = step as f64 / 10.0;
            let target = p.scroll_target(t);
            if moves.last().is_none_or(|m| m.1 != target) {
                moves.push((t, target));
            }
        }
        moves
    }

    fn moves_of(times: &[(f64, f64)]) -> Vec<(f64, usize)> {
        scroll_moves(&prepare(&timed(times), PrepareOptions { interludes: false, ..opts() }))
    }

    #[test]
    fn scroll_holds_while_a_short_line_plays_inside_another() {
        assert_eq!(moves_of(&[(10.0, 20.0), (12.0, 14.0), (18.0, 22.0)]), vec![(0.0, 0), (18.0, 2)]);
        assert_eq!(moves_of(&[(10.0, 20.0), (12.0, 20.0), (18.0, 22.0)]), vec![(0.0, 0), (18.0, 2)]);
    }

    #[test]
    fn scroll_skips_a_held_line_that_is_over() {
        assert_eq!(moves_of(&[(10.0, 16.0), (12.0, 14.0), (18.0, 22.0)]), vec![(0.0, 0), (18.0, 2)]);
        assert_eq!(moves_of(&[(10.0, 16.0), (12.0, 14.0)]), vec![(0.0, 0)]);
    }

    #[test]
    fn the_next_stop_is_where_the_scroll_moves_next() {
        let l = timed(&[(10.0, 20.0), (12.0, 14.0), (18.0, 22.0)]);
        let p = prepare(&l, PrepareOptions { interludes: false, ..opts() });
        assert_eq!(p.next_stop(12.0), Some(18.0));
        assert_eq!(p.scroll_target(17.99), 0);
        assert_eq!(p.scroll_target(18.0), 2);
        assert_eq!(p.next_stop(18.0), None);
    }

    #[test]
    fn extending_a_held_line_does_not_release_it() {
        let l = timed(&[(10.0, 16.0), (12.0, 15.8), (18.0, 22.0)]);
        let p = prepare(&l, PrepareOptions { interludes: false, extend_lines: Some(1.0), ..opts() });
        assert_eq!(p.items[1].end, 16.8);
        assert_eq!(scroll_moves(&p), vec![(0.0, 0), (18.0, 2)]);
    }

    #[test]
    fn scroll_follows_once_a_second_line_starts_inside() {
        assert_eq!(
            moves_of(&[(10.0, 40.0), (12.0, 14.0), (16.0, 19.0), (21.0, 24.0), (26.0, 28.0), (45.0, 50.0)]),
            vec![(0.0, 0), (16.0, 2), (21.0, 3), (26.0, 4), (45.0, 5)]
        );
        assert_eq!(moves_of(&[(10.0, 40.0), (12.0, 18.0), (14.0, 16.0), (45.0, 50.0)]), vec![(0.0, 0), (14.0, 2), (45.0, 3)]);
    }

    #[test]
    fn scroll_waits_for_a_line_that_the_next_one_outlasts() {
        assert_eq!(moves_of(&[(10.0, 15.0), (13.0, 18.0), (19.0, 22.0)]), vec![(0.0, 0), (15.0, 1), (19.0, 2)]);
        assert_eq!(moves_of(&[(10.0, 15.0), (12.0, 18.0), (14.0, 22.0)]), vec![(0.0, 0), (12.0, 1), (14.0, 2)]);
    }

    #[test]
    fn scroll_goes_from_a_held_line_to_the_interlude() {
        let p = prepare(&timed(&[(0.0, 10.0), (4.0, 6.0), (20.0, 22.0)]), opts());
        assert!(matches!(p.items[2].kind, ItemKind::Interlude { start, end } if start == 10.0 && end == 20.0));
        assert_eq!(scroll_moves(&p), vec![(0.0, 0), (10.0, 2), (20.0, 3)]);
    }

    #[test]
    fn scroll_target_only_depends_on_the_time() {
        let p = prepare(&timed(&[(10.0, 20.0), (12.0, 14.0), (18.0, 22.0)]), PrepareOptions { interludes: false, ..opts() });
        assert_eq!([19.0, 13.0, 21.0, 5.0].map(|t| p.scroll_target(t)), [2, 0, 2, 0]);
    }

    #[test]
    fn silence_counts_every_earlier_line() {
        let p = prepare(&timed(&[(10.0, 20.0), (12.0, 14.0), (18.0, 22.0), (23.0, 24.0)]), PrepareOptions { interludes: false, ..opts() });
        assert_eq!([0, 2, 3].map(|i| p.silence_before(i)), [10.0, 0.0, 1.0]);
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
        prepare(&timed(times), opts())
    }

    fn landings(p: &Prepared, arrival: f64, times: &[f64]) -> Vec<usize> {
        times.iter().map(|t| p.scroll_landing(*t, |_, _| arrival)).collect()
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
                let item = p.scroll_landing(t, |_, _| arrival);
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
    fn a_line_sung_earlier_than_the_one_above_it_replaces_its_stop() {
        let p = prepare(&timed(&[(4.0, 6.0), (7.0, 7.4), (6.7, 13.0), (13.5, 15.0)]), PrepareOptions { interludes: false, ..opts() });
        assert!(p.stops.is_sorted_by(|a, b| a.at < b.at && a.item < b.item));
        for i in 0..160 {
            let t = i as f64 / 10.0;
            assert_eq!(p.scroll_landing(t, |_, _| 0.0), p.scroll_target(t));
        }
    }

    #[test]
    fn background_vocals_only_cause_a_skip_when_they_hold_the_scroll() {
        let l = synced(vec![echoed(0.0, 4.0, (4.0, 7.0)), line(5.0, 7.2, "b"), line(7.3, 9.0, "c")]);
        let at = |hold_background| {
            let p = prepare(&l, PrepareOptions { hold_background, ..opts() });
            landings(&p, 0.5, &[4.5, 5.0, 6.9, 7.0, 7.3])
        };
        assert_eq!(at(false), [0, 1, 1, 1, 2]);
        assert_eq!(at(true), [0, 0, 0, 2, 2]);
    }

    #[test]
    fn overlapping_primary_vocals_cause_a_skip_either_way() {
        let l = synced(vec![line(0.0, 4.0, "a"), echoed(2.0, 4.2, (4.2, 4.4)), line(4.4, 9.0, "c")]);
        for hold_background in [false, true] {
            let p = prepare(&l, PrepareOptions { hold_background, ..opts() });
            assert_eq!(landings(&p, 0.5, &[3.9, 4.0, 4.3, 4.4]), [0, 2, 2, 2]);
            assert_eq!(landings(&p, 0.3, &[3.9, 4.0, 4.3, 4.4]), [0, 1, 1, 2]);
        }
    }

    fn synced(lines: Vec<LyricLine>) -> Lyrics {
        Lyrics {
            kind: SyncKind::Syllable,
            lines,
            credits: Credits::default(),
            language: None,
            instrumental: false,
        }
    }

    fn echoed(start: f64, end: f64, echo: (f64, f64)) -> LyricLine {
        let mut l = line(start, end, "lead");
        l.background.push(VocalGroup::single("(echo)".into(), echo.0, echo.1));
        l.end = l.end.max(echo.1);
        l
    }

    fn background_only(start: f64, end: f64) -> LyricLine {
        let mut l = line(start, end, "(ooh)");
        l.background_only = true;
        l
    }

    fn targets(l: &Lyrics, hold_background: bool, times: &[f64]) -> Vec<usize> {
        let p = prepare(l, PrepareOptions { hold_background, ..opts() });
        times.iter().map(|t| p.scroll_target(*t)).collect()
    }

    fn held_moves(l: &Lyrics, hold_background: bool) -> Vec<(f64, usize)> {
        scroll_moves(&prepare(l, PrepareOptions { hold_background, ..opts() }))
    }

    #[test]
    fn a_line_listed_above_one_sung_earlier_does_not_pull_the_scroll_up() {
        let l = synced(vec![line(4.0, 6.6, "a"), line(6.98, 7.39, "Yeah"), line(6.68, 13.5, "b"), line(13.6, 15.0, "c")]);
        for hold in [false, true] {
            assert_eq!(targets(&l, hold, &[6.0, 6.7, 7.0, 7.3, 8.0, 14.0]), [1, 3, 3, 3, 3, 4]);
        }
    }

    #[test]
    fn a_line_timed_far_too_early_does_not_pull_the_scroll_down() {
        let l = synced(vec![line(0.0, 2.0, "a"), line(20.0, 22.0, "b"), line(22.0, 24.0, "c"), line(1.0, 23.0, "stray")]);
        let p = prepare(&l, PrepareOptions { interludes: false, ..opts() });
        assert_eq!([1.5, 10.0, 21.0].map(|t| p.scroll_target(t)), [0, 0, 1]);
    }

    #[test]
    fn seeking_back_moves_the_scroll_back() {
        let l = synced(vec![line(0.0, 2.0, "a"), line(2.0, 4.0, "b"), line(4.0, 6.0, "c")]);
        assert_eq!(targets(&l, false, &[5.0, 2.5, 0.5, 4.5]), [2, 1, 0, 2]);
    }

    #[test]
    fn playing_forward_never_moves_the_scroll_up() {
        for seed in 0..600 {
            for hold_background in [false, true] {
                let p = prepare(&jumbled(seed), PrepareOptions { background_interludes: seed % 3 == 0, hold_background, ..opts() });
                let length = p.items.iter().map(|it| it.end.max(it.start)).fold(0.0, f64::max) + 1.0;
                let mut last = 0;
                for i in 0..(length * 100.0) as usize {
                    let item = p.scroll_target(i as f64 * 0.01);
                    assert!(item >= last, "seed {seed}: {last} -> {item} at {}", i as f64 * 0.01);
                    last = item;
                }
                assert!(last + 2 >= p.items.len(), "seed {seed} stopped at {last} of {}", p.items.len());
            }
        }
    }

    #[test]
    fn playing_forward_never_moves_the_landing_up() {
        for seed in 0..150 {
            for hold_background in [false, true] {
                let p = prepare(&jumbled(seed), PrepareOptions { background_interludes: seed % 3 == 0, hold_background, ..opts() });
                let length = p.items.iter().map(|it| it.end.max(it.start)).fold(0.0, f64::max) + 1.0;
                for arrival in [0.05, 0.4, 1.0, 4.0] {
                    let mut last = 0;
                    for i in 0..(length * 50.0) as usize {
                        let t = i as f64 * 0.02;
                        let item = p.scroll_landing(t, |_, _| arrival);
                        assert!(item >= last, "seed {seed}, {arrival}: {last} -> {item} at {t}");
                        assert!(item >= p.scroll_target(t), "seed {seed}, {arrival}: behind at {t}");
                        last = item;
                    }
                    assert!(last + 2 >= p.items.len(), "seed {seed}, {arrival}: stopped at {last} of {}", p.items.len());
                }
            }
        }
    }

    #[test]
    fn background_vocals_hold_the_scroll_only_when_asked() {
        let l = synced(vec![echoed(0.0, 4.0, (4.0, 7.0)), line(5.0, 8.0, "b"), line(8.0, 9.0, "c")]);
        let times = [3.0, 4.5, 5.0, 6.9, 7.5, 8.5];
        assert_eq!(targets(&l, false, &times), [0, 0, 1, 1, 1, 2]);
        assert_eq!(targets(&l, true, &times), [0, 0, 0, 0, 1, 2]);
        assert_eq!(prepare(&l, opts()).items[0].end, 7.0);
    }

    fn covered(start: f64, end: f64, echo: (f64, f64)) -> LyricLine {
        let mut l = echoed(start, end, echo);
        l.lead.end = l.end;
        l
    }

    #[test]
    fn held_background_words_do_not_hold_the_scroll_when_the_lead_end_covers_them() {
        let l = synced(vec![
            covered(31.0, 33.55, (31.9, 35.35)),
            line(33.55, 35.15, "b"),
            covered(35.1, 37.35, (35.8, 39.2)),
            line(37.35, 39.15, "d"),
            covered(38.9, 40.85, (39.75, 43.2)),
            line(40.85, 43.1, "f"),
        ]);
        let p = prepare(&l, PrepareOptions { interludes: false, ..opts() });
        let stops: Vec<(usize, f64)> = p.stops.iter().map(|s| (s.item, s.at)).collect();
        assert_eq!(stops, [(0, 31.0), (1, 33.55), (2, 35.15), (3, 37.35), (4, 39.15), (5, 40.85)]);
        let held = prepare(&l, PrepareOptions { interludes: false, hold_background: true, ..opts() });
        let stops: Vec<(usize, f64)> = held.stops.iter().map(|s| (s.item, s.at)).collect();
        assert_eq!(stops, [(0, 31.0), (2, 35.1), (4, 38.9)]);
    }

    #[test]
    fn a_line_whose_background_opens_it_waits_for_the_line_before() {
        let mut opened = covered(45.35, 46.95, (45.15, 48.45));
        (opened.start, opened.lead.start) = (45.15, 45.15);
        let l = synced(vec![covered(43.0, 45.35, (43.7, 47.1)), opened, covered(46.75, 49.3, (47.6, 51.1)), line(49.3, 50.9, "d")]);
        let p = prepare(&l, PrepareOptions { interludes: false, ..opts() });
        let stops: Vec<(usize, f64)> = p.stops.iter().map(|s| (s.item, s.at)).collect();
        assert_eq!(stops, [(0, 43.0), (1, 45.35), (2, 46.95), (3, 49.3)]);
    }

    #[test]
    fn background_vocals_never_change_which_lines_get_the_scroll() {
        for seed in 0..600 {
            let mut l = jumbled(seed);
            for line in &mut l.lines {
                line.background_only = false;
            }
            let p = prepare(&l, PrepareOptions { interludes: false, ..opts() });
            let items = without_early_strays(&p.items);
            let sung: Vec<f64> = p.lyrics.lines.iter().map(|l| l.lead.syllables[0].end.max(l.start)).collect();
            let without_background = scroll_stops(&items, &focus_ends(&items, &p.lyrics.lines, &sung, &sung, true));
            assert_eq!(p.stops, without_background, "seed {seed}");
        }
    }

    #[test]
    fn primary_vocals_still_hold_the_scroll() {
        let l = synced(vec![echoed(0.0, 6.0, (5.0, 9.0)), line(5.0, 8.0, "b"), line(8.0, 9.0, "c")]);
        assert_eq!(targets(&l, false, &[5.5, 6.0, 7.0, 8.5]), [0, 1, 1, 2]);
    }

    #[test]
    fn finished_lines_do_not_give_the_scroll_back_to_background_vocals() {
        let l = synced(vec![echoed(0.0, 4.0, (4.0, 9.0)), line(5.0, 6.0, "b"), line(8.5, 10.0, "c")]);
        assert_eq!(targets(&l, false, &[4.5, 5.5, 7.0, 8.7]), [0, 1, 1, 2]);
        assert_eq!(held_moves(&l, true), vec![(0.0, 0), (8.5, 2)]);
    }

    #[test]
    fn background_vocals_do_not_make_a_short_line_outlast_another() {
        let l = synced(vec![line(0.0, 10.0, "a"), echoed(4.0, 6.0, (6.0, 12.0)), line(13.0, 14.0, "c")]);
        assert_eq!(held_moves(&l, false), vec![(0.0, 0), (13.0, 2)]);
        assert_eq!(held_moves(&l, true), vec![(0.0, 0), (10.0, 1), (13.0, 2)]);
    }

    #[test]
    fn background_only_lines_release_the_scroll_to_primary_lines() {
        let l = synced(vec![line(0.0, 4.0, "a"), background_only(4.0, 8.0), line(6.0, 9.0, "b")]);
        assert_eq!(targets(&l, false, &[3.0, 5.0, 6.0, 8.5]), [0, 1, 2, 2]);
        assert_eq!(targets(&l, true, &[3.0, 5.0, 6.0, 8.5]), [0, 1, 1, 2]);
    }

    #[test]
    fn background_only_lines_do_not_take_the_scroll_from_background_vocals() {
        let l = synced(vec![echoed(0.0, 4.0, (4.0, 7.0)), background_only(5.0, 8.0), line(7.5, 9.0, "b")]);
        assert_eq!(targets(&l, false, &[4.5, 6.0, 7.2, 7.6]), [0, 0, 1, 2]);
        let inside = synced(vec![echoed(0.0, 4.0, (4.0, 10.0)), background_only(5.0, 8.0), line(12.0, 13.0, "b")]);
        assert_eq!(held_moves(&inside, false), vec![(0.0, 0), (12.0, 2)]);
    }

    #[test]
    fn background_only_lines_get_the_scroll_when_nothing_else_is_sung() {
        let l = synced(vec![line(0.0, 10.0, "a"), background_only(4.0, 12.0), line(13.0, 14.0, "b")]);
        assert_eq!(held_moves(&l, false), vec![(0.0, 0), (10.0, 1), (13.0, 2)]);
    }

    #[test]
    fn interludes_over_background_vocals_take_the_scroll() {
        let mut l = synced(vec![echoed(0.0, 4.0, (4.0, 6.5)), line(8.0, 9.0, "b")]);
        l.lines[0].end = 4.0;
        let over = |hold_background| prepare(&l, PrepareOptions { background_interludes: true, hold_background, ..opts() });
        assert!(matches!(over(false).items[1].kind, ItemKind::Interlude { .. }));
        assert_eq!(scroll_moves(&over(false)), vec![(0.0, 0), (4.0, 1), (8.0, 2)]);
        assert_eq!(scroll_moves(&over(true)), vec![(0.0, 0), (6.5, 1), (8.0, 2)]);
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
