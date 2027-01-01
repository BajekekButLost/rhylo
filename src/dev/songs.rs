use image::{Rgba, RgbaImage};

use crate::lyrics::{Credits, LyricLine, Lyrics, Syllable, SyncKind, VocalGroup};
use crate::player::{MediaKind, TrackMeta};

const COVER_SCHEME: &str = "rhylo-test:cover/";
const COVER_SIDE: u32 = 512;
const WORD: f64 = 0.34;
const LEAD_IN: f64 = 1.0;

const VERSE: [&str; 12] = [
    "This is the first line of the test song",
    "Ev-ery word lights up when its time comes",
    "A short one",
    "Then a some-what long-er line to see how the page moves on",
    "Two halves of a word stay to-geth-er",
    "Here the sing-er takes a breath",
    "And the next line fol-lows right af-ter",
    "Count-ing one two three four five six seven",
    "Near-ly at the end of the verse",
    "One more line for good meas-ure",
    "The last line but one",
    "And that was the whole test song",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    Missing,
    Broken,
    Colourful,
    Light,
    Dark,
    Sunset,
    Ocean,
}

impl Cover {
    const DRAWN: [(Cover, &'static str); 5] = [
        (Cover::Colourful, "colourful"),
        (Cover::Light, "light"),
        (Cover::Dark, "dark"),
        (Cover::Sunset, "sunset"),
        (Cover::Ocean, "ocean"),
    ];

    pub fn url(self) -> Option<String> {
        match self {
            Cover::Missing => None,
            Cover::Broken => Some(format!("{COVER_SCHEME}broken")),
            drawn => Self::DRAWN.iter().find(|(c, _)| *c == drawn).map(|(_, name)| format!("{COVER_SCHEME}{name}")),
        }
    }

    fn colour(self, x: f32, y: f32) -> [f32; 3] {
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0));
        let ring = ((x - 0.5).hypot(y - 0.5) * 9.0).sin() * 0.5 + 0.5;
        match self {
            Cover::Colourful => {
                let stripes = [[0.93, 0.26, 0.36], [0.98, 0.74, 0.2], [0.2, 0.72, 0.5], [0.2, 0.46, 0.94], [0.62, 0.3, 0.86]];
                stripes[(((x + y * 0.4) * 5.0) as usize) % stripes.len()]
            }
            Cover::Light => mix([0.97, 0.96, 0.93], [0.86, 0.88, 0.9], ring),
            Cover::Dark => mix([0.03, 0.03, 0.04], [0.1, 0.1, 0.13], ring),
            Cover::Ocean => mix([0.04, 0.2, 0.36], [0.2, 0.74, 0.78], y * 0.7 + ring * 0.3),
            _ => mix([0.99, 0.66, 0.3], [0.5, 0.13, 0.42], y * 0.8 + ring * 0.2),
        }
    }
}

pub fn cover(url: &str) -> Option<Result<Vec<u8>, &'static str>> {
    let name = url.strip_prefix(COVER_SCHEME)?;
    let Some((kind, _)) = Cover::DRAWN.iter().find(|(_, n)| *n == name) else {
        return Some(Err("the test cover is broken on purpose"));
    };
    let side = COVER_SIDE as f32;
    let img = RgbaImage::from_fn(COVER_SIDE, COVER_SIDE, |x, y| {
        let [r, g, b] = kind.colour(x as f32 / side, y as f32 / side).map(|c| (c * 255.0).round() as u8);
        Rgba([r, g, b, 255])
    });
    let mut png = Vec::new();
    let encoded = image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    Some(encoded.map(|()| png).map_err(|_| "the test cover could not be drawn"))
}

#[derive(Debug, Clone)]
pub struct Song {
    pub track: TrackMeta,
    pub lyrics: Option<Lyrics>,
}

impl Song {
    pub fn new(title: &str, cover: Cover, lyrics: Option<Lyrics>) -> Self {
        let end = lyrics.iter().flat_map(|l| &l.lines).map(LyricLine::full_end).fold(0.0, f64::max);
        Self {
            track: TrackMeta {
                title: title.into(),
                artists: vec!["Test Artist".into()],
                album: Some(format!("{title} (Test Album)")),
                album_artists: vec!["Test Artist".into()],
                length: Some(if end > 0.0 { (end + 6.0).ceil() } else { 180.0 }),
                track_id: Some(format!("rhylo-test:{title}")),
                art_url: cover.url(),
                ..Default::default()
            },
            lyrics,
        }
    }

    pub fn of_kind(title: &str, kind: MediaKind) -> Self {
        let mut song = Self::new(title, Cover::Dark, None);
        song.track.kind = Some(kind);
        song
    }

