use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use windows::Win32::Foundation::ERROR_PIPE_BUSY;

const PREFIX: &str = r"\\.\pipe\";
const BUSY_WAIT: Duration = Duration::from_millis(20);
const BUSY_LIMIT: Duration = Duration::from_secs(2);
const RELEASE_LIMIT: Duration = Duration::from_millis(500);

pub type Stream = NamedPipeClient;

pub struct Listener {
    name: PathBuf,
    next: NamedPipeServer,
}

pub struct Address;

impl Address {
    pub fn release(&mut self, task: &tokio::task::JoinHandle<()>) {
        let start = Instant::now();
        while !task.is_finished() && start.elapsed() < RELEASE_LIMIT {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

pub fn name(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text.starts_with(PREFIX) {
        return path.to_path_buf();
    }
    PathBuf::from(format!("{PREFIX}rhylo-{}", crate::providers::cache::fnv(&text.to_lowercase())))
}

pub fn bind(path: &Path) -> Option<(Listener, Address)> {
    let name = name(path);
    let next = ServerOptions::new().first_pipe_instance(true).create(&name).ok()?;
    Some((Listener { name, next }, Address))
}

impl Listener {
    pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
        loop {
            let connected = self.next.connect().await;
            let fresh = ServerOptions::new().create(&self.name)?;
            let stream = std::mem::replace(&mut self.next, fresh);
            if connected.is_ok() {
                return Ok(stream);
            }
        }
    }
}

fn busy(e: &io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
}

pub async fn connect(path: &Path) -> io::Result<NamedPipeClient> {
    let name = name(path);
    let start = Instant::now();
    loop {
        match ClientOptions::new().open(&name) {
            Err(e) if busy(&e) && start.elapsed() < BUSY_LIMIT => tokio::time::sleep(BUSY_WAIT).await,
            other => return other,
        }
    }
}

pub fn exchange(path: &Path, line: &str, wait: Duration) -> Result<String, super::Lost> {
    use std::io::{BufRead, Write};
    let name = name(path);
    let start = Instant::now();
    let mut pipe = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(pipe) => break pipe,
            Err(e) if busy(&e) && start.elapsed() < BUSY_LIMIT => std::thread::sleep(BUSY_WAIT),
            Err(_) => return Err(super::Lost::NotRunning),
        }
    };
    pipe.write_all(line.as_bytes()).map_err(|_| super::Lost::NotRunning)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut answer = String::new();
        let read = io::BufReader::new(pipe).read_line(&mut answer);
        let _ = tx.send(read.map(|_| answer));
    });
    rx.recv_timeout(wait).ok().and_then(Result::ok).ok_or(super::Lost::NoAnswer)
}
