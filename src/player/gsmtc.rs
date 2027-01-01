use std::collections::{BTreeSet, HashMap};
use std::future::IntoFuture;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::mpsc;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProperties, GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode as RepeatMode;
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::core::{HSTRING, Result};

use super::meter::{Meter, Timeline};
use super::{Capabilities, MediaKind, PlayerCommand, PlayerEvent, PlayerInfo, Repeat, Snapshot, Status, TrackMeta, choose};
use crate::config::PlayerConfig;

const RETRY: Duration = Duration::from_secs(3);
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
const RESCAN: Duration = Duration::from_secs(2);
const MEDIA_SETTLE: Duration = Duration::from_millis(120);
const STOP_SETTLE: Duration = Duration::from_millis(1200);
const SEEK_JUMP: f64 = 0.75;
const TICKS: f64 = 10_000_000.0;
const EPOCH_GAP: i64 = 11_644_473_600;
const MAX_THUMBNAIL: u64 = 16 * 1024 * 1024;
const KEEP_THUMBNAILS: usize = 40;
const THUMBNAILS: &str = "player-art";

enum Event {
    Sessions,
    Media(String),
    Playback(String),
    Timeline(String),
}

type Events = mpsc::UnboundedSender<Event>;

#[derive(Debug, Clone, PartialEq)]
struct Playback {
    status: Status,
    rate: f64,
    caps: Capabilities,
    shuffle: Option<bool>,
    repeat: Option<Repeat>,
}

#[derive(Default)]
struct Memory {
    meter: Meter,
    track: Option<TrackMeta>,
}

struct Player {
    session: Session,
    tokens: [Option<i64>; 3],
    info: PlayerInfo,
    playback: Playback,
    memory: Memory,
}

impl Drop for Player {
    fn drop(&mut self) {
        let [media, playback, timeline] = self.tokens;
        if let Some(t) = media {
            let _ = self.session.RemoveMediaPropertiesChanged(t);
        }
        if let Some(t) = playback {
            let _ = self.session.RemovePlaybackInfoChanged(t);
        }
        if let Some(t) = timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(t);
        }
    }
}

fn now_ticks() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (since.as_secs() as i64 + EPOCH_GAP) * TICKS as i64 + i64::from(since.subsec_nanos()) / 100
}

async fn wait<T, F>(operation: Result<F>) -> Option<T>
where
    F: IntoFuture<Output = Result<T>>,
{
    let failed = |e: windows::core::Error| log::debug!("the media controls gave an error: {e}");
    let operation = operation.map_err(failed).ok()?;
    match tokio::time::timeout(CALL_TIMEOUT, operation.into_future()).await {
        Ok(result) => result.map_err(failed).ok(),
        Err(_) => {
            log::debug!("the media controls didn't answer in time");
            None
        }
    }
}

fn subscribe(session: &Session, bus: &str, tx: &Events) -> [Option<i64>; 3] {
    let send = |make: fn(String) -> Event| {
        let (tx, bus) = (tx.clone(), bus.to_string());
        move || {
            let _ = tx.send(make(bus.clone()));
        }
    };
    let (media, playback, timeline) = (send(Event::Media), send(Event::Playback), send(Event::Timeline));
    [
        session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                media();
                Ok(())
            }))
            .ok(),
        session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                playback();
                Ok(())
            }))
            .ok(),
        session
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                timeline();
                Ok(())
            }))
            .ok(),
    ]
}

fn read_playback(session: &Session, before: Status) -> Result<Playback> {
    let info = session.GetPlaybackInfo()?;
    let status = match info.PlaybackStatus()? {
        PlaybackStatus::Playing => Status::Playing,
        PlaybackStatus::Paused => Status::Paused,
        PlaybackStatus::Changing | PlaybackStatus::Opened => before,
        _ => Status::Stopped,
    };
    let controls = info.Controls()?;
    let on = |r: Result<bool>| r.unwrap_or(false);
    let toggle = on(controls.IsPlayPauseToggleEnabled());
    let caps = Capabilities {
        can_control: true,
        can_seek: on(controls.IsPlaybackPositionEnabled()),
        can_go_next: on(controls.IsNextEnabled()),
        can_go_previous: on(controls.IsPreviousEnabled()),
        can_play: toggle || on(controls.IsPlayEnabled()),
        can_pause: toggle || on(controls.IsPauseEnabled()),
    };
    let shuffle = info.IsShuffleActive().and_then(|v| v.Value()).ok().filter(|_| on(controls.IsShuffleEnabled()));
    let repeat = info.AutoRepeatMode().and_then(|v| v.Value()).ok().filter(|_| on(controls.IsRepeatEnabled()));
    Ok(Playback {
        status,
        rate: info.PlaybackRate().and_then(|v| v.Value()).ok().filter(|r| *r > 0.0).unwrap_or(1.0),
        caps,
        shuffle,
        repeat: repeat.map(|m| match m {
            RepeatMode::Track => Repeat::Track,
            RepeatMode::List => Repeat::Playlist,
            _ => Repeat::Off,
        }),
    })
}

