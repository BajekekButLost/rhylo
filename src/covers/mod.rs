pub mod apple;
pub mod hls;
pub mod own;
pub mod player;
pub mod store;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use store::{Found, Store};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub name: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    #[serde(flatten)]
    pub found: Found,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CoverChoice {
    Still,
    Apple(Offer),
    Own { id: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Subject {
    pub key: String,
    pub artists: Vec<String>,
    pub album: String,
    pub title: String,
}

impl Subject {
    pub fn of(track: &crate::player::TrackMeta) -> Option<Self> {
        let album = track.album.clone().filter(|a| !a.trim().is_empty())?;
        let mut artists: Vec<String> = track.album_artists.iter().chain(track.artists.iter()).filter(|a| !a.trim().is_empty()).cloned().collect();
        artists.dedup();
        let key = lookup_key(artists.first()?, &album);
        Some(Self {
            key,
            artists,
            album,
            title: track.title.clone(),
        })
    }

    pub fn artist(&self) -> &str {
        self.artists.first().map(String::as_str).unwrap_or_default()
    }

    pub fn term(&self) -> String {
        if squash(self.artist()) == "variousartists" {
            return edition_free(&self.album);
        }
        format!("{} {}", self.artist(), edition_free(&self.album))
    }
}

type Turns = HashMap<String, Arc<tokio::sync::Mutex<()>>>;

static TURNS: LazyLock<Mutex<Turns>> = LazyLock::new(Mutex::default);

async fn turn(key: &str) -> tokio::sync::OwnedMutexGuard<()> {
    let lock = match TURNS.lock() {
        Ok(mut turns) => {
            turns.retain(|_, l| Arc::strong_count(l) > 1);
            turns.entry(key.to_string()).or_default().clone()
        }
        Err(_) => Arc::default(),
    };
    lock.lock_owned().await
}

pub async fn lookup(client: &reqwest::Client, store: &Store, q: &apple::Query<'_>, missing_days: u32, keep: bool) -> anyhow::Result<Option<Found>> {
    let artist = q.artists.first().map(String::as_str).unwrap_or_default();
    let key = lookup_key(artist, q.album);
    let _turn = turn(&key).await;
    if let Some(saved) = store.get(&key, missing_days) {
        log::debug!("animated cover of “{}” (remembered): {}", q.album, describe(saved.as_ref()));
        return Ok(saved);
    }
    let found = apple::find(client, store, q).await?;
    log::info!("animated cover of “{}”: {}", q.album, describe(found.as_ref()));
    if keep {
        store.put(&key, found.as_ref());
    }
    Ok(found)
}

fn describe(found: Option<&Found>) -> String {
    match found {
        None => "none".into(),
        Some(f) => {
            let shape = match (&f.square, &f.tall) {
                (Some(_), Some(_)) => "square and tall",
                (Some(_), None) => "square",
                _ => "tall",
            };
            format!("{shape}, Apple album {}", f.album_id)
        }
    }
}

pub fn forget(store: &Store, artists: &[String], album: &str) {
    store.forget(&lookup_key(artists.first().map(String::as_str).unwrap_or_default(), album));
}

pub fn edition_free(album: &str) -> String {
    let mut current = album.trim().to_string();
    loop {
        let stripped = strip_once(&current);
        if stripped == current {
            break;
        }
        current = stripped;
    }
    if squash(&current).is_empty() { album.trim().to_string() } else { current.trim().to_string() }
}

fn strip_once(s: &str) -> String {
    let trimmed = s.trim_end();
    if let Some(close @ (')' | ']')) = trimmed.chars().last() {
        let open = if close == ')' { '(' } else { '[' };
        if let Some(at) = trimmed.rfind(open) {
            let note = &trimmed[at + 1..trimmed.len() - 1];
            if is_edition_note(note) {
                return trimmed[..at].trim_end().to_string();
            }
        }
    }
    for dash in [" - ", " – ", " — "] {
        if let Some(at) = trimmed.rfind(dash) {
            let note = &trimmed[at + dash.len()..];
            if !note.contains(['(', ')', '[', ']']) && is_edition_note(note) {
                return trimmed[..at].trim_end().to_string();
            }
        }
    }
    s.to_string()
}

const EDITION_WORDS: [&str; 21] = [
    "deluxe",
    "edition",
    "remaster",
    "remastered",
    "expanded",
    "anniversary",
    "bonus",
    "reissue",
    "ep",
    "single",
    "explicit",
    "clean",
    "complete",
    "collection",
    "version",
    "special",
    "extended",
    "platinum",
    "collector",
    "ultimate",
    "super",
];

pub fn is_edition_note(note: &str) -> bool {
    let words: Vec<String> = words(note);
    words.iter().any(|w| EDITION_WORDS.contains(&w.as_str())) && !words.iter().any(|w| w == "live")
}

pub fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub fn lookup_key(artist: &str, album: &str) -> String {
    format!("{}|{}", squash(artist), squash(&edition_free(album)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_edition_notes_only() {
        assert_eq!(edition_free("Plastic Beach (Deluxe Version)"), "Plastic Beach");
        assert_eq!(edition_free("Currents [Remastered] - EP"), "Currents");
        assert_eq!(edition_free("Time (Live)"), "Time (Live)");
        assert_eq!(edition_free("Alive 2007 - Live Deluxe Edition"), "Alive 2007 - Live Deluxe Edition");
        assert_eq!(edition_free("(Deluxe)"), "(Deluxe)");
        assert_eq!(edition_free("Folklore (Bonus Track Version)"), "Folklore");
    }

    #[tokio::test]
    #[ignore]
    async fn finds_motion_artwork_live() {
        let dir = std::env::temp_dir().join(format!("rhylo-covers-live-{}", std::process::id()));
        let store = Store::new(dir);
        let client = crate::providers::http_client();
        let artists = vec!["Gorillaz".to_string()];
        let found = lookup(&client, &store, &apple::Query { artists: &artists, album: "Plastic Beach (Deluxe Version)", title: "Rhinestone Eyes" }, 30, true).await.unwrap().unwrap();
        assert!(found.square.is_some() && found.tall.is_some());
        assert_eq!(store.get(&lookup_key("Gorillaz", "Plastic Beach"), 30), Some(Some(found)));
        let none = lookup(&client, &store, &apple::Query { artists: &artists, album: "An Album That Does Not Exist 9x", title: "Nope" }, 30, true).await.unwrap();
        assert!(none.is_none());
        let travis = vec!["Travis Scott".to_string()];
        for album in ["Grand Theft Auto VI: The Album", "Grand Theft Auto VI: The Album (Deluxe Edition)"] {
            let q = apple::Query {
                artists: &travis,
                album,
                title: "Burn This Shit Down",
            };
            let found = apple::find(&client, &store, &q).await.unwrap();
            assert_eq!(found.map(|f| f.album_id).as_deref(), Some("6812476961"), "{album}");
        }
        let credits = vec!["Travis Scott".to_string(), "Grand Theft Auto VI".to_string()];
        for album in ["Burn This Shit Down (from GTAVI: The Album)", "Burn This Shit Down (from GTAVI: The Album) - Single"] {
            let q = apple::Query {
                artists: &credits,
                album,
                title: "Burn This Shit Down (from GTAVI: The Album)",
            };
            let found = apple::find(&client, &store, &q).await.unwrap();
            assert_eq!(found.map(|f| f.album_id).as_deref(), Some("6812476961"), "{album}");
        }
        let jennie = vec!["JENNIE".to_string()];
        for title in ["twin", "Damn Right"] {
            let q = apple::Query {
                artists: &jennie,
                album: "Ruby (The Complete Collection)",
                title,
            };
            let found = apple::find(&client, &store, &q).await.unwrap().unwrap();
            assert!(["1795979743", "1800280826"].contains(&found.album_id.as_str()), "{title}: {}", found.album_id);
        }
        let wrong = apple::Query {
            artists: &travis,
            album: "Grand Theft Auto VI: The Album",
            title: "A Song That Is Not On It",
        };
        assert!(apple::find(&client, &store, &wrong).await.unwrap().is_none());
        store.clear().unwrap();
    }

    #[test]
    fn keys_ignore_case_and_punctuation() {
        assert_eq!(lookup_key("Gorillaz", "Plastic Beach (Deluxe Version)"), lookup_key("gorillaz", "plastic beach"));
        assert_ne!(lookup_key("Gorillaz", "Plastic Beach"), lookup_key("Gorillaz", "Demon Days"));
    }
}
