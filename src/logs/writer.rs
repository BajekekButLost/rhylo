use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, sync_channel};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use log::Level;

use super::Echo;
use super::clean::Cleaner;
use super::clock::Stamp;

const BATCH: usize = 512;
const ECHO_LINES: usize = 4096;
const REPEAT_WAIT: Duration = Duration::from_secs(5);
const BIGGEST: u64 = 8 * 1024 * 1024;
const TRIMMED: u64 = 4 * 1024 * 1024;
const TAIL_LINES: usize = 5000;
const SILENCE_WAIT: Duration = Duration::from_millis(200);

pub struct Line {
    pub at: SystemTime,
    pub level: Level,
    pub target: String,
    pub text: String,
}

pub enum Job {
    Line(Line),
    Open(File, String),
    Flush(Sender<()>),
}

enum Out {
    Text(String),
    Flush(Sender<()>),
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Record {
    pub seq: u64,
    pub time: String,
    pub level: Level,
    pub target: String,
    pub text: String,
}

#[derive(Default)]
struct Tail {
    next: u64,
    records: VecDeque<Record>,
}

static TAIL: Mutex<Tail> = Mutex::new(Tail { next: 1, records: VecDeque::new() });
static KEEP_TAIL: AtomicBool = AtomicBool::new(false);
static SILENT: AtomicBool = AtomicBool::new(false);
static PRINTING: Mutex<()> = Mutex::new(());
pub static MISSED: AtomicU64 = AtomicU64::new(0);

pub fn keep_tail() {
    KEEP_TAIL.store(true, Ordering::Relaxed);
}

pub fn since(seq: u64) -> Vec<Record> {
    let tail = TAIL.lock().unwrap_or_else(|e| e.into_inner());
    let new = tail.next.saturating_sub(seq.saturating_add(1)) as usize;
    let skip = tail.records.len().saturating_sub(new);
    tail.records.iter().skip(skip).cloned().collect()
}

pub fn silence(on: bool) {
    SILENT.store(on, Ordering::SeqCst);
    let until = Instant::now() + SILENCE_WAIT;
    while on && matches!(PRINTING.try_lock(), Err(TryLockError::WouldBlock)) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn echo_to(echo: Echo) -> Option<SyncSender<Out>> {
    if echo == Echo::Off {
        return None;
    }
    let (tx, rx) = sync_channel::<Out>(ECHO_LINES);
    std::thread::Builder::new().name("log echo".into()).spawn(move || print(echo, &rx)).ok()?;
    Some(tx)
}

fn print(echo: Echo, rx: &Receiver<Out>) {
    while let Ok(out) = rx.recv() {
        match out {
            Out::Flush(done) => {
                let _ = done.send(());
            }
            Out::Text(text) => {
                let _printing = PRINTING.lock().unwrap_or_else(|e| e.into_inner());
                if SILENT.load(Ordering::SeqCst) {
                    continue;
                }
                let written = match echo {
                    Echo::Stderr => io::stderr().write_all(text.as_bytes()),
                    _ => {
                        let mut stdout = io::stdout().lock();
                        stdout.write_all(text.as_bytes()).and_then(|()| stdout.flush())
                    }
                };
                if written.is_err_and(|e| e.kind() == io::ErrorKind::BrokenPipe) {
                    return;
                }
            }
        }
    }
}

struct Sink {
    file: File,
    header: String,
    size: u64,
}

impl Sink {
    fn start(mut file: File, header: String) -> (Self, io::Result<()>) {
        let wrote = file.write_all(header.as_bytes());
        let size = header.len() as u64;
        (Self { file, header, size }, wrote)
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        if self.size + text.len() as u64 > BIGGEST {
            self.trim()?;
        }
        self.file.write_all(text.as_bytes())?;
        self.size += text.len() as u64;
        Ok(())
    }

    fn trim(&mut self) -> io::Result<()> {
        let end = self.file.seek(SeekFrom::End(0))?;
        let mut kept = Vec::new();
        self.file.seek(SeekFrom::Start(end.saturating_sub(TRIMMED)))?;
        self.file.read_to_end(&mut kept)?;
        let from = kept.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1);
        let mut out = self.header.clone().into_bytes();
        out.extend_from_slice("… older lines were removed to keep this file small …\n".as_bytes());
        out.extend_from_slice(&kept[from..]);
        self.file.rewind()?;
        self.file.set_len(0)?;
        self.size = out.len() as u64;
        self.file.write_all(&out)
    }
}

struct Writer {
    sink: Option<Sink>,
    echo: Option<SyncSender<Out>>,
    cleaner: Cleaner,
    last: Option<(Level, String, String)>,
    repeats: u32,
    lost: u64,
    batch: String,
    lines: u64,
}

pub fn run(rx: Receiver<Job>, echo: Echo) {
    let mut writer = Writer {
        sink: None,
        echo: echo_to(echo),
        cleaner: Cleaner::new(),
        last: None,
        repeats: 0,
        lost: 0,
        batch: String::new(),
        lines: 0,
    };
    loop {
        let first = if writer.repeats > 0 {
            match rx.recv_timeout(REPEAT_WAIT) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    writer.settle();
                    writer.commit();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(job) => job,
                Err(_) => return,
            }
        };
        writer.take(first);
        for _ in 1..BATCH {
            match rx.try_recv() {
                Ok(job) => writer.take(job),
                Err(_) => break,
            }
        }
        writer.commit();
    }
}

