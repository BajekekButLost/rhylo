use super::{App, LyricsState};
use crate::config::Config;
use crate::covers::{CoverChoice, Subject};
use crate::player::clock::PlaybackClock;
use crate::player::{Snapshot, TrackMeta};
use crate::render::Follow;
use crate::state::State;
use crate::term::TermCaps;
use crate::theme::Artwork;

const SAME: f64 = 0.001;
const NUDGE: f64 = 0.25;

#[derive(Clone, PartialEq)]
struct Source {
    snapshot: Option<Snapshot>,
    error: Option<String>,
}

#[derive(Clone)]
struct Song {
    track: Option<TrackMeta>,
    lyrics: LyricsState,
}

#[derive(Clone, PartialEq)]
struct Picks {
    offset: i64,
    cover: Option<(String, CoverChoice)>,
    cleared: u64,
}

#[derive(Default)]
pub struct Reflection {
    cfg: Option<Box<Config>>,
    source: Option<Source>,
    clock: Option<PlaybackClock>,
    nudged: bool,
    song: Option<Song>,
    artwork: Option<Option<Artwork>>,
    picks: Option<Picks>,
}

impl Reflection {
    fn beyond_clock(&self) -> bool {
        self.cfg.is_some() || self.source.is_some() || self.song.is_some() || self.artwork.is_some() || self.picks.is_some()
    }

    fn is_empty(&self) -> bool {
        self.clock.is_none() && !self.beyond_clock()
    }

