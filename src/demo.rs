use std::time::Instant;

use crate::player::{Capabilities, PlayerInfo, Snapshot, Status, TrackMeta};
use crate::providers::resolve::Resolution;

pub const ART_URL: &str = "rhylo-demo:cover";
pub const BUS: &str = "rhylo.demo";
const COVER: &[u8] = include_bytes!("../assets/demo/cover.webp");
const TITLE: &str = "That's What I Like";
const ARTIST: &str = "Bruno Mars";
const ALBUM: &str = "24K Magic";
const LENGTH: f64 = 206.693;
const SPOTIFY_ID: &str = "0KKkJNfGyhkQ5aFogxQAPU";

pub fn cover() -> &'static [u8] {
    COVER
}

pub fn length() -> f64 {
    LENGTH
}

pub fn track() -> TrackMeta {
    TrackMeta {
        title: TITLE.into(),
        artists: vec![ARTIST.into()],
        album: Some(ALBUM.into()),
        album_artists: vec![ARTIST.into()],
        length: Some(LENGTH),
        track_id: Some(format!("spotify:track:{SPOTIFY_ID}")),
        url: Some(format!("https://open.spotify.com/track/{SPOTIFY_ID}")),
        art_url: Some(ART_URL.into()),
        spotify_id: Some(SPOTIFY_ID.into()),
        isrc: None,
        track_number: None,
        disc_number: None,
        kind: None,
    }
}

pub fn snapshot(playing: bool, position: f64) -> Snapshot {
    let status = if playing { Status::Playing } else { Status::Paused };
    Snapshot {
        player: PlayerInfo {
            bus: BUS.into(),
            identity: "Demo song".into(),
            process: None,
            pid: None,
            desktop_entry: None,
            status,
            now_playing: None,
        },
        track: Some(track()),
        status,
        rate: 1.0,
        position,
        sampled_at: Instant::now(),
        caps: Capabilities {
            can_control: true,
            can_seek: true,
            can_go_next: false,
            can_go_previous: true,
            can_play: true,
            can_pause: true,
        },
        shuffle: None,
        repeat: None,
        volume: None,
    }
}

pub enum Lyrics {
    Pending,
    Ready(Box<Resolution>),
    Missing,
}

pub struct Demo {
    pub lyrics: Lyrics,
    pub held: Option<Snapshot>,
}

impl Demo {
    pub fn new(held: Option<Snapshot>) -> Self {
        Self { lyrics: Lyrics::Pending, held }
    }
}
