use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::clock::Stamp;

const STAMP: usize = "2027-01-02_20-31-05".len();
const TAKEN_WAIT: Duration = Duration::from_secs(2);
const TAKEN_PAUSE: Duration = Duration::from_millis(50);
const SHARING_VIOLATION: i32 = 32;

pub const SIGNATURE: &str = "Rhylo ";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub file: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cleared {
    pub removed: usize,
    pub in_use: usize,
    pub failed: usize,
}

fn writable() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(windows::Win32::Storage::FileSystem::FILE_SHARE_READ.0);
    }
    options
}

#[cfg(unix)]
fn claim(file: &File) -> bool {
    !matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock))
}

#[cfg(not(unix))]
fn claim(_file: &File) -> bool {
    true
}

#[cfg(unix)]
fn remove_unused(path: &Path) -> io::Result<bool> {
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    if file.try_lock().is_err() {
        return Ok(false);
    }
    fs::remove_file(path).map(|()| true)
}

#[cfg(windows)]
fn remove_unused(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(not(any(unix, windows)))]
fn remove_unused(path: &Path) -> io::Result<bool> {
    fs::remove_file(path).map(|()| true)
}

#[cfg(unix)]
pub fn in_use(path: &Path) -> bool {
    OpenOptions::new().read(true).write(true).open(path).is_ok_and(|f| !claim(&f))
}

#[cfg(not(unix))]
pub fn in_use(path: &Path) -> bool {
    OpenOptions::new().write(true).open(path).is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION))
}

impl Cleared {
    pub fn describe(&self) -> String {
        let logs = |n: usize| if n == 1 { "1 log".to_string() } else { format!("{n} logs") };
        let mut out = if self.removed == 0 { "There were no old logs to delete".to_string() } else { format!("Deleted {}", logs(self.removed)) };
        if self.failed > 0 {
            out = format!("Could not delete {}", logs(self.failed));
            if self.removed > 0 {
                out.push_str(&format!(", deleted {}", self.removed));
            }
        }
        if self.in_use > 0 {
            out.push_str(&format!(" · kept {} of another running Rhylo", logs(self.in_use)));
        }
        out
    }
}

fn parse(file: &str) -> Option<&str> {
    let stem = file.strip_suffix(".log")?;
    let (stamp, rest) = (stem.get(..STAMP)?, stem.get(STAMP..)?.strip_prefix('_')?);
    let shaped = stamp.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 | 13 | 16 => b == b'-',
        10 => b == b'_',
        _ => b.is_ascii_digit(),
    });
    let (name, id) = rest.rsplit_once('_')?;
    let counted = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    (shaped && counted && !name.is_empty()).then_some(name)
}

pub fn create(dir: &Path, name: &str, now: Stamp) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(dir)?;
    let pid = std::process::id();
    for i in 1..100 {
        let id = if i == 1 { pid.to_string() } else { format!("{pid}-{i}") };
        let path = dir.join(format!("{}_{name}_{id}.log", now.file()));
        match writable().create_new(true).open(&path) {
            Ok(file) => {
                if claim(&file) && path.exists() {
                    return Ok((path, file));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free file name"))
}

pub fn open_own(path: &Path) -> Result<File, String> {
    let shown = path.display();
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| format!("could not create {} ({e})", dir.display()))?;
    }
    if path.exists() && !path.is_file() {
        return Err(format!("{shown} is not a regular file"));
    }
    let until = Instant::now() + TAKEN_WAIT;
    let mut file = loop {
        match writable().create(true).truncate(false).open(path) {
            Ok(file) if claim(&file) => break file,
            Err(e) if !cfg!(windows) || e.raw_os_error() != Some(SHARING_VIOLATION) => return Err(format!("could not open {shown} ({e})")),
            _ if Instant::now() > until => return Err(format!("{shown} is in use by another Rhylo")),
            _ => std::thread::sleep(TAKEN_PAUSE),
        }
    };
    if !is_log(&mut file) {
        return Err(format!("{shown} already exists and is not a Rhylo log, so it was left alone"));
    }
    file.set_len(0).map_err(|e| format!("could not empty {shown} ({e})"))?;
    io::Seek::rewind(&mut file).map_err(|e| format!("could not empty {shown} ({e})"))?;
    Ok(file)
}

fn is_log(file: &mut File) -> bool {
    let mut start = Vec::new();
    if file.by_ref().take(64).read_to_end(&mut start).is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&start);
    let first = text.lines().next().unwrap_or("");
    start.is_empty() || first.starts_with(SIGNATURE) && first.ends_with(" log")
}

pub fn list(dir: &Path) -> Vec<Found> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<Found> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            let name = parse(&file)?.to_string();
            Some(Found { file, name, path: e.path() })
        })
        .collect();
    found.sort();
    found
}

