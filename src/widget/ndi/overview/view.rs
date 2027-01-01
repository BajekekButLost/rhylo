use std::time::{Duration, Instant};

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

use super::look::{Look, Mood};
use super::{Pace, Rendering, Snapshot, Song, Stream, System};
use crate::ui::draw::{fmt_time, truncate};

const MARGIN: u16 = 2;
const LABEL: usize = 11;
const SYSTEM_LABEL: usize = 8;
const PAIR_WIDTH: u16 = 70;
const ROW_WIDTH: u16 = 124;
const STATS_HEIGHT: u16 = 7;
const SYSTEM_HEIGHT: u16 = 4;
const TOP_LEAST: u16 = 5;

type Value = Vec<(String, Style)>;

fn bold(style: Style) -> Style {
    style.add_modifier(Modifier::BOLD)
}

pub(super) fn uptime(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 86_400 {
        format!("{}d {:02}:{:02}:{:02}", s / 86_400, s / 3600 % 24, s / 60 % 60, s % 60)
    } else {
        fmt_time(s as f64)
    }
}

pub(super) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

pub(super) fn millis(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

pub(super) fn bytes(n: u64) -> String {
    let mb = n as f64 / 1_048_576.0;
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

fn percent(v: f32) -> String {
    if v < 9.95 && v.fract() != 0.0 { format!("{v:.1}%") } else { format!("{v:.0}%") }
}

pub(super) fn speed(r: &Rendering) -> (String, Mood) {
    match r.pace {
        Pace::Idle if r.fps < 0.05 => ("idle, nothing moves".into(), Mood::Good),
        Pace::Idle => (format!("{:.1} fps, idle", r.fps), Mood::Good),
        Pace::Still => (format!("{:.1} fps, nothing moves", r.fps), Mood::Good),
        Pace::Moving => {
            let mood = if r.fps >= r.target_fps * 0.92 {
                Mood::Good
            } else if r.fps >= r.target_fps * 0.5 {
                Mood::Warn
            } else {
                Mood::Bad
            };
            (format!("{:.1} of {:.0} fps", r.fps, r.target_fps), mood)
        }
    }
}

pub(super) fn missed(r: &Rendering) -> String {
    format!("{} late, {} dropped", grouped(r.late), grouped(r.dropped))
}

pub(super) fn tally(s: &Stream) -> &'static str {
    match (s.program, s.preview) {
        (true, true) => "on program and preview",
        (true, false) => "on program",
        (false, true) => "on preview",
        (false, false) => "off",
    }
}

fn receivers(s: &Stream) -> String {
    if s.addresses.is_empty() {
        s.receivers.to_string()
    } else {
        format!("{} · {}", s.receivers, s.addresses.join(", "))
    }
}

pub(super) fn usage(own: Option<f32>, all: Option<f32>) -> String {
    match (own, all) {
        (Some(own), Some(all)) => format!("Rhylo {}, all {}", percent(own), percent(all)),
        (Some(own), None) => format!("Rhylo {}", percent(own)),
        (None, Some(all)) => format!("all {}", percent(all)),
        (None, None) => "not reported".into(),
    }
}

fn memory(s: &System) -> String {
    let gb = |n: u64| n as f64 / 1_073_741_824.0;
    let all = s.memory_all.map(|(used, total)| format!("all {:.1}/{:.0} GB", gb(used), gb(total)));
    let parts: Vec<String> = s.memory.map(|m| format!("Rhylo {}", bytes(m))).into_iter().chain(all).collect();
    if parts.is_empty() { "not reported".into() } else { parts.join(", ") }
}

fn rendering_rows(r: &Rendering, look: &Look) -> Vec<(&'static str, Value)> {
    let plain = look.ink(0.9);
    let (speed, mood) = speed(r);
    let frame = match r.frame {
        Some(average) => format!("{}, max {}", millis(average), millis(r.worst)),
        None => "none yet".into(),
    };
    let missed_style = if r.late + r.dropped > 0 { look.mood(Mood::Warn) } else { plain };
    vec![
        ("Speed", vec![(speed, look.mood(mood))]),
        ("Frame", vec![(frame, plain)]),
        ("Missed", vec![(missed(r), missed_style)]),
        ("Size", vec![(format!("{}×{}", r.size.0, r.size.1), plain)]),
        ("GPU", vec![(r.adapter.clone(), plain)]),
    ]
}

fn stream_rows(s: &Stream, look: &Look) -> Vec<(&'static str, Value)> {
    let plain = look.ink(0.9);
    let lit = |on: bool| if on { look.mood(Mood::Good) } else { plain };
    vec![
        ("Receivers", vec![(receivers(s), lit(s.receivers > 0))]),
        ("Tally", vec![(tally(s).into(), lit(s.program || s.preview))]),
        ("Runtime", vec![(s.runtime.clone(), plain)]),
        ("Format", vec![(s.format.into(), plain)]),
        ("Sent", vec![(format!("{} frames", grouped(s.sent)), plain)]),
    ]
}

fn system_rows(s: &System, look: &Look) -> Vec<(&'static str, Value)> {
    let plain = look.ink(0.9);
    vec![
        ("CPU", vec![(usage(s.cpu, s.cpu_all), plain)]),
        ("GPU", vec![(usage(s.gpu, s.gpu_all), plain)]),
        ("Memory", vec![(memory(s), plain)]),
    ]
}

fn write_rows(f: &mut Frame, look: &Look, area: Rect, column: usize, rows: Vec<(&'static str, Value)>) {
    let room = (area.width as usize).saturating_sub(column);
    let lines: Vec<Line> = rows
        .into_iter()
        .map(|(label, value)| {
            let mut spans = vec![Span::styled(format!("{label:<column$}"), look.ink(0.5))];
            spans.extend(value.into_iter().map(|(text, style)| Span::styled(truncate(&text, room), style)));
            Line::from(spans)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), area);
}

fn boxed(f: &mut Frame, look: &Look, area: Rect, title: &str) -> Rect {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(look.ink(0.3))
        .title(Span::styled(format!(" {title} "), bold(look.accent())));
    let inner = block.inner(area);
    f.render_widget(block, area);
    Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Boxes {
    Row,
    Pair,
    Stack,
    None,
}

impl Boxes {
    fn fitting(width: u16, height: u16) -> Self {
        let wanted = if width >= ROW_WIDTH {
            Boxes::Row
        } else if width >= PAIR_WIDTH {
            Boxes::Pair
        } else if width >= 36 {
            Boxes::Stack
        } else {
            Boxes::None
        };
        if height > wanted.height() + TOP_LEAST { wanted } else { Boxes::None }
    }

    fn height(self) -> u16 {
        match self {
            Boxes::Row => STATS_HEIGHT,
            Boxes::Pair => STATS_HEIGHT + SYSTEM_HEIGHT,
            Boxes::Stack => STATS_HEIGHT * 2 + SYSTEM_HEIGHT + 1,
            Boxes::None => 0,
        }
    }
}

fn draw_boxes(f: &mut Frame, s: &Snapshot, look: &Look, area: Rect, boxes: Boxes) {
    let (rendering, stream, system) = match boxes {
        Boxes::None => return,
        Boxes::Row => {
            let [a, b, c] = Layout::horizontal([Constraint::Ratio(1, 3); 3]).areas(area);
            (a, b, c)
        }
        Boxes::Pair => {
            let [top, bottom] = Layout::vertical([Constraint::Length(STATS_HEIGHT), Constraint::Length(SYSTEM_HEIGHT)]).areas(area);
            let [a, b] = Layout::horizontal([Constraint::Ratio(1, 2); 2]).areas(top);
            (a, b, bottom)
        }
        Boxes::Stack => {
            let [a, b, c] = Layout::vertical([Constraint::Length(STATS_HEIGHT), Constraint::Length(STATS_HEIGHT), Constraint::Length(SYSTEM_HEIGHT + 1)]).areas(area);
            (a, b, c)
        }
    };
    let inner = boxed(f, look, rendering, "Rendering");
    write_rows(f, look, inner, LABEL, rendering_rows(&s.rendering, look));
    let inner = boxed(f, look, stream, "NDI");
    write_rows(f, look, inner, LABEL, stream_rows(&s.stream, look));
    let inner = boxed(f, look, system, "System");
    let mut rows = system_rows(&s.system, look);
    if boxes == Boxes::Pair {
        let [left, right] = Layout::horizontal([Constraint::Ratio(1, 2); 2]).areas(inner);
        let memory = rows.split_off(2);
        write_rows(f, look, left, SYSTEM_LABEL, rows);
        write_rows(f, look, right, SYSTEM_LABEL, memory);
    } else {
        write_rows(f, look, inner, LABEL, rows);
    }
}

fn header(s: &Snapshot, look: &Look, width: usize, elapsed: Duration) -> Line<'static> {
    let live = s.stream.receivers > 0;
    let (dot, state) = if live { ("● ", "sending") } else { ("○ ", "waiting for a receiver") };
    let time = uptime(s.stream.uptime + elapsed);
    let style = if live { look.mood(Mood::Good) } else { look.ink(0.6) };
    let mut right = vec![Span::styled(dot, style), Span::styled(state, style), Span::styled(format!("  {time}"), look.ink(0.6))];
    let mut taken: usize = right.iter().map(Span::width).sum();
    if taken + 20 > width {
        right.remove(1);
        taken = right.iter().map(Span::width).sum();
    }
    let source = truncate(&s.stream.source, width.saturating_sub(taken + 10));
    let left = vec![Span::styled("Rhylo", bold(look.accent())), Span::styled(" · ", look.ink(0.4)), Span::styled(source, look.ink(0.9))];
    let gap = width.saturating_sub(left.iter().map(Span::width).sum::<usize>() + taken);
    Line::from(left.into_iter().chain([Span::raw(" ".repeat(gap))]).chain(right).collect::<Vec<_>>())
}

fn progress(song: &Song, look: &Look, width: usize, elapsed: Duration) -> Line<'static> {
    let at = song.position_at(elapsed);
    let left = format!("{} {}", song.status.icon(), fmt_time(at));
    let right = song.length.map_or_else(|| "--:--".into(), fmt_time);
    let bar = width.saturating_sub(left.width() + right.width() + 2);
    let filled = song.length.map_or(0, |l| ((at / l).clamp(0.0, 1.0) * bar as f64).round() as usize);
    Line::from(vec![
        Span::styled(left, look.ink(0.7)),
        Span::raw(" "),
        Span::styled("━".repeat(filled), look.accent()),
        Span::styled("─".repeat(bar - filled), look.ink(0.25)),
        Span::raw(" "),
        Span::styled(right, look.ink(0.7)),
    ])
}

struct Top {
    rows: Vec<(u8, Line<'static>)>,
    width: usize,
}

impl Top {
    fn text(&mut self, rank: u8, text: &str, style: Style) {
        if !text.is_empty() {
            self.rows.push((rank, Line::from(Span::styled(truncate(text, self.width), style))));
        }
    }

    fn gap(&mut self, rank: u8) {
        self.rows.push((rank, Line::default()));
    }

    fn fit(mut self, height: usize) -> Vec<Line<'static>> {
        while self.rows.len() > height {
            let Some(least) = self.rows.iter().enumerate().max_by_key(|(i, (rank, _))| (*rank, *i)).map(|(i, _)| i) else { break };
            self.rows.remove(least);
        }
        self.rows.into_iter().map(|(_, line)| line).collect()
    }
}

fn top(s: &Snapshot, look: &Look, width: usize, elapsed: Duration, summary: bool) -> Top {
    let mut t = Top { rows: vec![(0, header(s, look, width, elapsed))], width };
    t.gap(10);
    match &s.song {
        Some(song) => {
            t.text(1, &song.title, bold(look.ink(0.95)));
            t.text(5, &song.artist, look.ink(0.72));
            t.text(8, &song.album, look.ink(0.5));
            let source = if s.lines.source.is_empty() { song.player.clone() } else { format!("{} · {}", s.lines.source, song.player) };
            t.text(7, &source, look.accent());
            t.gap(11);
            let current = if s.lines.current.is_empty() { "♪" } else { &s.lines.current };
            if !s.lines.current.is_empty() || !s.lines.next.is_empty() {
                t.text(2, current, bold(look.ink(1.0)));
                let next = if s.lines.next.is_empty() { " " } else { &s.lines.next };
                t.text(6, next, look.ink(0.45));
                t.gap(12);
            }
            t.rows.push((4, progress(song, look, width, elapsed)));
        }
        None => t.text(1, &s.lines.source, look.ink(0.6)),
    }
    if summary {
        let (r, n, u) = (&s.rendering, &s.stream, &s.system);
        let (speed, mood) = speed(r);
        t.gap(13);
        t.text(3, &format!("{speed} · {}", missed(r)), look.mood(mood));
        let plural = if n.receivers == 1 { "" } else { "s" };
        t.text(3, &format!("{} receiver{plural} · tally {}", n.receivers, tally(n)), look.ink(0.8));
        t.text(9, &format!("CPU {}", usage(u.cpu, u.cpu_all)), look.ink(0.6));
        t.text(9, &format!("GPU {}", usage(u.gpu, u.gpu_all)), look.ink(0.6));
        t.text(9, &memory(u), look.ink(0.6));
    } else {
        t.gap(9);
    }
    t
}

fn footer(look: &Look) -> Line<'static> {
    let key = |k: &'static str| Span::styled(k, bold(look.ink(0.8)));
    let what = |w: &'static str| Span::styled(w, look.ink(0.45));
    Line::from(vec![key("q"), what(" stop   "), key("r"), what(" reset counters")])
}

