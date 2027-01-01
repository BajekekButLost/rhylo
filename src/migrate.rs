use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::{self, Config};

const LEGACY: &str = "lyrminal";

#[derive(Debug, Clone)]
pub struct Legacy {
    pub config: PathBuf,
    pub state: PathBuf,
    pub library: PathBuf,
    pub cache: PathBuf,
}

impl Legacy {
    fn locate() -> Option<Self> {
        Some(Self {
            config: dirs::config_dir()?.join(LEGACY).join("config.json"),
            state: dirs::state_dir().or_else(dirs::data_local_dir)?.join(LEGACY).join("state.json"),
            library: dirs::data_dir()?.join(LEGACY).join("library"),
            cache: dirs::cache_dir()?.join(LEGACY),
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Parts {
    pub config: bool,
    pub state: bool,
    pub library: bool,
    pub cache: bool,
}

impl Parts {
    pub fn any(&self) -> bool {
        self.config || self.state || self.library || self.cache
    }

    pub fn notice(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.config {
            parts.push("settings");
        }
        if self.state {
            parts.push("sync choices and offsets");
        }
        if self.library {
            parts.push("library");
        }
        if self.cache {
            parts.push("lyrics cache");
        }
        match parts.as_slice() {
            [] => None,
            [one] => Some(format!("Brought over your Lyrminal {one}")),
            [rest @ .., last] => Some(format!("Brought over your Lyrminal {} and {last}", rest.join(", "))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Found {
    pub legacy: Legacy,
    pub available: Parts,
}

pub struct Dest<'a> {
    pub config: &'a Path,
    pub state: &'a Path,
    pub library: &'a Path,
    pub cache: &'a Path,
}

pub fn detect() -> Option<Found> {
    if !config::uses_default_paths() {
        return None;
    }
    scan(Legacy::locate()?)
}

fn scan(legacy: Legacy) -> Option<Found> {
    let available = Parts {
        config: legacy.config.is_file(),
        state: legacy.state.is_file(),
        library: legacy.library.join("index.json").is_file(),
        cache: legacy.cache.is_dir() && fs::read_dir(&legacy.cache).is_ok_and(|mut d| d.next().is_some()),
    };
    available.any().then_some(Found { legacy, available })
}

pub fn import_now(found: &Found, wanted: Parts) -> Parts {
    let config = Config::path();
    let state = crate::state::State::path();
    let library = config::library_dir();
    let cache = config::cache_dir();
    import(
        found,
        wanted,
        &Dest {
            config: &config,
            state: &state,
            library: &library,
            cache: &cache,
        },
    )
}

pub fn import(found: &Found, wanted: Parts, dest: &Dest) -> Parts {
    let have = found.available;
    let legacy = &found.legacy;
    let mut done = Parts::default();
    if wanted.config && have.config {
        done.config = copied("settings", copy_file(&legacy.config, dest.config));
    }
    if wanted.state && have.state {
        done.state = copied("sync choices and offsets", copy_file(&legacy.state, dest.state));
    }
    if wanted.library && have.library && !dest.library.join("index.json").exists() {
        done.library = copied("library", copy_dir(&legacy.library, dest.library, true));
    }
    if wanted.cache && have.cache {
        done.cache = copied("lyrics cache", copy_dir(&legacy.cache, dest.cache, false));
    }
    done
}

fn copied(what: &str, result: io::Result<()>) -> bool {
    match &result {
        Ok(()) => log::info!("copied the Lyrminal {what}"),
        Err(e) => log::warn!("could not copy the Lyrminal {what}: {e}"),
    }
    result.is_ok()
}

fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::copy(from, to).map(|_| ())
}

fn copy_dir(from: &Path, to: &Path, overwrite: bool) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &target, overwrite)?;
        } else if kind.is_file() && (overwrite || !target.exists()) {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rhylo-migrate-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn legacy(root: &Path) -> Legacy {
        let legacy = Legacy {
            config: root.join("old/config.json"),
            state: root.join("old/state.json"),
            library: root.join("old/library"),
            cache: root.join("old/cache"),
        };
        fs::create_dir_all(legacy.library.join("lyrics")).unwrap();
        fs::create_dir_all(&legacy.cache).unwrap();
        fs::write(&legacy.config, r#"{"sync":{"offsetMs":120}}"#).unwrap();
        fs::write(&legacy.state, r#"{"onboarding":"done"}"#).unwrap();
        fs::write(legacy.library.join("index.json"), r#"{"entries":[]}"#).unwrap();
        fs::write(legacy.library.join("lyrics/abc.lrc"), "[00:01.00]hi").unwrap();
        fs::write(legacy.cache.join("song.json"), "{}").unwrap();
        legacy
    }

    fn dest(root: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        (root.join("new/config.json"), root.join("new/state.json"), root.join("new/library"), root.join("new/cache"))
    }

    #[test]
    fn finds_every_lyrminal_part() {
        let root = root("scan");
        let found = scan(legacy(&root)).unwrap();
        assert_eq!(found.available, Parts { config: true, state: true, library: true, cache: true });
        assert!(scan(Legacy {
            config: root.join("none/config.json"),
            state: root.join("none/state.json"),
            library: root.join("none/library"),
            cache: root.join("none/cache"),
        })
        .is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copies_only_the_chosen_parts() {
        let root = root("copy");
        let found = scan(legacy(&root)).unwrap();
        let (config, state, library, cache) = dest(&root);
        let d = Dest {
            config: &config,
            state: &state,
            library: &library,
            cache: &cache,
        };
        let wanted = Parts { config: true, state: false, library: true, cache: true };
        let done = import(&found, wanted, &d);
        assert_eq!(done, wanted);
        assert_eq!(fs::read_to_string(&config).unwrap(), r#"{"sync":{"offsetMs":120}}"#);
        assert!(!state.exists());
        assert_eq!(fs::read_to_string(library.join("lyrics/abc.lrc")).unwrap(), "[00:01.00]hi");
        assert!(cache.join("song.json").is_file());
        assert!(found.legacy.config.is_file() && found.legacy.library.join("index.json").is_file());
        assert_eq!(done.notice().as_deref(), Some("Brought over your Lyrminal settings, library and lyrics cache"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_an_existing_rhylo_library() {
        let root = root("keep");
        let found = scan(legacy(&root)).unwrap();
        let (config, state, library, cache) = dest(&root);
        fs::create_dir_all(&library).unwrap();
        fs::write(library.join("index.json"), "mine").unwrap();
        let d = Dest {
            config: &config,
            state: &state,
            library: &library,
            cache: &cache,
        };
        let done = import(&found, Parts { library: true, ..Parts::default() }, &d);
        assert!(!done.library);
        assert_eq!(fs::read_to_string(library.join("index.json")).unwrap(), "mine");
        let _ = fs::remove_dir_all(&root);
    }
}