pub fn before(dir: &Path, name: &str, current: Option<&Path>) -> Option<PathBuf> {
    let current = current.filter(|c| c.parent() == Some(dir)).and_then(|c| c.file_name()?.to_str());
    list(dir)
        .into_iter()
        .rfind(|f| f.name == name && current.is_none_or(|c| f.file.as_str() < c))
        .map(|f| f.path)
}

pub fn expire(dir: &Path, keep: Duration, now: SystemTime) -> Cleared {
    remove(list(dir).into_iter().filter(|f| {
        let written = fs::metadata(&f.path).and_then(|m| m.modified());
        written.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > keep))
    }))
}

pub fn clear(dir: &Path, current: Option<&Path>) -> Cleared {
    remove(list(dir).into_iter().filter(|f| current != Some(f.path.as_path())))
}

fn remove(files: impl Iterator<Item = Found>) -> Cleared {
    let mut done = Cleared::default();
    for f in files {
        match remove_unused(&f.path) {
            Ok(true) => done.removed += 1,
            Ok(false) => done.in_use += 1,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => done.failed += 1,
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rhylo-logs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn at(secs: u64) -> Stamp {
        Stamp::local(SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs))
    }

    #[test]
    fn reads_only_its_own_file_names() {
        assert_eq!(parse("2027-01-02_20-31-05_window_123.log"), Some("window"));
        assert_eq!(parse("2027-01-02_20-31-05_widget-my_bar.v2_123-2.log"), Some("widget-my_bar.v2"));
        for other in ["notes.log", "2027-01-02_20-31-05_window_123.txt", "2027-01-02_20-31-05_window_x.log", "2027-01-02_20-31-05__1.log", "äöü-01-02_20-31-05_window_1.log"] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    #[test]
    fn gives_every_launch_its_own_file() {
        let dir = dir("own");
        let (a, _a) = create(&dir, "window", at(0)).unwrap();
        let (b, _b) = create(&dir, "window", at(0)).unwrap();
        assert_ne!(a, b);
        assert_eq!(list(&dir).len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_previous_launch_of_the_same_kind() {
        let dir = dir("previous");
        let (first, _) = create(&dir, "window", at(0)).unwrap();
        let (second, _) = create(&dir, "window", at(10)).unwrap();
        let (widget, _) = create(&dir, "widget-default", at(20)).unwrap();
        let (third, _) = create(&dir, "window", at(30)).unwrap();
        assert_eq!(before(&dir, "window", Some(&third)), Some(second.clone()));
        assert_eq!(before(&dir, "window", Some(&second)), Some(first.clone()));
        assert_eq!(before(&dir, "window", Some(&first)), None);
        assert_eq!(before(&dir, "widget-default", Some(&widget)), None);
        assert_eq!(before(&dir, "window", Some(Path::new("/elsewhere/mine.log"))), Some(third));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_logs_of_running_instances() {
        let dir = dir("clear");
        let (old, file) = create(&dir, "window", at(0)).unwrap();
        drop(file);
        let (running, _held) = create(&dir, "widget-bar", at(5)).unwrap();
        let (mine, _mine) = create(&dir, "window", at(10)).unwrap();
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(expire(&dir, Duration::from_secs(7200), later), Cleared::default());
        let done = expire(&dir, Duration::from_secs(60), later);
        assert_eq!(done, Cleared { removed: 1, in_use: 2, failed: 0 });
        assert!(!old.exists() && running.exists() && mine.exists());
        assert_eq!(clear(&dir, Some(&mine)), Cleared { removed: 0, in_use: 1, failed: 0 });
        drop(_held);
        assert_eq!(clear(&dir, Some(&mine)).removed, 1);
        assert!(mine.exists() && dir.join("notes.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_what_was_deleted() {
        let say = |removed, in_use, failed| Cleared { removed, in_use, failed }.describe();
        assert_eq!(say(0, 0, 0), "There were no old logs to delete");
        assert_eq!(say(1, 0, 0), "Deleted 1 log");
        assert_eq!(say(4, 2, 0), "Deleted 4 logs · kept 2 logs of another running Rhylo");
        assert_eq!(say(2, 0, 1), "Could not delete 1 log, deleted 2");
    }

    #[test]
    fn never_empties_a_file_that_is_not_a_log() {
        let dir = dir("custom");
        fs::create_dir_all(&dir).unwrap();
        let notes = dir.join("notes.txt");
        fs::write(&notes, "Rhylo is great\n").unwrap();
        assert!(open_own(&notes).is_err());
        assert_eq!(fs::read_to_string(&notes).unwrap(), "Rhylo is great\n");
        let log = dir.join("deep/mine.log");
        drop(open_own(&log).unwrap());
        fs::write(&log, "Rhylo 1.4.9 log\nold\n").unwrap();
        let held = open_own(&log).unwrap();
        assert_eq!(fs::read_to_string(&log).unwrap(), "");
        assert!(open_own(&log).is_err());
        drop(held);
        assert!(open_own(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