pub fn draw(f: &mut Frame, s: &Snapshot, look: &Look, now: Instant) {
    let area = f.area();
    if area.width < 8 || area.height == 0 {
        return;
    }
    for y in 0..area.height {
        if let Some(bg) = look.row(y, area.height) {
            f.buffer_mut().set_style(Rect { y: area.y + y, height: 1, ..area }, Style::default().bg(bg));
        }
    }
    let elapsed = now.saturating_duration_since(s.at);
    let margin = if area.width >= 50 { MARGIN } else { 1 };
    let inner = Rect {
        x: area.x + margin,
        width: area.width - margin * 2,
        ..area
    };
    let boxes = Boxes::fitting(area.width, area.height);
    let keys = u16::from(area.height >= TOP_LEAST + 3);
    let room = area.height - keys - boxes.height();
    let lines = top(s, look, inner.width as usize, elapsed, boxes == Boxes::None).fit(room as usize);
    let used = lines.len() as u16;
    f.render_widget(Paragraph::new(lines), Rect { height: used, ..inner });
    let below = Rect {
        x: area.x + 1,
        y: area.y + used,
        width: area.width - 2,
        height: boxes.height(),
    };
    draw_boxes(f, s, look, below, boxes);
    if keys > 0 {
        f.render_widget(Paragraph::new(footer(look)), Rect { y: area.y + area.height - 1, height: 1, ..inner });
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::super::Lines;
    use super::super::look::Depth;
    use super::*;
    use crate::player::Status;
    use crate::theme::Theme;

    fn snapshot() -> Snapshot {
        Snapshot {
            at: Instant::now(),
            stream: Stream {
                source: "HOST (Stream lyrics)".into(),
                runtime: "6.4.0.2".into(),
                format: "BGRA with alpha",
                uptime: Duration::from_secs(3734),
                receivers: 2,
                addresses: vec!["192.168.1.20".into(), "this computer".into()],
                program: true,
                preview: false,
                sent: 214_302,
            },
            rendering: Rendering {
                size: (1280, 240),
                pace: Pace::Moving,
                fps: 59.9,
                target_fps: 60.0,
                frame: Some(Duration::from_micros(2100)),
                worst: Duration::from_micros(4000),
                late: 1,
                dropped: 0,
                adapter: "Some Card · Vulkan".into(),
            },
            song: Some(Song {
                title: "The Title".into(),
                artist: "The Artist".into(),
                album: "The Album".into(),
                player: "Player".into(),
                status: Status::Paused,
                position: 72.0,
                length: Some(243.0),
            }),
            lines: Lines {
                source: "Local library · Word sync".into(),
                current: "The line being sung".into(),
                next: "The line after it".into(),
            },
            system: System {
                cpu: Some(3.1),
                cpu_all: Some(18.0),
                memory: Some(212 << 20),
                memory_all: Some((9 << 30, 32 << 30)),
                gpu: None,
                gpu_all: Some(11.0),
            },
        }
    }

    fn screen(s: &Snapshot, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let look = Look::new(Theme::plain(None), Depth::Full);
        terminal.draw(|f| draw(f, s, &look, s.at)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn everything_fits_a_normal_terminal() {
        let out = screen(&snapshot(), 80, 24);
        for text in [
            "HOST (Stream lyrics)", "● sending  1:02:14", "The Title", "The Artist", "The Album", "Local library · Word sync · Player", "The line being sung", "The line after it", "1:12", "4:03",
            "59.9 of 60 fps", "2.1 ms, max 4.0 ms", "1 late, 0 dropped", "1280×240", "Some Card", "2 · 192.168.1.20", "on program", "6.4.0.2", "BGRA with alpha", "214 302 frames", "Rhylo 3.1%, all 18%",
            "all 11%", "Rhylo 212 MB, all 9.0/32 GB", "q stop", "r reset counters",
        ] {
            assert!(out.contains(text), "{text} is missing in\n{out}");
        }
    }

    #[test]
    fn small_terminals_keep_what_matters() {
        let out = screen(&snapshot(), 50, 10);
        for text in ["The Title", "The line being sung", "59.9 of 60 fps", "2 receivers", "q stop"] {
            assert!(out.contains(text), "{text} is missing in\n{out}");
        }
        assert!(!out.contains("The Album"));
        let tiny = screen(&snapshot(), 30, 3);
        assert!(tiny.contains("The Title") && tiny.contains("The line being sung"), "{tiny}");
    }

    #[test]
    fn no_size_breaks_it() {
        let mut empty = snapshot();
        empty.song = None;
        empty.lines = Lines { source: "nothing is playing".into(), ..Lines::default() };
        empty.rendering = Rendering::default();
        empty.stream = Stream::default();
        empty.system = System::default();
        for width in (1..=150).step_by(7) {
            for height in 1..=40 {
                screen(&snapshot(), width, height);
                screen(&empty, width, height);
            }
        }
        let out = screen(&empty, 80, 24);
        assert!(out.contains("nothing is playing") && out.contains("waiting for a receiver") && out.contains("not reported"), "{out}");
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_234_567), "1 234 567");
        assert_eq!(uptime(Duration::from_secs(90_061)), "1d 01:01:01");
        assert_eq!(bytes(212 << 20), "212 MB");
        assert_eq!(bytes(3 << 29), "1.5 GB");
        assert_eq!([0.0, 4.26, 9.96, 100.0].map(percent), ["0%", "4.3%", "10%", "100%"]);
    }
}