fn read_timeline(session: &Session) -> Option<Timeline> {
    let t = session.GetTimelineProperties().ok()?;
    let start = t.StartTime().map(|v| v.Duration).unwrap_or(0);
    let end = t.EndTime().map(|v| v.Duration).unwrap_or(0);
    let updated = t.LastUpdatedTime().map(|v| v.UniversalTime).unwrap_or(0);
    let position = (t.Position().ok()?.Duration - start) as f64 / TICKS;
    let age = (now_ticks() - updated) as f64 / TICKS;
    Some(Timeline {
        position: position.max(0.0),
        length: Some((end - start) as f64 / TICKS).filter(|l| *l > 0.0),
        stamp: updated,
        age: if updated > 0 { age.max(0.0) } else { 0.0 },
        start: start as f64 / TICKS,
    })
}

fn text(value: Result<HSTRING>) -> Option<String> {
    value.ok().map(|v| v.to_string().trim().to_string()).filter(|v| !v.is_empty())
}

fn is_spotify(id: &str) -> bool {
    let id = id.to_lowercase();
    id == "spotify.exe" || id.starts_with("spotifyab.")
}

fn parse_media(media: &MediaProperties, id: &str) -> Option<TrackMeta> {
    let title = text(media.Title())?;
    let mut artist = text(media.Artist());
    let mut album = text(media.AlbumTitle());
    if id.to_lowercase().contains("applemusic")
        && album.is_none()
        && let Some((name, rest)) = artist.as_deref().and_then(|a| a.rsplit_once(" — "))
    {
        (artist, album) = (Some(name.to_string()), Some(rest.to_string()));
    }
    let advert = is_spotify(id) && album.is_none() && (title == "Advertisement" || artist.as_deref().is_none_or(|a| a == "Spotify"));
    Some(TrackMeta {
        title,
        artists: artist.into_iter().collect(),
        album,
        album_artists: text(media.AlbumArtist()).into_iter().collect(),
        track_number: media.TrackNumber().ok().filter(|n| *n > 0).map(i64::from),
        kind: Some(if advert { MediaKind::Ad } else { MediaKind::Track }),
        ..Default::default()
    })
}

fn thumbnail_bytes(media: &MediaProperties) -> Option<Vec<u8>> {
    let stream = media.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok().filter(|n| (1..=MAX_THUMBNAIL).contains(n))? as u32;
    let buffer = Buffer::Create(size).ok()?;
    let filled = stream.ReadAsync(&buffer, size, InputStreamOptions::None).ok()?.join().ok()?;
    let mut bytes = vec![0; filled.Length().ok()? as usize];
    DataReader::FromBuffer(&filled).ok()?.ReadBytes(&mut bytes).ok()?;
    (!bytes.is_empty()).then_some(bytes)
}

fn store_thumbnail(dir: &Path, bytes: Vec<u8>, spotify: bool) -> Option<String> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (bytes.as_slice(), spotify).hash(&mut hasher);
    let path = dir.join(format!("{:016x}.img", hasher.finish()));
    if !path.is_file() {
        let bytes = if spotify { without_branding(&bytes).unwrap_or(bytes) } else { bytes };
        std::fs::create_dir_all(dir).ok()?;
        prune(dir);
        std::fs::write(&path, bytes).ok()?;
    }
    reqwest::Url::from_file_path(&path).ok().map(String::from)
}

fn without_branding(bytes: &[u8]) -> Option<Vec<u8>> {
    const SIDE: u32 = 300;
    const LEFT: u32 = 33;
    const CROP: u32 = 233;
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    if img.dimensions() != (SIDE, SIDE) {
        return None;
    }
    let edge = *img.get_pixel(0, 0);
    let flat = |x: u32| (0..SIDE).all(|y| img.get_pixel(x, y).0.iter().zip(edge.0).all(|(a, b)| a.abs_diff(b) <= 4));
    if ![0, LEFT / 2, LEFT - 3, LEFT + CROP + 3, SIDE - 1].into_iter().all(flat) {
        return None;
    }
    let cover = image::imageops::crop_imm(&img, LEFT, 0, CROP, CROP).to_image();
    let mut out = std::io::Cursor::new(Vec::new());
    cover.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, PathBuf)> = entries.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    files.sort();
    let extra = files.len().saturating_sub(KEEP_THUMBNAILS);
    for (_, path) in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(path);
    }
}

