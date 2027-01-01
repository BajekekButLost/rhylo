use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::state_file;
use crate::covers::CoverChoice;
use crate::providers::Candidate;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnboardingStatus {
    #[default]
    Unknown,
    Started,
    Done,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub choices: HashMap<String, Candidate>,
    pub offsets: HashMap<String, i64>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub covers: HashMap<String, CoverChoice>,
    pub onboarding: OnboardingStatus,
    pub tour: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<[u32; 2]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_update: Option<String>,
    #[serde(skip)]
    pub read_only: bool,
}

impl State {
    pub fn path() -> PathBuf {
        state_file()
    }

    pub fn load() -> Self {
        let path = Self::path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    log::warn!("could not read {}: {e}", path.display());
                }
                return Self::default();
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("{} has a mistake and is ignored: {e}", path.display());
            Self::default()
        })
    }

    pub fn stamp() -> Option<(std::time::SystemTime, u64)> {
        let meta = fs::metadata(Self::path()).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    pub fn save(&self) {
        if self.read_only {
            return;
        }
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self)
            && let Err(e) = fs::write(&path, text)
        {
            log::error!("could not save {}: {e}", path.display());
        }
    }

    pub fn offset_for(&self, key: &str) -> i64 {
        self.offsets.get(key).copied().unwrap_or(0)
    }

    pub fn set_offset(&mut self, key: &str, ms: i64) {
        if ms == 0 {
            self.offsets.remove(key);
        } else {
            self.offsets.insert(key.to_string(), ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::covers::Offer;
    use crate::covers::store::Found;

    #[test]
    fn remembers_covers_per_album() {
        let mut state = State::default();
        assert!(!serde_json::to_string(&state).unwrap().contains("covers"));
        let offer = Offer {
            name: "Plastic Beach".into(),
            artist: "Gorillaz".into(),
            year: None,
            poster: None,
            found: Found {
                album_id: "850569437".into(),
                square: Some("https://x/sq.m3u8".into()),
                tall: None,
            },
        };
        state.covers.insert("a|b".into(), CoverChoice::Apple(offer));
        state.covers.insert("c|d".into(), CoverChoice::Own { id: "1f".into() });
        state.covers.insert("e|f".into(), CoverChoice::Still);
        let back: State = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        assert_eq!(back.covers, state.covers);
    }
}