    pub fn by(mut self, artists: &[&str]) -> Self {
        self.track.artists = artists.iter().map(|a| a.to_string()).collect();
        self
    }
}

fn word(text: &str, start: f64, each: f64) -> Vec<Syllable> {
    let parts: Vec<&str> = text.split('-').filter(|p| !p.is_empty()).collect();
    let step = each / parts.len().max(1) as f64;
    let last = parts.len().saturating_sub(1);
    parts
        .iter()
        .enumerate()
        .map(|(i, part)| Syllable {
            text: part.to_string(),
            start: start + step * i as f64,
            end: start + step * (i + 1) as f64,
            part_of_word: i < last,
            roman: None,
            roman_part_of_word: false,
        })
        .collect()
}

pub fn sung(text: &str, start: f64, length: f64) -> VocalGroup {
    let words: Vec<&str> = text.split_whitespace().collect();
    let each = length / words.len().max(1) as f64;
    VocalGroup {
        start,
        end: start + length,
        syllables: words.iter().enumerate().flat_map(|(i, w)| word(w, start + each * i as f64, each)).collect(),
        ..Default::default()
    }
}

pub fn line(lead: VocalGroup) -> LyricLine {
    LyricLine {
        start: lead.start,
        end: lead.end,
        opposite: false,
        lead,
        background: Vec::new(),
        background_only: false,
    }
}

pub fn sheet(kind: SyncKind, mut lines: Vec<LyricLine>) -> Lyrics {
    let timed = kind != SyncKind::Static;
    for l in &mut lines {
        if !timed {
            (l.start, l.end) = (0.0, 0.0);
        }
        if kind != SyncKind::Syllable {
            for g in std::iter::once(&mut l.lead).chain(l.background.iter_mut()) {
                let (start, end) = if timed { (g.start, g.end) } else { (0.0, 0.0) };
                *g = VocalGroup::single(g.text(), start, end);
            }
        }
        l.normalize(timed);
    }
    Lyrics {
        kind,
        lines,
        credits: Credits::default(),
        language: None,
        instrumental: false,
    }
}

fn length_of(text: &str) -> f64 {
    text.split_whitespace().count() as f64 * WORD + 0.5
}

fn in_order(texts: &[&str], gap: f64) -> Vec<LyricLine> {
    let mut at = LEAD_IN;
    texts
        .iter()
        .map(|text| {
            let length = length_of(text);
            let l = line(sung(text, at, length));
            at += length + gap;
            l
        })
        .collect()
}

fn spread(texts: &[&str], starts: &[(f64, f64)]) -> Vec<LyricLine> {
    texts.iter().zip(starts).map(|(text, (start, length))| line(sung(text, *start, *length))).collect()
}

pub fn plain(kind: SyncKind) -> Lyrics {
    sheet(kind, in_order(&VERSE, 0.3))
}

pub fn instrumental() -> Lyrics {
    Lyrics {
        instrumental: true,
        ..sheet(SyncKind::Static, Vec::new())
    }
}

pub fn overlapping() -> Lyrics {
    let mut lines = in_order(&VERSE, 0.0);
    for l in lines.iter_mut().skip(1).step_by(2) {
        *l = line(sung(&l.lead.text(), l.start - 1.3, l.end - l.start + 1.3));
    }
    sheet(SyncKind::Syllable, lines)
}

pub fn nested() -> Lyrics {
    let texts = [
        "An ordinary line to start with",
        "This long line keeps going while another one comes and goes",
        "(Short one inside)",
        "Back to one line at a time",
        "Another long line that is held for quite a while to the end",
        "(First)",
        "(Second)",
        "And on with the song",
    ];
    let starts = [(1.0, 3.0), (4.5, 7.0), (6.5, 1.2), (12.0, 3.0), (15.5, 8.0), (17.0, 1.0), (19.5, 1.0), (24.0, 3.0)];
    sheet(SyncKind::Syllable, spread(&texts, &starts))
}

pub fn background() -> Lyrics {
    let mut lines = in_order(&VERSE, 1.2);
    for (i, l) in lines.iter_mut().enumerate().filter(|(i, _)| i % 2 == 0) {
        let late = if i % 4 == 0 { 0.6 } else { 2.2 };
        l.background.push(sung("ooh back-ground vo-cals", l.start + late, 2.4));
    }
    sheet(SyncKind::Syllable, lines)
}

pub fn background_over_next() -> Lyrics {
    let mut lines = in_order(&VERSE, 0.3);
    for l in lines.iter_mut().step_by(2) {
        l.background.push(sung("ooh back-ground vo-cals", l.end - 0.5, 2.6));
    }
    sheet(SyncKind::Syllable, lines)
}

