use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::{self, Config};

const LEGACY: &str = "lyrminal";

pub struct Legacy {
    pub config: PathBuf,
    pub state: PathBuf,
    pub library: PathBuf,
}

impl Legacy {
    fn locate() -> Option<Self> {
        Some(Self {
            config: dirs::config_dir()?.join(LEGACY).join("config.json"),
            state: dirs::state_dir().or_else(dirs::data_local_dir)?.join(LEGACY).join("state.json"),
            library: dirs::data_dir()?.join(LEGACY).join("library"),
        })
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub config: bool,
    pub state: bool,
    pub library: bool,
}

impl Imported {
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
        match parts.as_slice() {
            [] => None,
            [one] => Some(format!("Brought over your Lyrminal {one}")),
            [rest @ .., last] => Some(format!("Brought over your Lyrminal {} and {last}", rest.join(", "))),
        }
    }
}

pub fn from_lyrminal() -> Imported {
    if !config::uses_default_paths() || Config::path().exists() {
        return Imported::default();
    }
    let Some(legacy) = Legacy::locate() else { return Imported::default() };
    import(&legacy, &Config::path(), &crate::state::State::path(), &config::library_dir())
}

pub fn import(legacy: &Legacy, config: &Path, state: &Path, library: &Path) -> Imported {
    let mut done = Imported::default();
    if !legacy.config.is_file() || config.exists() {
        return done;
    }
    done.config = copy_file(&legacy.config, config).is_ok();
    if !done.config {
        return done;
    }
    if legacy.state.is_file() && !state.exists() {
        done.state = copy_file(&legacy.state, state).is_ok();
    }
    if legacy.library.join("index.json").is_file() && !library.exists() {
        done.library = copy_dir(&legacy.library, library).is_ok();
        if !done.library {
            let _ = fs::remove_dir_all(library);
        }
    }
    done
}

fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::copy(from, to).map(|_| ())
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if kind.is_file() {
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
        };
        fs::create_dir_all(legacy.library.join("lyrics")).unwrap();
        fs::write(&legacy.config, r#"{"sync":{"offsetMs":120}}"#).unwrap();
        fs::write(&legacy.state, r#"{"onboarding":"done"}"#).unwrap();
        fs::write(legacy.library.join("index.json"), r#"{"entries":[]}"#).unwrap();
        fs::write(legacy.library.join("lyrics/abc.lrc"), "[00:01.00]hi").unwrap();
        legacy
    }

    #[test]
    fn copies_lyrminal_files_into_rhylo() {
        let root = root("copy");
        let old = legacy(&root);
        let (config, state, library) = (root.join("new/config.json"), root.join("new/state.json"), root.join("new/library"));
        let done = import(&old, &config, &state, &library);
        assert_eq!(done, Imported { config: true, state: true, library: true });
        assert_eq!(fs::read_to_string(&config).unwrap(), r#"{"sync":{"offsetMs":120}}"#);
        assert!(state.is_file());
        assert_eq!(fs::read_to_string(library.join("lyrics/abc.lrc")).unwrap(), "[00:01.00]hi");
        assert!(old.config.is_file() && old.library.join("index.json").is_file());
        assert_eq!(done.notice().as_deref(), Some("Brought over your Lyrminal settings, sync choices and offsets and library"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn leaves_an_existing_rhylo_setup_alone() {
        let root = root("keep");
        let old = legacy(&root);
        let config = root.join("new/config.json");
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(&config, "{}").unwrap();
        let done = import(&old, &config, &root.join("new/state.json"), &root.join("new/library"));
        assert_eq!(done, Imported::default());
        assert_eq!(fs::read_to_string(&config).unwrap(), "{}");
        assert!(!root.join("new/library").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