impl Writer {
    fn take(&mut self, job: Job) {
        match job {
            Job::Line(line) => self.line(line),
            Job::Open(file, header) => {
                self.commit();
                let header = self.cleaner.clean(&header);
                let (sink, wrote) = Sink::start(file, header);
                if let Some(echo) = &self.echo {
                    let _ = echo.try_send(Out::Text(sink.header.clone()));
                }
                self.sink = Some(sink);
                if let Err(e) = wrote {
                    self.trouble(&e);
                }
            }
            Job::Flush(done) => {
                self.settle();
                self.commit();
                match &self.echo {
                    Some(echo) => {
                        let _ = echo.try_send(Out::Flush(done));
                    }
                    None => {
                        let _ = done.send(());
                    }
                }
            }
        }
    }

    fn line(&mut self, line: Line) {
        let missed = MISSED.swap(0, Ordering::Relaxed);
        if missed > 0 {
            self.settle();
            self.put(line.at, Level::Warn, "logs", &format!("{missed} lines are missing here, they came in faster than they could be written"));
        }
        let text = self.cleaner.clean(line.text.trim_end());
        let same = self.last.as_ref().is_some_and(|(level, target, last)| *level == line.level && *target == line.target && *last == text);
        if same {
            self.repeats += 1;
            return;
        }
        self.settle();
        self.put(line.at, line.level, &line.target, &text);
        self.last = Some((line.level, line.target, text));
    }

    fn settle(&mut self) {
        let Some((level, target, _)) = &self.last else { return };
        if self.repeats == 0 {
            return;
        }
        let (level, target, times) = (*level, target.clone(), std::mem::take(&mut self.repeats));
        let text = if times == 1 { "the last line came once more".into() } else { format!("the last line came {times} more times") };
        self.put(SystemTime::now(), level, &target, &text);
        self.last = None;
    }

    fn put(&mut self, at: SystemTime, level: Level, target: &str, text: &str) {
        let time = Stamp::local(at).line();
        self.batch.push_str(&format!("{time} {level:<5} {target}: {}\n", text.replace('\n', "\n    ")));
        self.lines += 1;
        if KEEP_TAIL.load(Ordering::Relaxed) {
            let mut tail = TAIL.lock().unwrap_or_else(|e| e.into_inner());
            let seq = tail.next;
            tail.next += 1;
            if tail.records.len() >= TAIL_LINES {
                tail.records.pop_front();
            }
            tail.records.push_back(Record {
                seq,
                time,
                level,
                target: target.to_string(),
                text: text.to_string(),
            });
        }
    }

    fn commit(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.batch);
        let lines = std::mem::take(&mut self.lines);
        if let Some(sink) = &mut self.sink {
            let wrote = if self.lost > 0 {
                sink.write(&format!("\n… {} lines are missing here, they could not be written …\n{batch}", self.lost))
            } else {
                sink.write(&batch)
            };
            match wrote {
                Ok(()) => self.lost = 0,
                Err(e) => {
                    if self.lost == 0 {
                        self.trouble(&e);
                    }
                    self.lost += lines;
                }
            }
        }
        if let Some(echo) = &self.echo {
            let _ = echo.try_send(Out::Text(batch));
        }
    }

    fn trouble(&self, e: &io::Error) {
        if let Some(echo) = &self.echo {
            let _ = echo.try_send(Out::Text(format!("{} WARN  logs: could not write the log file: {e}\n", Stamp::local(SystemTime::now()).line())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Job {
        Job::Line(Line {
            at: SystemTime::now(),
            level: Level::Info,
            target: "app".into(),
            text: text.into(),
        })
    }

    fn written(jobs: Vec<Job>) -> String {
        let path = std::env::temp_dir().join(format!("rhylo-log-writer-{}-{:?}.log", std::process::id(), std::thread::current().id()));
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        let (tx, rx) = sync_channel(64);
        let thread = std::thread::spawn(move || run(rx, Echo::Off));
        tx.send(Job::Open(file, "Rhylo test log\n".into())).unwrap();
        for job in jobs {
            tx.send(job).unwrap();
        }
        let (done, wait) = std::sync::mpsc::channel();
        tx.send(Job::Flush(done)).unwrap();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(tx);
        thread.join().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        text
    }

    #[test]
    fn writes_lines_and_folds_repeats() {
        let text = written(vec![line("one"), line("same"), line("same"), line("same"), line("two\nmore")]);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Rhylo test log");
        assert!(lines[1].ends_with(" INFO  app: one"));
        assert!(lines[2].ends_with("app: same"));
        assert!(lines[3].ends_with("app: the last line came 2 more times"));
        assert!(lines[4].ends_with("app: two"));
        assert_eq!(lines[5], "    more");
        assert_eq!(lines.len(), 6);
    }

    #[test]
    fn keeps_big_files_small() {
        let path = std::env::temp_dir().join(format!("rhylo-log-trim-{}.log", std::process::id()));
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        let (mut sink, _) = Sink::start(file, "Rhylo test log\n".into());
        let chunk = format!("{}\n", "x".repeat(1023)).repeat(1024);
        for _ in 0..12 {
            sink.write(&chunk).unwrap();
        }
        sink.write("the end\n").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(text.len() as u64, sink.size);
        assert!(sink.size <= BIGGEST);
        assert!(text.starts_with("Rhylo test log\n… older lines"));
        assert!(text.ends_with("x\nthe end\n"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn survives_a_full_disk() {
        let full = std::fs::OpenOptions::new().read(true).write(true).open("/dev/full").unwrap();
        let (tx, rx) = sync_channel(64);
        let thread = std::thread::spawn(move || run(rx, Echo::Off));
        tx.send(Job::Open(full, "Rhylo test log\n".into())).unwrap();
        for i in 0..20 {
            tx.send(line(&format!("line {i}"))).unwrap();
        }
        let (done, wait) = std::sync::mpsc::channel();
        tx.send(Job::Flush(done)).unwrap();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(tx);
        thread.join().unwrap();
    }
}
