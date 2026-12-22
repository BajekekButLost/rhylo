use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const OLD: &str = "rhylo-old";
pub const STAGING: &str = ".rhylo-new";
pub const TOOLS: &str = "rhylo-ffmpeg";

struct Moved {
    target: PathBuf,
    aside: Option<PathBuf>,
}

fn aside(path: &Path) -> PathBuf {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut name: OsString = path.file_name().unwrap_or_default().into();
    name.push(format!(".{stamp:x}.{OLD}"));
    path.with_file_name(name)
}

fn is_aside(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == OLD)
}

pub fn set_aside(path: &Path) -> io::Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let to = aside(path);
    fs::rename(path, &to)?;
    Ok(Some(to))
}

pub fn swap_in(dir: &Path, files: &[PathBuf]) -> io::Result<()> {
    let staging = dir.join(STAGING);
    let mut moved: Vec<Moved> = Vec::new();
    let result = files.iter().try_for_each(|file| {
        let target = dir.join(file);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let aside = set_aside(&target)?;
        moved.push(Moved { target: target.clone(), aside });
        fs::rename(staging.join(file), &target)
    });
    if result.is_err() {
        for m in moved.iter().rev() {
            if let Some(aside) = &m.aside {
                let _ = fs::remove_file(&m.target);
                let _ = fs::rename(aside, &m.target);
            }
        }
    }
    let _ = fs::remove_dir_all(&staging);
    result
}

pub fn drop_unlisted_tools(dir: &Path, files: &[PathBuf]) {
    let Ok(entries) = fs::read_dir(dir.join(TOOLS)) else { return };
    for entry in entries.flatten() {
        let relative = Path::new(TOOLS).join(entry.file_name());
        if !files.contains(&relative) && !is_aside(&relative) && fs::remove_file(entry.path()).is_err() {
            let _ = set_aside(&entry.path());
        }
    }
}

pub fn clean(dir: &Path) -> Vec<PathBuf> {
    [dir.to_path_buf(), dir.join(TOOLS)]
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.path())
        .filter(|path| is_aside(path) && fs::remove_file(path).is_err())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rhylo-swap-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(STAGING).join(TOOLS)).unwrap();
        fs::create_dir_all(dir.join(TOOLS)).unwrap();
        dir
    }

    fn read(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn replaces_files_and_clears_what_it_moved() {
        let dir = folder("ok");
        fs::write(dir.join("rhylo.exe"), "old").unwrap();
        fs::write(dir.join(TOOLS).join("avcodec-62.dll"), "old").unwrap();
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        fs::write(dir.join(STAGING).join("rhylo.exe"), "new").unwrap();
        fs::write(dir.join(STAGING).join(TOOLS).join("avcodec-63.dll"), "new").unwrap();
        let files = [PathBuf::from("rhylo.exe"), Path::new(TOOLS).join("avcodec-63.dll")];
        swap_in(&dir, &files).unwrap();
        let waiting = dir.join(TOOLS).join("avutil-60.dll.1f.rhylo-old");
        fs::write(&waiting, "old").unwrap();
        drop_unlisted_tools(&dir, &files);
        assert!(waiting.exists() && !dir.join(TOOLS).join("avcodec-62.dll").exists());
        assert_eq!(read(dir.join("rhylo.exe")), "new");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
        assert!(clean(&dir).is_empty());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        assert_eq!(fs::read_dir(dir.join(TOOLS)).unwrap().count(), 1);
        assert_eq!(read(dir.join("notes.txt")), "mine");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn puts_everything_back_when_a_file_is_missing() {
        let dir = folder("back");
        fs::write(dir.join("rhylo.exe"), "old").unwrap();
        fs::write(dir.join("LICENSE.txt"), "old").unwrap();
        fs::write(dir.join(STAGING).join("rhylo.exe"), "new").unwrap();
        let files = ["rhylo.exe", "LICENSE.txt"].map(PathBuf::from);
        assert!(swap_in(&dir, &files).is_err());
        assert_eq!(read(dir.join("rhylo.exe")), "old");
        assert_eq!(read(dir.join("LICENSE.txt")), "old");
        assert!(!dir.join(STAGING).exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