async fn read_media(session: &Session, id: &str) -> Option<TrackMeta> {
    let media = wait(session.TryGetMediaPropertiesAsync()).await?;
    let mut track = parse_media(&media, id)?;
    let spotify = is_spotify(id);
    let art = tokio::task::spawn_blocking(move || {
        let bytes = thumbnail_bytes(&media)?;
        store_thumbnail(&crate::config::cache_dir().join(THUMBNAILS), bytes, spotify)
    });
    track.art_url = tokio::time::timeout(CALL_TIMEOUT, art).await.ok().and_then(|r| r.ok()).flatten();
    Some(track)
}

impl Player {
    fn refresh_playback(&mut self) -> bool {
        match read_playback(&self.session, self.playback.status) {
            Ok(fresh) => {
                self.info.status = fresh.status;
                let changed = fresh != self.playback;
                self.playback = fresh;
                changed
            }
            Err(_) => false,
        }
    }

    fn position(&mut self, now: Instant) -> f64 {
        let timeline = read_timeline(&self.session);
        if let (Some(t), Some(track)) = (&timeline, self.memory.track.as_mut())
            && t.length.is_some()
        {
            track.length = t.length;
        }
        self.memory.meter.read(timeline.as_ref(), self.playback.status == Status::Playing, self.playback.rate, now)
    }

    async fn refresh_media(&mut self) -> bool {
        let fresh = read_media(&self.session, &self.info.bus).await;
        let timeline = read_timeline(&self.session);
        let old = self.memory.track.take();
        let same = matches!((&old, &fresh), (Some(a), Some(b)) if a.identity_key() == b.identity_key());
        if old.is_some() && fresh.is_some() && !same {
            self.memory.meter.new_track(timeline.as_ref(), Instant::now());
        }
        self.memory.track = fresh.map(|mut t| {
            t.length = timeline.and_then(|t| t.length);
            if same && t.art_url.is_none() {
                t.art_url = old.as_ref().and_then(|o| o.art_url.clone());
            }
            t
        });
        self.info.now_playing = self.memory.track.as_ref().map(|t| if t.artists.is_empty() { t.title.clone() } else { format!("{} — {}", t.title, t.artists.join(", ")) });
        self.memory.track != old
    }

    fn snapshot(&mut self) -> Snapshot {
        let now = Instant::now();
        let position = self.position(now);
        Snapshot {
            player: self.info.clone(),
            track: self.memory.track.clone(),
            status: self.playback.status,
            rate: self.playback.rate,
            position,
            sampled_at: now,
            caps: self.playback.caps,
            shuffle: self.playback.shuffle,
            repeat: self.playback.repeat,
            volume: None,
        }
    }
}

#[derive(Default)]
struct Names(HashMap<String, (String, String)>);

impl Names {
    async fn of(&mut self, id: &str) -> (String, String) {
        if let Some(found) = self.0.get(id) {
            return found.clone();
        }
        let key = id.to_string();
        let shown = tokio::task::spawn_blocking(move || crate::win::app_name(&key)).await.ok().flatten();
        let process = super::meter::process_name(id);
        let hashed = id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit());
        let names = match shown {
            Some(shown) if hashed => (shown.clone(), shown.to_lowercase()),
            Some(shown) => (shown, process),
            None => (super::meter::capitalized(&process), process),
        };
        self.0.insert(id.to_string(), names.clone());
        names
    }
}