    pub fn routine(&self) -> bool {
        self.nudged && !self.beyond_clock()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Other(std::mem::Discriminant<LyricsState>),
    Unsupported(&'static str),
    Ready(usize),
}

impl Mark {
    fn of(lyrics: &LyricsState) -> Self {
        match lyrics {
            LyricsState::Ready { id, .. } => Self::Ready(*id),
            LyricsState::Unsupported(what) => Self::Unsupported(what),
            other => Self::Other(std::mem::discriminant(other)),
        }
    }
}

#[derive(Default)]
pub struct Tracker {
    cfg: Option<u64>,
    source: Option<Source>,
    clock: Option<PlaybackClock>,
    song: Option<(Option<TrackMeta>, Mark)>,
    artwork: Option<Option<String>>,
    picks: Option<Picks>,
}

impl Tracker {
    pub fn changes(&mut self, app: &App) -> Option<Box<Reflection>> {
        let mut out = Reflection::default();
        if self.cfg != Some(app.cfg_revision) {
            self.cfg = Some(app.cfg_revision);
            out.cfg = Some(Box::new(app.cfg.clone()));
        }
        if app.demo.is_none() {
            self.player_changes(app, &mut out);
        }
        (!out.is_empty()).then(|| Box::new(out))
    }

    fn player_changes(&mut self, app: &App, out: &mut Reflection) {
        let same = self.source.as_ref().is_some_and(|s| s.snapshot == app.snapshot && s.error == app.player_error);
        if !same {
            self.source = Some(Source {
                snapshot: app.snapshot.clone(),
                error: app.player_error.clone(),
            });
            out.source = self.source.clone();
        }
        let mark = Mark::of(&app.lyrics);
        if self.song.as_ref().is_none_or(|(track, m)| *m != mark || *track != app.track) {
            self.song = Some((app.track.clone(), mark));
            out.song = Some(Song {
                track: app.track.clone(),
                lyrics: app.lyrics.clone(),
            });
        }
        let drift = self.clock.as_ref().and_then(|c| c.drift(&app.clock));
        if drift.is_none_or(|d| d > SAME) {
            out.nudged = drift.is_some_and(|d| d < NUDGE);
            self.clock = Some(app.clock.clone());
            out.clock = Some(app.clock.clone());
        }
        let art = app.artwork.as_ref().map(|a| &a.url);
        if self.artwork.as_ref().is_none_or(|a| a.as_ref() != art) {
            self.artwork = Some(art.cloned());
            out.artwork = Some(app.artwork.clone());
        }
        let picks = Picks::of(app);
        if self.picks.as_ref() != Some(&picks) {
            out.picks = Some(picks.clone());
            self.picks = Some(picks);
        }
    }
}

impl Picks {
    fn of(app: &App) -> Self {
        let subject = app.track.as_ref().and_then(Subject::of);
        Self {
            offset: app.track_offset_ms(),
            cover: subject.and_then(|s| app.state.covers.get(&s.key).cloned().map(|c| (s.key, c))),
            cleared: app.covers_cleared,
        }
    }
}

impl App {
    pub fn mirror(cfg: Config) -> Self {
        let (player_tx, _) = tokio::sync::mpsc::unbounded_channel();
        let (msg_tx, _) = tokio::sync::mpsc::unbounded_channel();
        let mut app = Self::new(cfg, None, TermCaps::default(), player_tx, msg_tx);
        app.persist = false;
        app.mirrored = true;
        app.state = State {
            read_only: true,
            ..State::default()
        };
        app
    }

    pub fn reflect(&mut self, r: Reflection) {
        self.dirty = true;
        if let Some(cfg) = r.cfg {
            self.base = *cfg;
            let mut cfg = self.base.clone();
            self.layer(&mut cfg);
            self.cfg = cfg;
            self.retheme();
        }
        if let Some(source) = r.source {
            self.snapshot = source.snapshot;
            self.player_error = source.error;
        }
        let mut moved = false;
        if let Some(song) = r.song {
            let identity = song.track.as_ref().map(TrackMeta::identity_key);
            moved = identity != self.track_identity;
            if moved {
                self.follow = Follow::default();
            }
            self.track_identity = identity;
            self.track = song.track;
            self.lyrics = song.lyrics;
        }
        if let Some(clock) = r.clock {
            if moved {
                self.clock = clock;
            } else {
                self.clock.follow(&clock);
            }
        }
        if let Some(art) = r.artwork {
            self.artwork = art;
            self.retheme();
        }
        if let Some(picks) = r.picks {
            self.state.offsets.clear();
            if let Some(key) = self.track_key() {
                self.state.set_offset(&key, picks.offset);
            }
            self.state.covers = picks.cover.into_iter().collect();
            self.covers_cleared = picks.cleared;
        } else if moved {
            self.state.offsets.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::config::VisualStyle;
    use crate::player::{Capabilities, PlayerEvent, PlayerInfo, Status};

    fn app() -> App {
        let (player_tx, _) = tokio::sync::mpsc::unbounded_channel();
        let (msg_tx, _) = tokio::sync::mpsc::unbounded_channel();
        App::new(Config::default(), None, TermCaps::default(), player_tx, msg_tx)
    }

    fn playing(title: &str, position: f64) -> PlayerEvent {
        PlayerEvent::Active(Some(Snapshot {
            player: PlayerInfo {
                bus: "org.mpris.MediaPlayer2.test".into(),
                identity: "Test".into(),
                process: None,
                pid: None,
                desktop_entry: None,
                status: Status::Playing,
                now_playing: None,
            },
            track: Some(TrackMeta {
                title: title.into(),
                artists: vec!["Someone".into()],
                album: Some("Album".into()),
                length: Some(200.0),
                ..TrackMeta::default()
            }),
            status: Status::Playing,
            rate: 1.0,
            position,
            sampled_at: Instant::now(),
            caps: Capabilities::default(),
            shuffle: None,
            repeat: None,
            volume: Some(0.5),
        }))
    }

    #[tokio::test]
    async fn a_mirror_shows_the_same_song_without_looking_for_anything() {
        let mut app = app();
        let mut tracker = Tracker::default();
        let mut copy = App::mirror(Config::default());
        copy.reflect(*tracker.changes(&app).unwrap());
        assert!(tracker.changes(&app).is_none());
        app.on_player(playing("One", 30.0));
        let change = tracker.changes(&app).unwrap();
        assert!(change.cfg.is_none() && change.song.is_some() && change.clock.is_some());
        copy.reflect(*change);
        assert_eq!(copy.track, app.track);
        assert!(copy.clock.is_playing() && (copy.position(Instant::now()) - 30.0).abs() < 1.0);
        assert!(copy.fetch_due.is_none() && matches!(copy.lyrics, LyricsState::Waiting));
        copy.tick(Instant::now() + std::time::Duration::from_secs(5));
        assert!(matches!(copy.lyrics, LyricsState::Waiting) && copy.generation == 0);
        assert!(tracker.changes(&app).is_none());
    }

    #[tokio::test]
    async fn position_reports_that_change_nothing_are_not_passed_on() {
        let mut app = app();
        let mut tracker = Tracker::default();
        app.on_player(playing("One", 30.0));
        tracker.changes(&app);
        let report = |position: f64, seeked: bool| PlayerEvent::Position {
            position,
            at: Instant::now(),
            seeked,
        };
        app.clock.set_playing(false, 1.0, Instant::now());
        tracker.changes(&app);
        let held = app.clock.raw(Instant::now());
        app.on_player(report(held, false));
        assert!(tracker.changes(&app).is_none());
        app.on_player(report(held + 0.1, true));
        assert!(tracker.changes(&app).is_some_and(|r| r.routine()));
        app.on_player(report(90.0, true));
        assert!(tracker.changes(&app).is_some_and(|r| !r.routine()));
        app.on_player(playing("Two", 90.0));
        assert!(tracker.changes(&app).is_some_and(|r| !r.routine()));
    }

    #[tokio::test]
    async fn a_short_jump_back_moves_the_mirror_back_too() {
        let mut app = app();
        let mut tracker = Tracker::default();
        let mut copy = App::mirror(Config::default());
        app.on_player(playing("One", 30.0));
        copy.reflect(*tracker.changes(&app).unwrap());
        copy.clock.held_back(Instant::now());
        app.clock.jump(29.5, Instant::now());
        let change = tracker.changes(&app).unwrap();
        assert!(!change.routine());
        copy.reflect(*change);
        assert_eq!(copy.clock.held_back(Instant::now()), 0.0);
        assert!((copy.clock.raw(Instant::now()) - 29.5).abs() < 0.2);
    }

    #[tokio::test]
    async fn settings_timing_and_covers_follow_the_app() {
        let mut app = app();
        let mut tracker = Tracker::default();
        let mut copy = App::mirror(Config::default());
        app.on_player(playing("One", 10.0));
        copy.reflect(*tracker.changes(&app).unwrap());
        let old = app.cfg.clone();
        app.cfg.appearance.style = VisualStyle::Flow;
        app.persist = false;
        app.apply_config(&old);
        let key = app.track_key().unwrap();
        app.state.read_only = true;
        app.state.set_offset(&key, 150);
        let subject = Subject::of(app.track.as_ref().unwrap()).unwrap();
        app.state.covers.insert(subject.key.clone(), CoverChoice::Still);
        copy.reflect(*tracker.changes(&app).unwrap());
        assert_eq!(copy.cfg.appearance.style, VisualStyle::Flow);
        assert_eq!(copy.track_offset_ms(), 150);
        assert_eq!(copy.state.covers.get(&subject.key), Some(&CoverChoice::Still));
        app.on_player(playing("Two", 0.0));
        copy.reflect(*tracker.changes(&app).unwrap());
        assert_eq!(copy.track_offset_ms(), 0);
        assert_eq!(copy.track.as_ref().map(|t| t.title.as_str()), Some("Two"));
    }

    #[tokio::test]
    async fn a_mirror_never_shows_messages() {
        let mut copy = App::mirror(Config::default());
        copy.notify("Settings reloaded");
        assert!(copy.toast.is_none());
    }
}
