mod clean;
mod clock;
mod details;
mod files;
mod writer;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use log::{LevelFilter, Log, Metadata};

use self::clock::Stamp;
use self::writer::{Job, Line, MISSED};

pub use self::clean::hide;
pub use self::files::{Cleared, Found};
#[allow(unused_imports)]
pub use self::writer::Record;
pub use log::LevelFilter as Filter;

const QUEUE: usize = 8192;
const FLUSH_WAIT: Duration = Duration::from_millis(500);
const WRITER: &str = "log writer";
const PANIC: &str = concat!(env!("CARGO_CRATE_NAME"), "::panic");

const NOISY: [&str; 9] = ["h2", "hyper", "hyper_util", "reqwest", "rustls", "rustls_platform_verifier", "mio", "calloop", "naga"];
const FONTS: [&str; 2] = ["fontdb", "cosmic_text"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Echo {
    Off,
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Folder,
    File(PathBuf),
    Nowhere,
}

pub struct Options {
    pub name: String,
    pub level: Filter,
    pub keep: Option<Duration>,
    pub target: Target,
    pub echo: Echo,
}

struct Running {
    queue: SyncSender<Job>,
    name: String,
    target: Target,
    current: Mutex<Option<PathBuf>>,
}

static RUNNING: OnceLock<Running> = OnceLock::new();
static VERBOSE: AtomicBool = AtomicBool::new(false);
static LOGGER: Logger = Logger;

struct Logger;

fn allowed(target: &str, level: LevelFilter) -> LevelFilter {
    let root = target.split("::").next().unwrap_or(target);
    if root == env!("CARGO_CRATE_NAME") {
        return level;
    }
    let calmer = match level {
        LevelFilter::Info => LevelFilter::Warn,
        LevelFilter::Debug => LevelFilter::Info,
        LevelFilter::Trace => LevelFilter::Debug,
        other => other,
    };
    if FONTS.contains(&root) {
        calmer.min(LevelFilter::Error)
    } else if NOISY.contains(&root) {
        calmer.min(LevelFilter::Warn)
    } else {
        calmer
    }
}

impl Log for Logger {
    fn enabled(&self, meta: &Metadata) -> bool {
        meta.level() <= allowed(meta.target(), log::max_level())
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let Some(running) = RUNNING.get() else { return };
        let own = concat!(env!("CARGO_CRATE_NAME"), "::");
        let target = record.target();
        let line = Line {
            at: SystemTime::now(),
            level: record.level(),
            target: target.strip_prefix(own).unwrap_or(target).to_string(),
            text: record.args().to_string(),
        };
        if running.queue.try_send(Job::Line(line)).is_err() {
            MISSED.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn flush(&self) {
        flush();
    }
}

#[allow(dead_code)]
pub fn verbose() {
    VERBOSE.store(true, Ordering::Relaxed);
    writer::keep_tail();
}

#[allow(dead_code)]
pub fn since(seq: u64) -> Vec<Record> {
    writer::since(seq)
}

pub fn init(options: Options) -> Result<(), String> {
    let Options { name, level, keep, target, echo } = options;
    let level = if VERBOSE.load(Ordering::Relaxed) { Filter::Trace } else { level };
    let own = match &target {
        Target::File(path) => Some((path.clone(), files::open_own(path)?)),
        _ => None,
    };
    let (queue, jobs) = sync_channel(QUEUE);
    if std::thread::Builder::new().name(WRITER.into()).spawn(move || writer::run(jobs, echo)).is_err() {
        return Ok(());
    }
    let running = Running {
        queue,
        name,
        target,
        current: Mutex::new(None),
    };
    if RUNNING.set(running).is_err() || log::set_logger(&LOGGER).is_err() {
        return Ok(());
    }
    log::set_max_level(level);
    report_panics();
    match own {
        Some((path, file)) => begin(path, file),
        None if level != Filter::Off => open(),
        None => {}
    }
    if let (Some(keep), Some(Target::Folder)) = (keep, RUNNING.get().map(|r| &r.target)) {
        std::thread::spawn(move || {
            let done = files::expire(&folder(), keep, SystemTime::now());
            if done.removed + done.failed > 0 {
                log::info!("old logs: {}", done.describe());
            }
        });
    }
    Ok(())
}

fn open() {
    let Some(running) = RUNNING.get() else { return };
    if running.target != Target::Folder || running.current.lock().is_ok_and(|c| c.is_some()) {
        return;
    }
    let dir = folder();
    match files::create(&dir, &running.name, Stamp::local(SystemTime::now())) {
        Ok((path, file)) => begin(path, file),
        Err(e) => log::warn!("there is no log file, {} can't be written to: {e}", dir.display()),
    }
}

fn begin(path: PathBuf, file: File) {
    let Some(running) = RUNNING.get() else { return };
    let header = details::header(&running.name, &path, log::max_level());
    if push(Job::Open(file, header)) {
        *running.current.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }
}

fn push(mut job: Job) -> bool {
    let Some(running) = RUNNING.get() else { return false };
    let until = Instant::now() + FLUSH_WAIT;
    loop {
        match running.queue.try_send(job) {
            Ok(()) => return true,
            Err(TrySendError::Full(back)) if Instant::now() < until => job = back,
            Err(_) => return false,
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn report_panics() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        if thread.name() != Some(WRITER) {
            let trace = std::backtrace::Backtrace::force_capture();
            log::error!(target: PANIC, "in thread {}: {info}\n{trace}", thread.name().unwrap_or("without a name"));
            flush();
        }
        hook(info);
    }));
}

pub fn set_level(level: Filter) {
    if VERBOSE.load(Ordering::Relaxed) || level == log::max_level() {
        return;
    }
    if level == Filter::Off {
        log::info!("logging is turned off");
        log::set_max_level(level);
        return;
    }
    log::set_max_level(level);
    open();
    log::info!("the log level is now {}", level.as_str().to_lowercase());
}

pub fn silence_stdout(on: bool) {
    writer::silence(on);
}

pub fn flush() {
    let (done, wait) = channel();
    if push(Job::Flush(done)) {
        let _ = wait.recv_timeout(FLUSH_WAIT);
    }
}

pub fn folder() -> PathBuf {
    crate::config::logs_dir()
}

pub fn current() -> Option<PathBuf> {
    RUNNING.get()?.current.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn previous() -> Option<PathBuf> {
    files::before(&folder(), &RUNNING.get()?.name, current().as_deref())
}

pub fn clear() -> Cleared {
    files::clear(&folder(), current().as_deref())
}

pub fn list() -> Vec<Found> {
    files::list(&folder())
}

pub fn in_use(path: &Path) -> bool {
    files::in_use(path)
}

pub fn size_text(bytes: u64) -> String {
    match bytes.div_ceil(1024) {
        kb if kb < 1000 => format!("{kb} KB"),
        kb => format!("{:.1} MB", kb as f64 / 1024.0),
    }
}

pub fn text(earlier: bool) -> Result<String, String> {
    flush();
    let path = match (earlier, previous()) {
        (true, None) => return Err("There is no log of an earlier launch".into()),
        (true, Some(path)) => path,
        (false, _) => current().ok_or("There is no log of this launch")?,
    };
    std::fs::read(&path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|e| format!("Could not read the log: {e}"))
}

pub fn chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut next = e.source();
    while let Some(e) = next {
        let text = e.to_string();
        if !out.contains(&text) {
            out.push_str(": ");
            out.push_str(&text);
        }
        next = e.source();
    }
    out
}

pub fn quit(code: i32) -> ! {
    flush();
    std::process::exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_sizes() {
        assert_eq!([0, 1, 5000, 1_572_864].map(size_text), ["0 KB", "1 KB", "5 KB", "1.5 MB"]);
    }

    #[test]
    fn other_crates_are_quieter_than_rhylo() {
        assert_eq!(allowed("rhylo::player", LevelFilter::Info), LevelFilter::Info);
        assert_eq!(allowed("wgpu_core::device", LevelFilter::Info), LevelFilter::Warn);
        assert_eq!(allowed("wgpu_core::device", LevelFilter::Trace), LevelFilter::Debug);
        assert_eq!(allowed("hyper_util::client", LevelFilter::Trace), LevelFilter::Warn);
        assert_eq!(allowed("fontdb", LevelFilter::Debug), LevelFilter::Error);
        for level in [LevelFilter::Off, LevelFilter::Error] {
            assert_eq!(allowed("reqwest", level), level);
            assert_eq!(allowed("rhylo", level), level);
        }
        assert!(allowed("rhylo::app", LevelFilter::Debug) >= log::Level::Debug);
    }
}