fn list(manager: &Manager) -> Vec<(String, Session)> {
    let sessions = match manager.GetSessions() {
        Ok(sessions) => sessions,
        Err(e) => {
            log::warn!("the media controls didn't list their players: {e}");
            return Vec::new();
        }
    };
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<(String, Session)> = sessions
        .into_iter()
        .filter_map(|s| Some((text(s.SourceAppUserModelId())?, s)))
        .map(|(id, s)| {
            let n = seen.entry(id.clone()).or_default();
            *n += 1;
            (if *n > 1 { format!("{id}#{n}") } else { id }, s)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

async fn track_sessions(manager: &Manager, old: Vec<Player>, names: &mut Names, tx: &Events) -> Vec<Player> {
    let mut memories: HashMap<String, (Memory, Playback)> = old
        .into_iter()
        .map(|mut p| (p.info.bus.clone(), (std::mem::take(&mut p.memory), p.playback.clone())))
        .collect();
    let mut out = Vec::new();
    for (bus, session) in list(manager) {
        let known = memories.remove(&bus);
        let before = known.as_ref().map_or(Status::Paused, |(_, p)| p.status);
        let Ok(playback) = read_playback(&session, before) else { continue };
        let (identity, process) = names.of(bus.split('#').next().unwrap_or(&bus)).await;
        let tokens = subscribe(&session, &bus, tx);
        let mut player = Player {
            info: PlayerInfo {
                bus,
                identity,
                process: Some(process),
                pid: None,
                desktop_entry: None,
                status: playback.status,
                now_playing: None,
            },
            session,
            tokens,
            playback,
            memory: known.map(|(m, _)| m).unwrap_or_default(),
        };
        player.refresh_media().await;
        out.push(player);
    }
    out
}

fn infos(players: &[Player]) -> Vec<PlayerInfo> {
    players.iter().map(|p| p.info.clone()).collect()
}

fn find<'a>(players: &'a mut [Player], bus: Option<&str>) -> Option<&'a mut Player> {
    players.iter_mut().find(|p| Some(p.info.bus.as_str()) == bus)
}

pub async fn run(mut cfg: PlayerConfig, mut commands: mpsc::UnboundedReceiver<PlayerCommand>, out: mpsc::UnboundedSender<PlayerEvent>) {
    loop {
        match wait(Manager::RequestAsync()).await {
            Some(manager) => {
                log::info!("connected to the Windows media controls");
                if follow(&manager, &mut cfg, &mut commands, &out).await.is_none() {
                    return;
                }
            }
            None => {
                let _ = out.send(PlayerEvent::Error("Windows' media controls don't answer".into()));
            }
        }
        if out.is_closed() {
            return;
        }
        tokio::time::sleep(RETRY).await;
    }
}

async fn follow(manager: &Manager, cfg: &mut PlayerConfig, commands: &mut mpsc::UnboundedReceiver<PlayerCommand>, out: &mpsc::UnboundedSender<PlayerEvent>) -> Option<()> {
    let (tx, mut events) = mpsc::unbounded_channel();
    let sessions = tx.clone();
    let token = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = sessions.send(Event::Sessions);
        Ok(())
    }));
    let result = watch(manager, cfg, commands, out, &tx, &mut events).await;
    if let Ok(token) = token {
        let _ = manager.RemoveSessionsChanged(token);
    }
    result
}

