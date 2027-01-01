use std::time::{Duration, Instant};

use crate::app::{App, LyricsState};
use crate::now_playing::locate;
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

impl Lines {
    pub fn of(app: &App, now: Instant) -> Self {
        let source = match &app.lyrics {
            LyricsState::NoPlayer => "no player is running".into(),
            LyricsState::NoTrack => "nothing is playing".into(),
            LyricsState::Unsupported(what) => format!("{what} · no lyrics"),
            _ => source_line(app),
        };
        let LyricsState::Ready { prepared, .. } = &app.lyrics else {
            return Self { source, ..Self::default() };
        };
        let offset = (app.cfg.sync.offset_ms + app.track_offset_ms()) as f64 / 1000.0;
        let at = locate(&prepared.lyrics, app.position(now).max(0.0) + offset, app.cfg.lyrics.interlude_threshold_secs);
        Self {
            source,
            current: at.text,
            next: at.next,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_position_only_moves_while_playing_and_stops_at_the_end() {
        let playing = song(Status::Playing);
        assert_eq!(playing.position_at(Duration::from_millis(500)), 10.5);
        assert_eq!(playing.position_at(Duration::from_secs(9)), 12.0);
        assert_eq!(song(Status::Paused).position_at(Duration::from_secs(9)), 10.0);
    }
}
