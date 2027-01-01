use std::time::{Duration, Instant};

use crate::app::{App, LyricsState};
use crate::lyrics::SyncKind;
use crate::lyrics::process::{ItemKind, Prepared};
use crate::player::Status;
use crate::ui::draw::{album_line, source_line};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pace {
    #[default]
    Idle,
    Still,
    Moving,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stream {
    pub source: String,
    pub runtime: String,
    pub format: &'static str,
    pub uptime: Duration,
    pub receivers: u32,
    pub addresses: Vec<String>,
    pub program: bool,
    pub preview: bool,
    pub sent: u64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rendering {
    pub size: (u32, u32),
    pub pace: Pace,
    pub fps: f32,
    pub target_fps: f32,
    pub frame: Option<Duration>,
    pub worst: Duration,
    pub late: u64,
    pub dropped: u64,
    pub adapter: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub player: String,
    pub status: Status,
    pub position: f64,
    pub length: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lines {
    pub source: String,
    pub current: String,
    pub next: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct System {
    pub cpu: Option<f32>,
    pub cpu_all: Option<f32>,
    pub memory: Option<u64>,
    pub memory_all: Option<(u64, u64)>,
    pub gpu: Option<f32>,
    pub gpu_all: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub at: Instant,
    pub stream: Stream,
    pub rendering: Rendering,
    pub song: Option<Song>,
    pub lines: Lines,
    pub system: System,
}

impl Song {
    pub fn of(app: &App, now: Instant) -> Option<Self> {
        let track = app.track.as_ref()?;
        let player = app.snapshot.as_ref()?;
        Some(Self {
            title: crate::title::shown(&track.title, &app.cfg).into_owned(),
            artist: track.artists.join(", "),
            album: album_line(track),
            player: player.player.display_name(),
            status: player.status,
            position: app.position(now).max(0.0),
            length: track.length.filter(|l| *l > 0.0),
        })
    }

    pub fn position_at(&self, elapsed: Duration) -> f64 {
        let moved = if self.status == Status::Playing { elapsed.as_secs_f64() } else { 0.0 };
        (self.position + moved).min(self.length.unwrap_or(f64::INFINITY))
    }
}

fn shown(prepared: &Prepared, t: f64) -> (String, String) {
    if prepared.lyrics.kind == SyncKind::Static {
        return Default::default();
    }
    let line = |item: usize| match prepared.items.get(item)?.kind {
        ItemKind::Line(i) => Some(prepared.lyrics.lines[i].lead.text()),
        ItemKind::Interlude { .. } => None,
    };
    let reached = prepared.stops.partition_point(|s| s.at <= t);
    let current = reached.checked_sub(1).and_then(|i| line(prepared.stops[i].item));
    let next = prepared.stops[reached..].iter().find_map(|s| line(s.item));
    (current.unwrap_or_default(), next.unwrap_or_default())
}

impl Lines {
    pub fn of(app: &App, scrolled: f64) -> Self {
        let source = match &app.lyrics {
            LyricsState::NoPlayer => "no player is running".into(),
            LyricsState::NoTrack => "nothing is playing".into(),
            LyricsState::Unsupported(what) => format!("{what} · no lyrics"),
            _ => source_line(app),
        };
        let LyricsState::Ready { prepared, .. } = &app.lyrics else {
            return Self { source, ..Self::default() };
        };
        let (current, next) = shown(prepared, scrolled);
        Self { source, current, next }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::process::{PrepareOptions, prepare};

    fn song(status: Status) -> Song {
        Song {
            title: "Song".into(),
            artist: "Artist".into(),
            album: String::new(),
            player: "Player".into(),
            status,
            position: 10.0,
            length: Some(12.0),
        }
    }

    #[test]
    fn the_lines_follow_the_scroll() {
        let text = "[00:01.00]<00:01.00>a long line<00:09.00>\n[00:03.00]<00:03.00>inside<00:04.00>\n[00:10.00]<00:10.00>after it<00:12.00>\n[00:30.00]<00:30.00>last<00:31.00>\n";
        let (mut lyrics, _) = crate::library::parse(text, &crate::library::Source::Clipboard, None, Some(40.0)).unwrap();
        for (line, end) in lyrics.lines.iter_mut().zip([9.0, 4.0, 12.0, 31.0]) {
            line.end = end;
            line.lead.syllables.last_mut().unwrap().end = end;
        }
        let opts = PrepareOptions {
            interludes: true,
            interlude_threshold: 5.0,
            extend_lines: None,
            join_split_words: false,
            fix_background: false,
            background_interludes: false,
            hold_background: false,
        };
        let prepared = prepare(&lyrics, opts);
        let at = |t: f64| shown(&prepared, t);
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(at(0.5), pair("", "a long line"));
        assert_eq!(at(2.0), pair("a long line", "after it"));
        assert_eq!(at(6.0), pair("a long line", "after it"));
        assert_eq!(at(11.0), pair("after it", "last"));
        assert_eq!(at(20.0), pair("", "last"));
        assert_eq!(at(35.0), pair("last", ""));
        for t in (0..400).map(|i| i as f64 / 10.0) {
            let item = prepared.items[prepared.scroll_target(t)];
            if let (ItemKind::Line(i), true) = (item.kind, t >= 1.0) {
                assert_eq!(at(t).0, prepared.lyrics.lines[i].lead.text(), "{t}");
            }
        }
    }

    #[test]
    fn the_position_only_moves_while_playing_and_stops_at_the_end() {
        let playing = song(Status::Playing);
        assert_eq!(playing.position_at(Duration::from_millis(500)), 10.5);
        assert_eq!(playing.position_at(Duration::from_secs(9)), 12.0);
        assert_eq!(song(Status::Paused).position_at(Duration::from_secs(9)), 10.0);
    }
}