async fn watch(
    manager: &Manager,
    cfg: &mut PlayerConfig,
    commands: &mut mpsc::UnboundedReceiver<PlayerCommand>,
    out: &mpsc::UnboundedSender<PlayerEvent>,
    tx: &Events,
    events: &mut mpsc::UnboundedReceiver<Event>,
) -> Option<()> {
    let mut names = Names::default();
    let mut players = track_sessions(manager, Vec::new(), &mut names, tx).await;
    let mut shown = infos(&players);
    let _ = out.send(PlayerEvent::Players(shown.clone()));
    let mut selected: Option<String> = None;
    let mut reselect = true;
    let mut settle_at: Option<Instant> = None;
    let mut media_at: Option<Instant> = None;
    let mut media: BTreeSet<String> = BTreeSet::new();
    let mut next_poll = Instant::now();
    let mut rescan = tokio::time::interval(RESCAN);
    rescan.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        let fresh = infos(&players);
        if fresh != shown {
            shown = fresh;
            let _ = out.send(PlayerEvent::Players(shown.clone()));
        }
        if reselect && (settle_at.is_none() || selected.is_none()) {
            reselect = false;
            settle_at = None;
            let target = choose(&shown, cfg, selected.as_deref()).map(|p| p.bus.clone());
            if target != selected {
                selected = target;
                let snapshot = find(&mut players, selected.as_deref()).map(Player::snapshot);
                let _ = out.send(PlayerEvent::Active(snapshot));
                next_poll = Instant::now();
            }
        }
        if out.is_closed() {
            return None;
        }

        tokio::select! {
            event = events.recv() => match event? {
                Event::Sessions => {
                    players = track_sessions(manager, players, &mut names, tx).await;
                    if selected.is_some() && find(&mut players, selected.as_deref()).is_none() {
                        selected = None;
                        if choose(&infos(&players), cfg, None).is_none() {
                            let _ = out.send(PlayerEvent::Active(None));
                        }
                    }
                    reselect = true;
                }
                Event::Media(bus) => {
                    media.insert(bus);
                    media_at.get_or_insert_with(|| Instant::now() + MEDIA_SETTLE);
                }
                Event::Playback(bus) => {
                    let Some(p) = find(&mut players, Some(&bus)) else { continue };
                    let before = p.playback.status;
                    if !p.refresh_playback() {
                        continue;
                    }
                    let active = selected.as_deref() == Some(bus.as_str());
                    if active {
                        let _ = out.send(PlayerEvent::Active(Some(p.snapshot())));
                    }
                    if p.playback.status != before {
                        settle_at = match (active, before) {
                            (true, Status::Playing) => Some(Instant::now() + STOP_SETTLE),
                            (true, _) => None,
                            _ => settle_at,
                        };
                        reselect = true;
                    }
                }
                Event::Timeline(bus) => {
                    let active = selected.as_deref() == Some(bus.as_str());
                    let Some(p) = find(&mut players, Some(&bus)) else { continue };
                    let now = Instant::now();
                    let expected = p.memory.meter.expected(now);
                    let length = p.memory.track.as_ref().and_then(|t| t.length);
                    let position = p.position(now);
                    if !active {
                        continue;
                    }
                    if p.memory.track.as_ref().and_then(|t| t.length) != length {
                        let _ = out.send(PlayerEvent::Active(Some(p.snapshot())));
                    }
                    let seeked = (position - expected).abs() > SEEK_JUMP;
                    let _ = out.send(PlayerEvent::Position { position, at: now, seeked });
                }
            },
            _ = tokio::time::sleep_until(media_at.unwrap_or_else(Instant::now).into()), if media_at.is_some() => {
                media_at = None;
                for bus in std::mem::take(&mut media) {
                    let active = selected.as_deref() == Some(bus.as_str());
                    let Some(p) = find(&mut players, Some(&bus)) else { continue };
                    if p.refresh_media().await && active {
                        let _ = out.send(PlayerEvent::Active(Some(p.snapshot())));
                    }
                }
            }
            _ = tokio::time::sleep_until(settle_at.unwrap_or_else(Instant::now).into()), if settle_at.is_some() => {
                settle_at = None;
                reselect = true;
            }
            _ = rescan.tick() => {
                let current: Vec<String> = list(manager).into_iter().map(|(bus, _)| bus).collect();
                if !current.iter().eq(players.iter().map(|p| &p.info.bus)) {
                    let _ = tx.send(Event::Sessions);
                }
                for p in &mut players {
                    let before = p.playback.status;
                    if p.refresh_playback() {
                        reselect |= p.playback.status != before;
                        if selected.as_deref() == Some(p.info.bus.as_str()) {
                            let _ = out.send(PlayerEvent::Active(Some(p.snapshot())));
                        }
                    }
                }
            }
            _ = tokio::time::sleep_until(next_poll.into()) => {
                let now = Instant::now();
                next_poll = now + Duration::from_millis(cfg.poll_interval_ms.clamp(100, 5000));
                if let Some(p) = find(&mut players, selected.as_deref()) {
                    let position = p.position(now);
                    let _ = out.send(PlayerEvent::Position { position, at: now, seeked: false });
                }
            }
            command = commands.recv() => match command? {
                PlayerCommand::Reconfigure(fresh) => {
                    *cfg = fresh;
                    settle_at = None;
                    reselect = true;
                }
                command => {
                    if let Some(p) = find(&mut players, selected.as_deref())
                        && !control(p, command).await
                    {
                        let _ = out.send(PlayerEvent::Error(format!("{} didn't accept that", p.info.display_name())));
                    }
                }
            },
        }
    }
}

async fn control(player: &mut Player, command: PlayerCommand) -> bool {
    let session = player.session.clone();
    let seek = |secs: f64, start: f64| session.TryChangePlaybackPositionAsync(((secs.max(0.0) + start) * TICKS) as i64);
    let start = read_timeline(&session).map_or(0.0, |t| t.start);
    let operation = match command {
        PlayerCommand::PlayPause => session.TryTogglePlayPauseAsync(),
        PlayerCommand::Next => session.TrySkipNextAsync(),
        PlayerCommand::Previous => session.TrySkipPreviousAsync(),
        PlayerCommand::SeekBy(secs) => {
            let now = player.position(Instant::now());
            seek(now + secs, start)
        }
        PlayerCommand::SetPosition(secs) => seek(secs, start),
        PlayerCommand::SetShuffle(on) => session.TryChangeShuffleActiveAsync(on),
        PlayerCommand::SetRepeat(mode) => session.TryChangeAutoRepeatModeAsync(match mode {
            Repeat::Off => RepeatMode::None,
            Repeat::Playlist => RepeatMode::List,
            Repeat::Track => RepeatMode::Track,
        }),
        PlayerCommand::SetVolume(_) | PlayerCommand::Reconfigure(_) => return true,
    };
    wait(operation).await.unwrap_or(false)
}
