use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{App, AppMsg, LyricsState, Overlay};
use crate::config::Config;
use crate::covers::store::Found;
use crate::covers::{CoverChoice, Offer, Subject, own};
use crate::dev::provider::Plans;
use crate::dev::releases;
use crate::dev::songs::{self, Cover, Song};
use crate::library::Library;
use crate::lyrics::SyncKind;
use crate::player::{Capabilities, PlayerCommand, PlayerEvent, PlayerInfo, Repeat, Snapshot, Status};
use crate::providers::Registry;
use crate::providers::cache::Cache;
use crate::providers::resolve::Resolution;
use crate::render::Follow;
use crate::state::State;
use crate::update::{Release, Status as UpdateStatus};
#[cfg(not(windows))]
use crate::widget::ndi::session::Staged;

const ABLE: Capabilities = Capabilities {
    can_control: true,
    can_seek: true,
    can_go_next: true,
    can_go_previous: true,
    can_play: true,
    can_pause: true,
};
const VOLUME: f64 = 0.7;
const PLAYLIST: usize = 3;
const STOPPED: f64 = 1e-6;
const SONG_END: f64 = 0.05;
const RESTART_AFTER: f64 = 3.0;
const PROGRESS_STEPS: u64 = 60;
const PROGRESS_EVERY: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 70 });
const INSTALL_FOR: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1800 });
const CHECK_FOR: Duration = Duration::from_millis(1200);

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct Live {
    cfg: Config,
    base: Config,
    layers: (Vec<crate::overrides::Override>, Vec<crate::overrides::Override>),
    persist: bool,
    state: State,
    library: Library,
    temporary: Option<(String, Resolution)>,
    registry: Registry,
    cache: Cache,
    legacy: Option<crate::migrate::Found>,
    update: UpdateStatus,
    players: Vec<PlayerInfo>,
    snapshot: Option<Snapshot>,
    player_error: Option<String>,
    reload: bool,
    library_changes: Vec<crate::ipc::LibraryChange>,
}

impl Live {
    fn hold(&mut self, ev: PlayerEvent) {
        match ev {
            PlayerEvent::Players(p) => self.players = p,
            PlayerEvent::Active(s) => {
                self.player_error = None;
                self.snapshot = s;
            }
            PlayerEvent::Position { position, at, .. } => {
                if let Some(s) = self.snapshot.as_mut() {
                    s.position = position;
                    s.sampled_at = at;
                }
            }
            PlayerEvent::Volume(volume) => {
                if let Some(s) = self.snapshot.as_mut() {
                    s.volume = Some(volume);
                }
            }
            PlayerEvent::Error(e) => self.player_error = Some(e),
        }
    }
}

pub struct Simulated {
    pub songs: Vec<Song>,
    pub at: usize,
    pub info: PlayerInfo,
    pub caps: Capabilities,
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub volume: Option<f64>,
    pub speed: f64,
    pub pace: f64,
}

fn playlist() -> Vec<Song> {
    vec![
        Song::new("Test Song", Cover::Sunset, Some(songs::plain(SyncKind::Syllable))),
        Song::new("Second Test Song", Cover::Ocean, Some(songs::duet())),
        Song::new("Third Test Song", Cover::Colourful, Some(songs::background())),
    ]
}

impl Simulated {
    pub fn repair(&mut self) {
        self.caps = ABLE;
        self.volume = self.volume.or(Some(VOLUME));
    }

    pub fn refill(&mut self) {
        self.songs = playlist();
        self.at = 0;
    }

    fn new() -> Self {
        Self {
            songs: playlist(),
            at: 0,
            info: player("Test player", "rhylo-test"),
            caps: ABLE,
            shuffle: Some(false),
            repeat: Some(Repeat::Off),
            volume: Some(VOLUME),
            speed: 1.0,
            pace: 1.0,
        }
    }

    fn rate(&self) -> f64 {
        (self.speed * self.pace).max(STOPPED)
    }

    fn snapshot(&self, status: Status, position: f64) -> Snapshot {
        Snapshot {
            player: PlayerInfo { status, ..self.info.clone() },
            track: self.songs.get(self.at).map(|s| s.track.clone()),
            status,
            rate: self.rate(),
            position,
            sampled_at: Instant::now(),
            caps: self.caps,
            shuffle: self.shuffle,
            repeat: self.repeat,
            volume: self.volume,
        }
    }
}