pub fn passed_by() -> Lyrics {
    let texts = [
        "A long line that is still sung when the next one starts",
        "(Too short)",
        "So the scroll goes straight to this line",
        "And once more a long line that runs into the next one",
        "(Too short again)",
        "And the scroll passes that one too",
        "The end",
    ];
    let starts = [(1.0, 6.0), (6.4, 0.65), (7.08, 3.0), (10.5, 6.0), (15.9, 0.65), (16.58, 3.0), (20.0, 2.5)];
    sheet(SyncKind::Syllable, spread(&texts, &starts))
}

pub fn out_of_order() -> Lyrics {
    let texts = [
        "This is the first line",
        "This is the second line",
        "This one starts after the line below",
        "This one starts a second earlier",
        "Here the order is right again",
        "This long one started six seconds ago and is still being sung",
        "And on with the song",
        "This is the last line",
    ];
    let starts = [(1.0, 2.5), (4.0, 2.5), (8.0, 3.0), (7.0, 2.5), (11.5, 2.5), (5.5, 9.5), (15.2, 2.5), (18.0, 2.5)];
    sheet(SyncKind::Syllable, spread(&texts, &starts))
}

pub fn interludes() -> Lyrics {
    let starts = [(6.0, 2.5), (9.0, 2.5), (19.0, 2.5), (22.0, 3.0), (29.5, 2.5), (50.0, 2.5)];
    sheet(SyncKind::Syllable, spread(&VERSE, &starts))
}

pub fn duet() -> Lyrics {
    let mut lines = in_order(&VERSE, 0.3);
    for (i, l) in lines.iter_mut().enumerate() {
        l.opposite = i % 4 > 1;
    }
    sheet(SyncKind::Syllable, lines)
}

pub fn right_to_left() -> Lyrics {
    let texts = [
        "هذا سطر تجريبي من اليمين إلى اليسار",
        "كل كلمة تضيء في وقتها",
        "זו שורת בדיקה מימין לשמאל",
        "כל מילה נדלקת בזמן שלה",
        "سطر قصير",
        "سطر مع English في الوسط و 123 أرقام",
        "שורה אחרונה",
    ];
    sheet(SyncKind::Syllable, in_order(&texts, 0.4))
}

pub fn japanese() -> Lyrics {
    let texts = [
        [("これは", "kore wa"), ("テスト", "tesuto"), ("の歌", "no uta"), ("です", "desu")],
        [("一つ", "hitotsu"), ("一つの", "hitotsu no"), ("言葉が", "kotoba ga"), ("光る", "hikaru")],
        [("次の", "tsugi no"), ("行へ", "gyou e"), ("進み", "susumi"), ("ます", "masu")],
        [("最後の", "saigo no"), ("行は", "gyou wa"), ("ここに", "koko ni"), ("ある", "aru")],
    ];
    let lines = texts
        .iter()
        .enumerate()
        .map(|(i, words)| {
            let start = LEAD_IN + i as f64 * 3.6;
            let text: Vec<&str> = words.iter().map(|w| w.0).collect();
            let mut group = sung(&text.join(" "), start, 3.2);
            let last = words.len() - 1;
            for (j, (s, (_, roman))) in group.syllables.iter_mut().zip(words).enumerate() {
                s.part_of_word = j < last;
                s.roman = Some(roman.to_string());
            }
            line(group)
        })
        .collect();
    sheet(SyncKind::Syllable, lines)
}

pub fn translated() -> Lyrics {
    let texts = [
        ("Esta es la primera línea de prueba", "This is the first test line"),
        ("Cada palabra brilla a su tiempo", "Every word shines in its time"),
        ("Una línea corta", "A short line"),
        ("Y la traducción va debajo", "And the translation goes below"),
        ("Hasta la última línea", "Until the last line"),
    ];
    let originals: Vec<&str> = texts.iter().map(|t| t.0).collect();
    let mut lines = in_order(&originals, 0.4);
    for (l, (_, english)) in lines.iter_mut().zip(&texts) {
        l.lead.translation = Some(english.to_string());
    }
    sheet(SyncKind::Syllable, lines)
}

pub fn long_lines() -> Lyrics {
    let long = VERSE.join(" ");
    let endless = "Pneumonoultramicroscopicsilicovolcanoconiosis".repeat(2);
    let texts = ["A normal line first", long.as_str(), "A normal line between", endless.as_str(), "And a normal line last"];
    let starts = [(1.0, 2.0), (3.5, 16.0), (20.0, 2.0), (22.5, 5.0), (28.0, 2.5)];
    sheet(SyncKind::Syllable, spread(&texts, &starts))
}

pub fn fast() -> Lyrics {
    let lines = (0..80).map(|i| line(sung(VERSE[i % VERSE.len()], LEAD_IN + i as f64 * 0.45, 0.42))).collect();
    sheet(SyncKind::Syllable, lines)
}

