use std::collections::HashMap;
use std::pin::Pin;
use std::time::{Duration, Instant};

use futures::{Stream, StreamExt, stream};
use tokio::sync::mpsc;
use zbus::fdo::{DBusProxy, PropertiesProxy};
use zbus::names::BusName;
use zbus::proxy::CacheProperties;
use zbus::{Connection, ObjectPath, OwnedVariant, Variant, proxy};

use super::{
    BUS_PREFIX, Capabilities, MediaKind, PlayerCommand, PlayerEvent, PlayerInfo, Repeat, Snapshot, Status, TrackMeta, choose,
    spotify_id_from,
};
use crate::config::PlayerConfig;

#[proxy(interface = "org.mpris.MediaPlayer2.Player", default_path = "/org/mpris/MediaPlayer2")]
trait Player {
    fn play_pause(&self) -> zbus::Result<()>;
    fn next(&self) -> zbus::Result<()>;
    fn previous(&self) -> zbus::Result<()>;
    fn seek(&self, offset: i64) -> zbus::Result<()>;
    fn set_position(&self, track_id: &ObjectPath<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn metadata(&self) -> zbus::Result<HashMap<String, OwnedVariant>>;
    #[zbus(property)]
    fn playback_status(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn position(&self) -> zbus::Result<i64>;
    #[zbus(property)]
    fn rate(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn can_control(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn can_seek(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn can_go_next(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn can_go_previous(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn can_play(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn can_pause(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn shuffle(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn set_shuffle(&self, value: bool) -> zbus::Result<()>;
    #[zbus(property)]
    fn loop_status(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn set_loop_status(&self, value: &str) -> zbus::Result<()>;
    #[zbus(property)]
    fn volume(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn set_volume(&self, value: f64) -> zbus::Result<()>;

    #[zbus(signal)]
    fn seeked(&self, position: i64) -> zbus::Result<()>;
}

#[proxy(interface = "org.mpris.MediaPlayer2", default_path = "/org/mpris/MediaPlayer2")]
trait MediaPlayer2 {
    #[zbus(property)]
    fn identity(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn desktop_entry(&self) -> zbus::Result<String>;
}

const BURST_INTERVAL: Duration = Duration::from_millis(100);
const BURST_LENGTH: Duration = Duration::from_millis(3500);
const POLL_SPREAD: f64 = 0.618_033_988_749_895;
const STOP_SETTLE: Duration = Duration::from_millis(1200);
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
const DESCRIBE_TIMEOUT: Duration = Duration::from_millis(300);
const SLOW_RETRY: Duration = Duration::from_secs(10);

enum SelEvent {
    Changed,
    Volume(f64),
    Seeked(i64),
}

fn properties_event(signal: &zbus::fdo::PropertiesChanged) -> SelEvent {
    let Ok(args) = signal.args() else { return SelEvent::Changed };
    let changed = args.changed_properties();
    let volume_only = args.invalidated_properties().is_empty() && changed.len() == 1;
    match changed.get("Volume").and_then(num_of) {
        Some(volume) if volume_only && volume.is_finite() => SelEvent::Volume(volume.clamp(0.0, 1.0)),
        _ => SelEvent::Changed,
    }
}

type SelStream = Pin<Box<dyn Stream<Item = SelEvent> + Send>>;

struct Selected {
    bus: String,
    player: PlayerProxy<'static>,
    track_id: Option<String>,
    last: Option<Snapshot>,
}

fn str_of(v: &Variant<'_>) -> Option<String> {
    match v {
        Variant::Str(s) => Some(s.to_string()),
        Variant::ObjectPath(p) => Some(p.as_str().to_string()),
        Variant::Variant(inner) => str_of(inner),
        _ => None,
    }
}

fn strs_of(v: &Variant<'_>) -> Vec<String> {
    match v {
        Variant::Array(a) => a.inner().iter().filter_map(str_of).collect(),
        Variant::Variant(inner) => strs_of(inner),
        other => str_of(other).into_iter().collect(),
    }
}

fn num_of(v: &Variant<'_>) -> Option<f64> {
    match v {
        Variant::I64(n) => Some(*n as f64),
        Variant::U64(n) => Some(*n as f64),
        Variant::I32(n) => Some(*n as f64),
        Variant::U32(n) => Some(*n as f64),
        Variant::I16(n) => Some(*n as f64),
        Variant::U16(n) => Some(*n as f64),
        Variant::U8(n) => Some(*n as f64),
        Variant::F64(n) => Some(*n),
        Variant::Variant(inner) => num_of(inner),
        _ => None,
    }
}

fn parse_meta(map: &HashMap<String, OwnedVariant>) -> Option<TrackMeta> {
    let get = |k: &str| map.get(k).map(|v| &**v);
    let title = get("xesam:title").and_then(str_of).unwrap_or_default();
    let url = get("xesam:url").and_then(str_of).filter(|s| !s.is_empty());
    let track_id = get("mpris:trackid").and_then(str_of);
    if title.trim().is_empty() && url.is_none() {
        return None;
    }
    let (spotify_id, kind) = spotify_id_from(url.as_deref(), track_id.as_deref());
    let isrc = map
        .iter()
        .find(|(k, _)| k.to_lowercase().ends_with("isrc"))
        .and_then(|(_, v)| str_of(v))
        .filter(|s| s.len() == 12);
    let length = get("mpris:length").and_then(num_of).map(|us| us / 1_000_000.0).filter(|l| *l > 0.0);
    Some(TrackMeta {
        title,
        artists: get("xesam:artist").map(strs_of).unwrap_or_default(),
        album: get("xesam:album").and_then(str_of).filter(|s| !s.is_empty()),
        album_artists: get("xesam:albumArtist").map(strs_of).unwrap_or_default(),
        length,
        track_id,
        url,
        art_url: get("mpris:artUrl").and_then(str_of).filter(|s| !s.is_empty()),
        spotify_id,
        isrc,
        track_number: get("xesam:trackNumber").and_then(num_of).map(|n| n as i64),
        disc_number: get("xesam:discNumber").and_then(num_of).map(|n| n as i64),
        kind: kind.or(Some(MediaKind::Track)),
    })
}

fn process_name(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

async fn player_proxy(conn: &Connection, bus: &str) -> zbus::Result<PlayerProxy<'static>> {
    PlayerProxy::builder(conn)
        .destination(bus.to_string())
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn describe(conn: &Connection, dbus: &DBusProxy<'_>, bus: &str) -> Option<PlayerInfo> {
    let name = BusName::try_from(bus).ok()?;
    let pid = dbus.get_connection_unix_process_id(name).await.ok();
    let mp = MediaPlayer2Proxy::builder(conn)
        .destination(bus.to_string())
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok();
    let (identity, desktop_entry) = match &mp {
        Some(mp) => (
            mp.identity().await.unwrap_or_default(),
            mp.desktop_entry().await.ok().filter(|s| !s.is_empty()),
        ),
        None => (String::new(), None),
    };
    let player = player_proxy(conn, bus).await.ok()?;
    let status = Status::parse(&player.playback_status().await.unwrap_or_default());
    let now_playing = player.metadata().await.ok().as_ref().and_then(parse_meta).map(|m| {
        if m.artists.is_empty() {
            m.title
        } else {
            format!("{} — {}", m.title, m.artists.join(", "))
        }
    });
    Some(PlayerInfo {
        bus: bus.to_string(),
        identity,
        process: pid.and_then(process_name),
        pid,
        desktop_entry,
        status,
        now_playing,
    })
}

async fn scan(conn: &Connection, dbus: &DBusProxy<'_>, previous: &[PlayerInfo], slow: &mut HashMap<String, Instant>) -> Vec<PlayerInfo> {
    let names = dbus.list_names().await.unwrap_or_else(|e| {
        log::warn!("the session bus didn't list its names: {e}");
        Default::default()
    });
    let buses: Vec<String> = names.iter().map(|n| n.to_string()).filter(|n| n.starts_with(BUS_PREFIX)).collect();
    let now = Instant::now();
    slow.retain(|bus, until| *until > now && buses.contains(bus));
    let described = futures::future::join_all(
        buses
            .iter()
            .filter(|bus| !slow.contains_key(*bus))
            .map(|bus| async move { (bus, tokio::time::timeout(DESCRIBE_TIMEOUT, describe(conn, dbus, bus)).await) }),
    )
    .await;
    let mut out = Vec::new();
    for (bus, result) in described {
        match result {
            Ok(info) => out.extend(info),
            Err(_) => {
                log::debug!("{bus} didn't answer within {} ms, asking again in {} s", DESCRIBE_TIMEOUT.as_millis(), SLOW_RETRY.as_secs());
                slow.insert(bus.clone(), now + SLOW_RETRY);
            }
        }
    }
    out.extend(
        previous
            .iter()
            .filter(|p| slow.contains_key(&p.bus) && !out.iter().any(|o| o.bus == p.bus))
            .cloned()
            .collect::<Vec<_>>(),
    );
    out.sort_by(|a, b| a.bus.cmp(&b.bus));
    out
}

fn answered<T>(bus: &str, what: &str, result: zbus::Result<T>) -> Option<T> {
    result.inspect_err(|e| log::debug!("{bus} gave no {what}: {e}")).ok()
}

async fn snapshot(player: &PlayerProxy<'_>, info: &PlayerInfo) -> Snapshot {
    let track = answered(&info.bus, "metadata", player.metadata().await).as_ref().and_then(parse_meta);
    let status = Status::parse(&answered(&info.bus, "status", player.playback_status().await).unwrap_or_default());
    let rate = player.rate().await.unwrap_or(1.0);
    let before = Instant::now();
    let position = answered(&info.bus, "position", player.position().await).unwrap_or(0) as f64 / 1_000_000.0;
    let after = Instant::now();
    let sampled_at = before + (after - before) / 2;
    let caps = Capabilities {
        can_control: player.can_control().await.unwrap_or(false),
        can_seek: player.can_seek().await.unwrap_or(false),
        can_go_next: player.can_go_next().await.unwrap_or(false),
        can_go_previous: player.can_go_previous().await.unwrap_or(false),
        can_play: player.can_play().await.unwrap_or(false),
        can_pause: player.can_pause().await.unwrap_or(false),
    };
    let mut info = info.clone();
    info.status = status;
    Snapshot {
        player: info,
        track,
        status,
        rate: if rate > 0.0 { rate } else { 1.0 },
        position: position.max(0.0),
        sampled_at,
        caps,
        shuffle: player.shuffle().await.ok(),
        repeat: player.loop_status().await.ok().as_deref().and_then(Repeat::parse),
        volume: player.volume().await.ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0)),
    }
}

fn status_change(msg: &zbus::Message) -> Option<(String, Status)> {
    let sender = msg.header().sender()?.to_string();
    let signal = zbus::fdo::PropertiesChanged::from_message(msg.clone())?;
    let args = signal.args().ok()?;
    let status = args.changed_properties().get("PlaybackStatus").and_then(str_of)?;
    Some((sender, Status::parse(&status)))
}

async fn owners_of(dbus: &DBusProxy<'_>, players: &[PlayerInfo]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for p in players {
        if let Ok(name) = BusName::try_from(p.bus.as_str())
            && let Ok(owner) = dbus.get_name_owner(name).await
        {
            out.insert(owner.to_string(), p.bus.clone());
        }
    }
    out
}

async fn watch(conn: &Connection, bus: &str) -> zbus::Result<(PlayerProxy<'static>, SelStream)> {
    let player = player_proxy(conn, bus).await?;
    let props = PropertiesProxy::builder(conn)
        .destination(bus.to_string())
        .path("/org/mpris/MediaPlayer2")
        .build()
        .await?;
    let changed = props.receive_properties_changed().await?.map(|signal| properties_event(&signal));
    let seeked = player
        .receive_seeked()
        .await?
        .filter_map(|s| async move { s.args().ok().map(|a| SelEvent::Seeked(*a.position())) });
    Ok((player, Box::pin(stream::select(changed, seeked))))
}

pub async fn run(
    mut cfg: PlayerConfig,
    mut cmd_rx: mpsc::UnboundedReceiver<PlayerCommand>,
    ev_tx: mpsc::UnboundedSender<PlayerEvent>,
) {
    loop {
        match zbus::connection::Builder::session().method_timeout(CALL_TIMEOUT).build().await {
            Ok(conn) => {
                log::info!("connected to the session bus");
                if let Err(e) = run_conn(&conn, &mut cfg, &mut cmd_rx, &ev_tx).await {
                    let _ = ev_tx.send(PlayerEvent::Error(format!("media bus: {e}")));
                }
            }
            Err(e) => {
                let _ = ev_tx.send(PlayerEvent::Error(format!("cannot reach the session bus: {e}")));
            }
        }
        if ev_tx.is_closed() {
            return;
        }
        log::debug!("connecting to the session bus again in 3 s");
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

async fn run_conn(
    conn: &Connection,
    cfg: &mut PlayerConfig,
    cmd_rx: &mut mpsc::UnboundedReceiver<PlayerCommand>,
    ev_tx: &mpsc::UnboundedSender<PlayerEvent>,
) -> zbus::Result<()> {
    let dbus = DBusProxy::new(conn).await?;
    let mut owners = dbus.receive_name_owner_changed().await?;
    let status_rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .path("/org/mpris/MediaPlayer2")
        .arg(0, "org.mpris.MediaPlayer2.Player")
        .build()?;
    let mut statuses = zbus::MessageStream::for_match_rule(status_rule, conn, None).await?;
    let mut bus_of: HashMap<String, String> = HashMap::new();
    let mut slow = HashMap::new();
    let mut players = scan(conn, &dbus, &[], &mut slow).await;
    let _ = ev_tx.send(PlayerEvent::Players(players.clone()));
    let mut selected: Option<Selected> = None;
    let mut sel_stream: SelStream = Box::pin(stream::pending());
    let mut next_poll = Instant::now();
    let mut poll_phase = 0.0;
    let mut burst_until = Instant::now() + BURST_LENGTH;
    let mut rescan = tokio::time::interval(Duration::from_secs(2));
    rescan.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut need_reselect = true;
    let mut settle_at: Option<Instant> = None;

    loop {
        if need_reselect && (settle_at.is_none() || selected.is_none()) {
            need_reselect = false;
            settle_at = None;
            let current = selected.as_ref().map(|s| s.bus.clone());
            let target = choose(&players, cfg, current.as_deref()).cloned();
            if target.as_ref().map(|t| &t.bus) != current.as_ref() {
                selected = None;
                sel_stream = Box::pin(stream::pending());
                match target {
                    Some(info) => match watch(conn, &info.bus).await {
                        Ok((player, s)) => {
                            let snap = snapshot(&player, &info).await;
                            let track_id = snap.track.as_ref().and_then(|t| t.track_id.clone());
                            let _ = ev_tx.send(PlayerEvent::Active(Some(snap.clone())));
                            selected = Some(Selected {
                                bus: info.bus.clone(),
                                player,
                                track_id,
                                last: Some(snap),
                            });
                            sel_stream = s;
                            burst_until = Instant::now() + BURST_LENGTH;
                            next_poll = Instant::now();
                        }
                        Err(e) => {
                            let _ = ev_tx.send(PlayerEvent::Error(format!("cannot watch {}: {e}", info.bus)));
                            let _ = ev_tx.send(PlayerEvent::Active(None));
                        }
                    },
                    None => {
                        let _ = ev_tx.send(PlayerEvent::Active(None));
                    }
                }
            }
        }

        tokio::select! {
            sig = owners.next() => {
                let Some(sig) = sig else { return Ok(()) };
                if let Ok(args) = sig.args()
                    && args.name().as_str().starts_with(BUS_PREFIX)
                {
                    bus_of.clear();
                    players = scan(conn, &dbus, &players, &mut slow).await;
                    let _ = ev_tx.send(PlayerEvent::Players(players.clone()));
                    if selected.as_ref().is_some_and(|s| !players.iter().any(|p| p.bus == s.bus)) {
                        selected = None;
                        sel_stream = Box::pin(stream::pending());
                    }
                    need_reselect = true;
                }
            }
            msg = statuses.next() => {
                let Some(msg) = msg else { return Ok(()) };
                let Some((sender, status)) = msg.ok().as_ref().and_then(status_change) else { continue };
                if !bus_of.contains_key(&sender) {
                    bus_of = owners_of(&dbus, &players).await;
                }
                if let Some(bus) = bus_of.get(&sender)
                    && selected.as_ref().is_none_or(|s| &s.bus != bus)
                    && let Some(p) = players.iter_mut().find(|p| &p.bus == bus)
                    && p.status != status
                {
                    p.status = status;
                    let _ = ev_tx.send(PlayerEvent::Players(players.clone()));
                    need_reselect = true;
                }
            }
            _ = tokio::time::sleep_until(settle_at.unwrap_or_else(Instant::now).into()), if settle_at.is_some() => {
                settle_at = None;
                players = scan(conn, &dbus, &players, &mut slow).await;
                let _ = ev_tx.send(PlayerEvent::Players(players.clone()));
                need_reselect = true;
            }
            _ = rescan.tick() => {
                let fresh = scan(conn, &dbus, &players, &mut slow).await;
                let statuses_changed = fresh.len() != players.len()
                    || fresh.iter().zip(players.iter()).any(|(a, b)| a.bus != b.bus || a.status != b.status);
                if fresh != players {
                    players = fresh;
                    let _ = ev_tx.send(PlayerEvent::Players(players.clone()));
                }
                if statuses_changed {
                    need_reselect = true;
                }
            }
            _ = tokio::time::sleep_until(next_poll.into()) => {
                let now = Instant::now();
                let interval = if now < burst_until {
                    BURST_INTERVAL
                } else {
                    Duration::from_millis(cfg.poll_interval_ms.clamp(100, 5000))
                };
                poll_phase = (poll_phase + POLL_SPREAD) % 1.0;
                next_poll = now + interval.mul_f64(0.5 + poll_phase);
                if let Some(sel) = selected.as_ref() {
                    let before = Instant::now();
                    if let Some(us) = answered(&sel.bus, "position", sel.player.position().await) {
                        let after = Instant::now();
                        let _ = ev_tx.send(PlayerEvent::Position {
                            position: (us as f64 / 1_000_000.0).max(0.0),
                            at: before + (after - before) / 2,
                            seeked: false,
                        });
                    }
                }
            }
            ev = sel_stream.next() => {
                match ev {
                    Some(SelEvent::Changed) => {
                        if let Some(sel) = selected.as_mut() {
                            let info = players.iter().find(|p| p.bus == sel.bus).cloned().unwrap_or_else(|| PlayerInfo {
                                bus: sel.bus.clone(),
                                identity: String::new(),
                                process: None,
                                pid: None,
                                desktop_entry: None,
                                status: Status::Stopped,
                                now_playing: None,
                            });
                            let snap = snapshot(&sel.player, &info).await;
                            sel.track_id = snap.track.as_ref().and_then(|t| t.track_id.clone());
                            let was = players.iter().find(|p| p.bus == sel.bus).map(|p| p.status);
                            if was.is_some_and(|s| s != snap.status) {
                                if was == Some(Status::Playing) {
                                    settle_at = Some(Instant::now() + STOP_SETTLE);
                                } else {
                                    settle_at = None;
                                    players = scan(conn, &dbus, &players, &mut slow).await;
                                }
                                if let Some(p) = players.iter_mut().find(|p| p.bus == sel.bus) {
                                    p.status = snap.status;
                                }
                                let _ = ev_tx.send(PlayerEvent::Players(players.clone()));
                                need_reselect = true;
                            }
                            sel.last = Some(snap.clone());
                            let _ = ev_tx.send(PlayerEvent::Active(Some(snap)));
                            burst_until = Instant::now() + BURST_LENGTH;
                            next_poll = Instant::now();
                        }
                    }
                    Some(SelEvent::Volume(volume)) => {
                        if let Some(sel) = selected.as_mut() {
                            if let Some(last) = sel.last.as_mut() {
                                last.volume = Some(volume);
                            }
                            let _ = ev_tx.send(PlayerEvent::Volume(volume));
                        }
                    }
                    Some(SelEvent::Seeked(us)) => {
                        let _ = ev_tx.send(PlayerEvent::Position {
                            position: (us as f64 / 1_000_000.0).max(0.0),
                            at: Instant::now(),
                            seeked: true,
                        });
                        burst_until = Instant::now() + BURST_LENGTH;
                        next_poll = Instant::now() + BURST_INTERVAL;
                    }
                    None => {
                        selected = None;
                        sel_stream = Box::pin(stream::pending());
                        need_reselect = true;
                    }
                }
            }
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else { return Ok(()) };
                match cmd {
                    PlayerCommand::Reconfigure(new_cfg) => {
                        *cfg = new_cfg;
                        next_poll = Instant::now();
                        let current = selected.as_ref().map(|s| s.bus.clone());
                        if choose(&players, cfg, current.as_deref()).map(|p| p.bus.clone()) != current {
                            selected = None;
                            sel_stream = Box::pin(stream::pending());
                        }
                        need_reselect = true;
                    }
                    other => {
                        if let Some(sel) = selected.as_ref() {
                            log::debug!("sending {other:?} to {}", sel.bus);
                            let result = control(sel, other).await;
                            if let Err(e) = result {
                                let _ = ev_tx.send(PlayerEvent::Error(format!("control failed: {e}")));
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn control(sel: &Selected, cmd: PlayerCommand) -> zbus::Result<()> {
    match cmd {
        PlayerCommand::PlayPause => sel.player.play_pause().await,
        PlayerCommand::Next => sel.player.next().await,
        PlayerCommand::Previous => sel.player.previous().await,
        PlayerCommand::SeekBy(secs) => sel.player.seek((secs * 1_000_000.0) as i64).await,
        PlayerCommand::SetPosition(secs) => {
            let target = (secs.max(0.0) * 1_000_000.0) as i64;
            match sel.track_id.as_deref().and_then(|t| ObjectPath::try_from(t).ok()) {
                Some(path) => sel.player.set_position(&path, target).await,
                None => {
                    let current = sel.player.position().await.unwrap_or(0);
                    sel.player.seek(target - current).await
                }
            }
        }
        PlayerCommand::SetShuffle(on) => sel.player.set_shuffle(on).await,
        PlayerCommand::SetRepeat(mode) => sel.player.set_loop_status(mode.as_str()).await,
        PlayerCommand::SetVolume(v) => sel.player.set_volume(v.clamp(0.0, 1.0)).await,
        PlayerCommand::Reconfigure(_) => Ok(()),
    }
}