pub fn player(name: &str, process: &str) -> PlayerInfo {
    PlayerInfo {
        bus: format!("rhylo.test.{process}"),
        identity: name.into(),
        process: Some(process.into()),
        pid: None,
        desktop_entry: None,
        status: Status::Playing,
        now_playing: None,
    }
}

pub struct Sandbox {
    id: u64,
    live: Live,
    home: PathBuf,
    pub plans: Plans,
    pub player: Simulated,
    pub update: Release,
    pub update_error: Option<String>,
    pub offers: Result<Vec<Offer>, String>,
    #[cfg(not(windows))]
    pub ndi: Option<Staged>,
    updating: Option<tokio::task::JoinHandle<()>>,
}

impl Sandbox {
    pub fn home(&self) -> &Path {
        &self.home
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if let Some(task) = self.updating.take() {
            task.abort();
        }
        own::redirect(None);
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl App {
    pub fn enter_sandbox(&mut self) -> Result<(), String> {
        if self.sandbox.is_some() {
            return Ok(());
        }
        if matches!(self.update, UpdateStatus::Downloading { .. }) {
            return Err("An update is being installed, try again when it is done".into());
        }
        if matches!(&self.overlay, Overlay::Library(d) if d.busy.is_some()) {
            return Err("The library is busy, try again when it is done".into());
        }
        let home = crate::config::create_temp_base_dir().map_err(|e| format!("{e:#}"))?;
        if let Some((value, _)) = self.volume_pending {
            self.send_volume(value);
        }
        self.clear_stage();
        if matches!(self.update, UpdateStatus::Checking) {
            self.update = UpdateStatus::Idle;
            self.next_update_check = None;
        }
        own::redirect(Some(home.join("artwork")));
        let plans = Plans::default();
        let registry = std::mem::replace(&mut self.registry, plans.registry(&self.cfg));
        let live = Live {
            cfg: self.cfg.clone(),
            base: self.base.clone(),
            layers: self.layers.clone(),
            persist: std::mem::replace(&mut self.persist, false),
            state: self.state.clone(),
            library: std::mem::replace(&mut self.library, Library::new(home.join("library"))),
            temporary: self.temporary.take(),
            registry,
            cache: std::mem::replace(&mut self.cache, pretend_cache(&home)),
            legacy: self.legacy.take(),
            update: std::mem::replace(&mut self.update, UpdateStatus::Idle),
            players: std::mem::take(&mut self.players),
            snapshot: self.snapshot.take(),
            player_error: self.player_error.take(),
            reload: false,
            library_changes: Vec::new(),
        };
        self.state.read_only = true;
        self.forget_picks();
        let player = Simulated::new();
        self.sandbox = Some(Box::new(Sandbox {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            live,
            home,
            plans,
            player,
            update: releases::own(),
            update_error: None,
            offers: Ok(Vec::new()),
            #[cfg(not(windows))]
            ndi: None,
            updating: None,
        }));
        self.sim_players();
        self.sim_song(0);
        Ok(())
    }

    pub fn leave_sandbox(&mut self) {
        self.clear_stage();
        let Some(mut sandbox) = self.sandbox.take() else { return };
        let live = self.hand_back(&mut sandbox);
        self.snapshot = None;
        self.clock.duration = None;
        self.clock.reset(0.0, Instant::now(), false, 1.0);
        self.on_track_change(None);
        let mut old = std::mem::replace(&mut self.cfg, live.cfg);
        old.player = self.cfg.player.clone();
        old.updates = self.cfg.updates.clone();
        self.apply_changes(&old);
        self.registry = live.registry;
        self.cache = live.cache;
        self.temporary = live.temporary;
        self.players = live.players;
        self.player_error = live.player_error;
        self.take_player(PlayerEvent::Active(live.snapshot));
        if matches!(self.lyrics, LyricsState::Waiting) {
            self.fetch_due = Some(Instant::now());
        }
        for change in &live.library_changes {
            self.library_changed(change);
        }
        if live.reload
            && let Err(e) = self.reload_config()
        {
            self.notify(e);
        }
        self.dirty = true;
    }

    pub fn drop_sandbox(&mut self) {
        if let Some(mut sandbox) = self.sandbox.take() {
            let live = self.hand_back(&mut sandbox);
            self.cfg = live.cfg;
        }
    }

    fn hand_back(&mut self, sandbox: &mut Sandbox) -> Live {
        let blank = Live {
            cfg: Config::default(),
            base: Config::default(),
            layers: Default::default(),
            persist: false,
            state: State::default(),
            library: Library::new(sandbox.home.join("library")),
            temporary: None,
            registry: sandbox.plans.registry(&self.cfg),
            cache: pretend_cache(&sandbox.home),
            legacy: None,
            update: UpdateStatus::Idle,
            players: Vec::new(),
            snapshot: None,
            player_error: None,
            reload: false,
            library_changes: Vec::new(),
        };
        let mut live = std::mem::replace(&mut sandbox.live, blank);
        let (window, maximized) = (self.state.window, self.state.maximized);
        self.state = std::mem::take(&mut live.state);
        self.state.window = window;
        self.state.maximized = maximized;
        self.base = live.base.clone();
        self.layers = std::mem::take(&mut live.layers);
        self.persist = live.persist;
        self.library = live.library.clone();
        self.legacy = live.legacy.take();
        self.update = std::mem::replace(&mut live.update, UpdateStatus::Idle);
        self.forget_picks();
        live
    }

    fn forget_picks(&mut self) {
        self.sync_cache = None;
        self.settings_left = None;
        self.volume_hold = None;
        self.volume_pending = None;
        self.unmuted = None;
    }

    pub fn forget_syncs(&mut self) {
        self.sync_cache = None;
    }

    pub fn clear_stage(&mut self) {
        crate::providers::spicy_sdk::pretend(None);
        if self.guide.take().is_some() || self.demo.is_some() {
            self.end_demo();
        }
        self.handoff = false;
        self.replay_intro = false;
        self.stop_update();
        if self.sandbox.is_some() {
            self.update = UpdateStatus::Idle;
        }
        #[cfg(not(windows))]
        if let Some(sandbox) = self.sandbox.as_mut() {
            sandbox.ndi = None;
        }
        self.update_dialog_due = false;
        self.overlay = Overlay::None;
        self.closing = None;
        self.toast = None;
        self.scrub = None;
        self.dirty = true;
    }

    #[cfg(not(windows))]
    pub fn live_cfg(&self) -> &Config {
        self.sandbox.as_ref().map_or(&self.cfg, |s| &s.live.cfg)
    }

    #[cfg(not(windows))]
    pub fn staged_ndi(&self) -> Option<Staged> {
        let staged = self.sandbox.as_ref()?.ndi.clone();
        staged.or_else(|| (!self.live_cfg().ndi.enabled).then(|| Staged::running(0)))
    }

    pub(super) fn hold_player(&mut self, ev: PlayerEvent) -> Option<PlayerEvent> {
        let Some(sandbox) = self.sandbox.as_mut() else { return Some(ev) };
        sandbox.live.hold(ev);
        None
    }

    pub(super) fn hold_ipc(&mut self, request: &crate::ipc::Request) -> Option<serde_json::Value> {
        let sandbox = self.sandbox.as_mut()?;
        Some(match request {
            crate::ipc::Request::NowPlaying => return None,
            crate::ipc::Request::ReloadConfig => {
                sandbox.live.reload = true;
                crate::ipc::ok(serde_json::json!({}))
            }
            crate::ipc::Request::LibraryChanged(change) => {
                sandbox.live.library_changes.push(change.clone());
                crate::ipc::ok(serde_json::json!({}))
            }
            _ => crate::ipc::error("the app is busy with something else"),
        })
    }

    pub(super) fn make_registry(&self) -> Registry {
        match self.sandbox.as_ref() {
            Some(s) => s.plans.registry(&self.cfg),
            None => Registry::from_config(&self.cfg, &self.client),
        }
    }

    pub(super) fn make_cache(&self) -> Cache {
        match self.sandbox.as_ref() {
            Some(s) => pretend_cache(&s.home),
            None => Cache::new(crate::config::cache_dir(), self.cfg.cache.ttl_days, self.cfg.cache.enabled),
        }
    }

    pub(super) fn tagger(&self) -> impl Fn(AppMsg) -> AppMsg + Send + 'static + use<> {
        let id = self.sandbox.as_ref().map(|s| s.id);
        move |msg| match id {
            Some(id) => AppMsg::Pretend(id, Box::new(msg)),
            None => msg,
        }
    }

    pub(super) fn admit(&self, msg: AppMsg) -> Option<AppMsg> {
        let current = self.sandbox.as_ref().map(|s| s.id);
        match msg {
            AppMsg::Pretend(id, inner) => (current == Some(id)).then_some(*inner),
            AppMsg::UpdateChecked { .. } | AppMsg::UpdateProgress { .. } | AppMsg::UpdateInstalled(_) | AppMsg::Library { .. } if current.is_some() => None,
            msg => Some(msg),
        }
    }

    pub(super) fn pretend_check(&mut self, manual: bool) -> bool {
        let Some(sandbox) = self.sandbox.as_ref() else { return false };
        let result = match &sandbox.update_error {
            Some(e) => Err(e.clone()),
            None => Ok(Some(sandbox.update.clone())),
        };
        let (tag, tx) = (self.tagger(), self.msg_tx.clone());
        self.pretend_update(async move {
            tokio::time::sleep(CHECK_FOR).await;
            let _ = tx.send(tag(AppMsg::UpdateChecked { manual, result }));
        });
        true
    }

    fn pretend_update(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        self.stop_update();
        if let Some(s) = self.sandbox.as_mut() {
            s.updating = Some(tokio::spawn(work));
        }
    }

    fn stop_update(&mut self) {
        if let Some(task) = self.sandbox.as_mut().and_then(|s| s.updating.take()) {
            task.abort();
        }
    }

    pub fn show_update(&mut self, status: UpdateStatus, dialog: bool) {
        if self.sandbox.is_none() {
            return;
        }
        self.stop_update();
        self.update = status;
        let installing = match &self.update {
            UpdateStatus::Downloading { release, done: 0, .. } => Some(release.clone()),
            _ => None,
        };
        if let Some(release) = installing {
            self.pretend_install(&release);
        }
        if dialog {
            self.open_update_dialog();
        }
        self.dirty = true;
    }


    pub(super) fn pretend_install(&mut self, release: &Release) -> bool {
        let Some(sandbox) = self.sandbox.as_ref() else { return false };
        let result = match &sandbox.update_error {
            Some(e) => Err(e.clone()),
            None => Ok(sandbox.home.join("rhylo")),
        };
        let total = release.asset.as_ref().map_or(0, |a| a.size);
        let (tag, tx) = (self.tagger(), self.msg_tx.clone());
        self.pretend_update(async move {
            for step in 0..=PROGRESS_STEPS {
                let _ = tx.send(tag(AppMsg::UpdateProgress {
                    done: total * step / PROGRESS_STEPS,
                    total,
                }));
                tokio::time::sleep(PROGRESS_EVERY).await;
            }
            tokio::time::sleep(INSTALL_FOR).await;
            let _ = tx.send(tag(AppMsg::UpdateInstalled(result)));
        });
        true
    }

    pub(super) fn sim_command(&mut self, cmd: PlayerCommand) {
        let playing = self.clock.is_playing();
        let now = Instant::now();
        let Some(sandbox) = self.sandbox.as_mut() else { return };
        let sim = &mut sandbox.player;
        let count = sim.songs.len().max(1);
        let (next, previous) = ((sim.at + 1) % count, (sim.at + count - 1) % count);
        match cmd {
            PlayerCommand::PlayPause => return self.sim_status(if playing { Status::Paused } else { Status::Playing }),
            PlayerCommand::Next => return self.sim_song(next),
            PlayerCommand::Previous if self.clock.raw(now) > RESTART_AFTER => self.sim_seek(0.0),
            PlayerCommand::Previous => return self.sim_song(previous),
            PlayerCommand::SetShuffle(on) => sim.shuffle = Some(on),
            PlayerCommand::SetRepeat(mode) => sim.repeat = Some(mode),
            PlayerCommand::SetVolume(volume) => sim.volume = Some(volume),
            PlayerCommand::SeekBy(_) | PlayerCommand::SetPosition(_) | PlayerCommand::Reconfigure(_) => {}
        }
        self.dirty = true;
    }

    pub fn sim(&mut self, change: impl FnOnce(&mut Simulated)) {
        if let Some(s) = self.sandbox.as_mut() {
            change(&mut s.player);
        }
        let status = self.snapshot.as_ref().map_or(Status::Playing, |s| s.status);
        self.sim_status(status);
    }

    pub fn sim_pace(&mut self, pace: f64) {
        self.dirty = true;
        let Some(s) = self.sandbox.as_mut() else { return };
        s.player.pace = pace;
        if self.demo.is_some() {
            self.clock.set_playing(self.clock.is_playing(), pace, Instant::now());
        } else if let Some(status) = self.snapshot.as_ref().map(|s| s.status) {
            self.sim_status(status);
        }
    }

    pub fn sim_nudge(&mut self, position: f64) {
        self.clock.jump(position, Instant::now());
        self.dirty = true;
    }

    pub fn live_lookup(&self) -> (Registry, Option<crate::player::TrackMeta>) {
        match self.sandbox.as_ref() {
            Some(s) => (s.live.registry.clone(), s.live.snapshot.as_ref().and_then(|s| s.track.clone())),
            None => (self.registry.clone(), self.playing_track().cloned().filter(|_| self.demo.is_none())),
        }
    }

    pub fn sim_players(&mut self) {
        let Some(s) = self.sandbox.as_ref() else { return };
        let others = ["Another player", "A web browser"].map(|name| PlayerInfo {
            status: Status::Paused,
            ..player(name, &name.to_lowercase().replace(' ', "-"))
        });
        let list = std::iter::once(s.player.info.clone()).chain(others).collect();
        self.take_player(PlayerEvent::Players(list));
    }

    pub fn sim_status(&mut self, status: Status) {
        let position = self.clock.raw(Instant::now());
        let Some(s) = self.sandbox.as_ref() else { return };
        let snapshot = s.player.snapshot(status, position);
        self.take_player(PlayerEvent::Active(Some(snapshot)));
    }

    pub fn sim_play(&mut self, song: Song) {
        let Some(s) = self.sandbox.as_mut() else { return };
        if s.player.songs.len() > PLAYLIST {
            s.player.songs.remove(0);
        }
        s.player.songs.insert(0, song);
        self.sim_song(0);
    }

    pub fn sim_song(&mut self, at: usize) {
        let Some(s) = self.sandbox.as_mut() else { return };
        s.player.at = at.min(s.player.songs.len().saturating_sub(1));
        let Some(song) = s.player.songs.get(s.player.at).cloned() else { return };
        s.plans.sing(song.lyrics);
        let snapshot = s.player.snapshot(Status::Playing, 0.0);
        if let Some(subject) = Subject::of(&song.track) {
            self.state.covers.entry(subject.key).or_insert(CoverChoice::Still);
        }
        self.track_identity = None;
        self.take_player(PlayerEvent::Active(Some(snapshot)));
    }

    pub fn sim_seek(&mut self, position: f64) {
        let length = self.clock.duration.filter(|d| *d > 0.0).unwrap_or(f64::MAX);
        self.clock.jump(position.clamp(0.0, length), Instant::now());
        self.follow = Follow::default();
        self.dirty = true;
    }

    pub fn sim_report(&mut self, position: f64) {
        self.take_player(PlayerEvent::Position {
            position,
            at: Instant::now(),
            seeked: false,
        });
    }

    pub fn sim_event(&mut self, ev: PlayerEvent) {
        if self.sandbox.is_some() {
            self.take_player(ev);
        }
    }

    pub fn sim_cover(&mut self, choice: CoverChoice) {
        let Some(subject) = self.track.as_ref().and_then(Subject::of) else { return };
        self.set_cover_choice(&subject.key, Some(choice));
    }

    pub(super) fn sandbox_tick(&mut self, now: Instant) {
        if self.sandbox.is_none() || self.demo.is_some() || !self.clock.is_playing() {
            return;
        }
        if self.clock.duration.is_some_and(|d| d > 0.0 && self.clock.raw(now) >= d - SONG_END) {
            self.sim_seek(0.0);
        }
    }

    pub fn tune(&mut self, change: impl FnOnce(&mut Config)) {
        if self.sandbox.is_some() {
            self.toggle(change);
        }
    }
}

fn pretend_cache(home: &Path) -> Cache {
    Cache::new(home.join("cache"), 1, false)
}

pub fn offers(found: &Found) -> Vec<Offer> {
    (1..=9)
        .map(|i| Offer {
            name: format!("Test Album {i}"),
            artist: "Test Artist".into(),
            year: Some(format!("{}", 2015 + i)),
            poster: None,
            found: found.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::VisualStyle;
    use crate::term::TermCaps;
    use crate::ui::keys::Action;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    fn setup() -> (App, UnboundedReceiver<PlayerCommand>, UnboundedReceiver<AppMsg>) {
        let (player_tx, player_rx) = unbounded_channel();
        let (msg_tx, msg_rx) = unbounded_channel();
        let mut app = App::new(Config::default(), Config::stamp(), TermCaps::default(), player_tx, msg_tx);
        app.state = State { read_only: true, ..Default::default() };
        (app, player_rx, msg_rx)
    }

    fn real(title: &str) -> PlayerEvent {
        let mut sim = Simulated::new();
        sim.info = player("Real player", "real");
        sim.songs = vec![Song::new(title, Cover::Missing, None)];
        PlayerEvent::Active(Some(sim.snapshot(Status::Playing, 42.0)))
    }

    #[tokio::test]
    async fn leaving_brings_everything_back() {
        let (mut app, mut player_rx, _rx) = setup();
        app.on_player(real("Real song"));
        app.update = UpdateStatus::UpToDate;
        app.state.offsets.insert("kept".into(), 50);
        let (cfg, stamp) = (serde_json::to_value(&app.cfg).unwrap(), Config::stamp());
        app.enter_sandbox().unwrap();
        let home = app.sandbox.as_ref().unwrap().home().to_path_buf();
        assert!(home.is_dir() && app.track.as_ref().unwrap().title == "Test Song");

        app.tune(|c| {
            c.appearance.style = VisualStyle::Flow;
            c.player.target = "someone".into();
            c.cache.ttl_days = 3;
            c.updates.auto_install = true;
        });
        for action in [Action::Offset(50), Action::PlayPause, Action::Next, Action::Seek(1), Action::Mute, Action::Shuffle, Action::Repeat] {
            app.on_action(action);
        }
        app.show_update(UpdateStatus::Failed("no".into()), false);
        app.on_player(real("Newer real song"));
        assert_ne!(app.track.as_ref().unwrap().title, "Newer real song");

        app.leave_sandbox();
        assert!(app.sandbox.is_none() && app.persist && !home.exists());
        assert_eq!(app.track.as_ref().unwrap().title, "Newer real song");
        assert!((app.position(Instant::now()) - 42.0).abs() < 1.0);
        assert_eq!(app.update, UpdateStatus::UpToDate);
        assert_eq!(app.state.offsets.len(), 1);
        assert_eq!(serde_json::to_value(&app.cfg).unwrap(), cfg);
        assert_eq!(Config::stamp(), stamp);
        assert!(player_rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_pretend_update_never_restarts() {
        let (mut app, _player_rx, mut rx) = setup();
        app.enter_sandbox().unwrap();
        app.show_update(UpdateStatus::Available(releases::own()), true);
        app.press(crossterm::event::KeyCode::Enter);
        assert!(matches!(app.update, UpdateStatus::Downloading { .. }));
        while !matches!(app.update, UpdateStatus::Installed { .. }) {
            let msg = rx.recv().await.unwrap();
            app.on_msg(msg);
        }
        app.press(crossterm::event::KeyCode::Enter);
        assert!(!app.quit && app.restart_into.is_none());
    }

    #[tokio::test]
    async fn late_pretend_messages_miss_the_live_app() {
        let (mut app, _player_rx, _rx) = setup();
        app.enter_sandbox().unwrap();
        let tag = app.tagger();
        app.leave_sandbox();
        app.on_msg(tag(AppMsg::UpdateChecked { manual: true, result: Ok(Some(releases::own())) }));
        assert_eq!(app.update, UpdateStatus::Idle);
        app.enter_sandbox().unwrap();
        app.on_msg(AppMsg::UpdateChecked { manual: true, result: Ok(Some(releases::own())) });
        assert_eq!(app.update, UpdateStatus::Idle);
    }

    #[tokio::test]
    async fn the_tour_returns_to_the_simulated_player() {
        let (mut app, _player_rx, _rx) = setup();
        app.enter_sandbox().unwrap();
        app.begin_onboarding(true, false);
        app.start_demo();
        assert!(app.demo.is_some());
        app.clear_stage();
        assert_eq!(app.snapshot.as_ref().unwrap().player.identity, "Test player");
        assert!(app.guide.is_none() && app.demo.is_none());
    }
}