pub fn many() -> Lyrics {
    let lines = (0..500)
        .map(|i| {
            let text = format!("{} {}", i + 1, VERSE[i % VERSE.len()]);
            line(sung(&text, LEAD_IN + i as f64 * 2.4, 2.2))
        })
        .collect();
    sheet(SyncKind::Syllable, lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::process::{ItemKind, PrepareOptions, prepare};
    use crate::render::scroll::{ScrollMode, ScrollMotion};

    const OPTIONS: PrepareOptions = PrepareOptions {
        interludes: true,
        interlude_threshold: 3.0,
        extend_lines: None,
        join_split_words: false,
        fix_background: false,
        background_interludes: false,
        hold_background: false,
    };

    #[test]
    fn every_sheet_has_sane_times() {
        let sheets = [
            plain(SyncKind::Syllable),
            plain(SyncKind::Line),
            overlapping(),
            nested(),
            background(),
            background_over_next(),
            passed_by(),
            out_of_order(),
            interludes(),
            duet(),
            right_to_left(),
            japanese(),
            translated(),
            long_lines(),
            fast(),
            many(),
        ];
        for sheet in sheets {
            assert!(!sheet.lines.is_empty());
            for l in &sheet.lines {
                assert!(l.start >= 0.0 && l.end > l.start && !l.lead.syllables.is_empty());
                assert!(l.lead.syllables.iter().all(|s| s.end > s.start));
            }
            assert!(!prepare(&sheet, OPTIONS).items.is_empty());
        }
    }

    #[test]
    fn sheets_show_what_their_name_says() {
        let overlaps = |l: &Lyrics| l.lines.windows(2).filter(|w| w[1].start < w[0].end).count();
        assert_eq!(overlaps(&plain(SyncKind::Syllable)), 0);
        assert!(overlaps(&overlapping()) >= 5);
        assert!(nested().lines.windows(2).any(|w| w[1].start > w[0].start && w[1].end < w[0].end));
        assert!(background().lines.iter().any(|l| !l.background.is_empty()));
        assert!(prepare(&interludes(), OPTIONS).items.iter().filter(|i| matches!(i.kind, ItemKind::Interlude { .. })).count() >= 3);
        assert!(duet().lines.iter().any(|l| l.opposite));
        assert!(japanese().has_romanization() && translated().has_translation());
        assert!(right_to_left().lines.iter().all(|l| crate::lyrics::process::is_rtl(&l.lead.text())));
        assert_eq!(plain(SyncKind::Line).lines[1].lead.text(), "Every word lights up when its time comes");
    }

    #[test]
    fn scroll_sheets_reach_the_case_they_are_for() {
        let inside = prepare(&nested(), OPTIONS);
        assert!(inside.stops.iter().all(|s| s.item != 2), "the short line gets no stop of its own");

        let free = prepare(&background_over_next(), OPTIONS);
        let held = prepare(&background_over_next(), PrepareOptions { hold_background: true, ..OPTIONS });
        let (early, late) = (free.stops[1], held.stops[1]);
        assert_eq!((early.item, late.item), (1, 1));
        assert!(early.at < late.at && !early.waited, "{early:?} {late:?}");

        let passing = prepare(&passed_by(), OPTIONS);
        for (staggered, smooth) in [(false, false), (true, false), (false, true), (true, true)] {
            let motion = ScrollMotion { mode: ScrollMode::chosen(staggered, smooth), speed: 1.0 };
            let arrival = |_, to| motion.arrival_share() * motion.duration(120.0, passing.silence_before(to));
            let at = |t: f64| (passing.scroll_target(t), passing.scroll_landing(t, arrival));
            assert_eq!((at(7.02), at(16.52)), ((1, 2), (4, 5)), "{motion:?}");
        }

        let prepared = prepare(&out_of_order(), OPTIONS);
        assert_eq!(prepared.items.len(), out_of_order().lines.len());
        assert_eq!(prepared.items.windows(2).filter(|w| w[1].start < w[0].start).count(), 2);
        let seen: Vec<usize> = (0..250).map(|i| prepared.scroll_landing(i as f64 * 0.1, |_, _| 0.4)).collect();
        assert!(seen.is_sorted(), "{seen:?}");
    }

    #[test]
    fn covers_are_drawn_or_fail_on_purpose() {
        for (kind, _) in Cover::DRAWN {
            let png = cover(&kind.url().unwrap()).unwrap().unwrap();
            assert_eq!(image::load_from_memory(&png).unwrap().width(), COVER_SIDE);
        }
        assert!(cover(&Cover::Broken.url().unwrap()).unwrap().is_err());
        assert!(cover("https://example.com/a.png").is_none() && Cover::Missing.url().is_none());
    }
}
