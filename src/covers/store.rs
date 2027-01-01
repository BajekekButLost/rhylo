use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::providers::cache::fnv;

pub const DIR: &str = "covers";
const STALE_PART: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub album_id: String,
    pub square: Option<String>,
    pub tall: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VideoMeta {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    #[serde(default)]
    pub frames: u64,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    saved_at: u64,
    found: Option<Found>,
    #[serde(default)]
    matcher: u32,
}

const MATCHER: u32 = 4;

#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Default for Store {
    fn default() -> Self {
        Self::new(crate::config::cache_dir().join(DIR))
    }
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn lookup_path(&self, key: &str) -> PathBuf {
        self.dir.join("lookup").join(format!("{}.json", fnv(key)))
    }

    pub fn video_path(&self, stream: &str) -> PathBuf {
        self.dir.join("videos").join(format!("{}.mp4", fnv(stream)))
    }

    pub fn token_path(&self) -> PathBuf {
        self.dir.join("token")
    }

    pub fn get(&self, key: &str, missing_days: u32) -> Option<Option<Found>> {
        let text = fs::read_to_string(self.lookup_path(key)).ok()?;
        let entry: Entry = serde_json::from_str(&text).ok()?;
        if entry.found.is_none() && (entry.matcher < MATCHER || (missing_days > 0 && now().saturating_sub(entry.saved_at) > missing_days as u64 * 86_400)) {
            return None;
        }
        Some(entry.found)
    }

    pub fn put(&self, key: &str, found: Option<&Found>) {
        let path = self.lookup_path(key);
        let entry = Entry {
            saved_at: now(),
            found: found.cloned(),
            matcher: MATCHER,
        };
        if let Ok(text) = serde_json::to_string(&entry) {
            write_atomic(&path, text.as_bytes());
        }
    }

    pub fn forget(&self, key: &str) {
        let _ = fs::remove_file(self.lookup_path(key));
    }

    pub fn cached_video(&self, key: &str) -> Option<(PathBuf, VideoMeta)> {
        let path = self.video_path(key);
        let meta: VideoMeta = serde_json::from_str(&fs::read_to_string(path.with_extension("json")).ok()?).ok()?;
        if meta.frames == 0 {
            return None;
        }
        let file = fs::File::options().append(true).open(&path).ok()?;
        let _ = file.set_modified(SystemTime::now());
        Some((path, meta))
    }

    pub fn save_meta(&self, key: &str, meta: VideoMeta) {
        if let Ok(text) = serde_json::to_string(&meta) {
            write_atomic(&self.video_path(key).with_extension("json"), text.as_bytes());
        }
    }

    pub fn usage(&self) -> u64 {
        walk(&self.dir).iter().map(|(_, size, _)| size).sum()
    }

    pub fn prune(&self, limit_mb: u32, keep: Option<&Path>) {
        let mut files: Vec<(PathBuf, u64, SystemTime)> = walk(&self.dir.join("videos"));
        let now = SystemTime::now();
        files.retain(|(path, _, modified)| {
            let part = path.extension().is_some_and(|e| e == "part");
            if part && now.duration_since(*modified).unwrap_or_default() > STALE_PART {
                let _ = fs::remove_file(path);
                return false;
            }
            path.extension().is_some_and(|e| e == "mp4")
        });
        if limit_mb == 0 {
            return;
        }
        let limit = limit_mb as u64 * 1024 * 1024;
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        files.sort_by_key(|(_, _, modified)| *modified);
        for (path, size, _) in files {
            if total <= limit {
                break;
            }
            if keep == Some(path.as_path()) {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                let _ = fs::remove_file(path.with_extension("json"));
                total = total.saturating_sub(size);
            }
        }
    }

    pub fn clear(&self) -> std::io::Result<()> {
        match fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    if let Err(e) = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path)) {
        log::warn!("could not write {}: {e}", path.display());
    }
}

fn walk(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            out.extend(walk(&entry.path()));
        } else {
            out.push((entry.path(), meta.len(), meta.modified().unwrap_or(UNIX_EPOCH)));
        }
    }
    out
}

pub fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else if bytes > 0 {
        format!("{mb:.1} MB")
    } else {
        "empty".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> Store {
        let dir = std::env::temp_dir().join(format!("rhylo-covers-{}", fnv(&format!("{:?}", SystemTime::now()))));
        Store::new(dir)
    }

    #[test]
    fn remembers_matches_and_misses() {
        let store = temp();
        assert!(store.get("a|b", 30).is_none());
        let found = Found {
            album_id: "1".into(),
            square: Some("s".into()),
            tall: None,
        };
        store.put("a|b", Some(&found));
        assert_eq!(store.get("a|b", 30), Some(Some(found)));
        store.put("c|d", None);
        assert_eq!(store.get("c|d", 30), Some(None));
        write_atomic(&store.lookup_path("old|miss"), format!(r#"{{"saved_at":{},"found":null}}"#, now()).as_bytes());
        assert!(store.get("old|miss", 30).is_none());
        store.clear().unwrap();
        assert!(store.get("a|b", 30).is_none());
    }

    #[test]
    fn prunes_oldest_videos_first() {
        let store = temp();
        let old = store.video_path("old");
        let new = store.video_path("new");
        write_atomic(&old, &vec![0u8; 700 * 1024]);
        write_atomic(&new, &vec![0u8; 700 * 1024]);
        fs::File::options().append(true).open(&old).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(10)).unwrap();
        store.prune(1, None);
        assert!(!old.exists() && new.exists());
        store.clear().unwrap();
    }
}
