#[cfg(windows)]
#[path = "ipc/pipe.rs"]
pub mod link;
#[cfg(not(windows))]
#[path = "ipc/unix.rs"]
mod link;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

const ANSWER_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    NotRunning,
    NoAnswer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum Request {
    NowPlaying,
    ReloadConfig,
    LibraryChanged(LibraryChange),
    Temporary(TemporaryLyrics),
    UseEntry { id: String },
}

impl Request {
    pub fn name(&self) -> &'static str {
        match self {
            Request::NowPlaying => "now-playing",
            Request::ReloadConfig => "reload-config",
            Request::LibraryChanged(_) => "library-changed",
            Request::Temporary(_) => "temporary",
            Request::UseEntry { .. } => "use-entry",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemporaryLyrics {
    pub text: String,
    pub source: crate::library::Source,
    pub format: Option<crate::lyrics::formats::Format>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryChange {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
}

impl LibraryChange {
    pub fn forget_choices(&self, choices: &mut std::collections::HashMap<String, crate::providers::Candidate>) -> bool {
        let local = crate::providers::local::ID;
        let before = choices.len();
        choices.retain(|key, c| !self.added.contains(key) && !(c.provider == local && self.removed.contains(&c.id)));
        choices.len() != before
    }
}

pub struct Incoming<R = Request> {
    pub request: R,
    pub reply: oneshot::Sender<Value>,
}

pub fn ok(mut v: Value) -> Value {
    if let Some(map) = v.as_object_mut() {
        map.insert("ok".into(), Value::Bool(true));
    }
    v
}

pub fn error(msg: impl Into<String>) -> Value {
    json!({ "ok": false, "error": msg.into() })
}

pub struct Server {
    address: link::Address,
    task: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
        self.address.release(&self.task);
    }
}

pub fn serve<R>(path: PathBuf, tx: mpsc::UnboundedSender<Incoming<R>>) -> Option<Server>
where
    R: serde::de::DeserializeOwned + Send + 'static,
{
    let Some((mut listener, address)) = link::bind(&path) else {
        log::warn!("not listening on {}: another Rhylo has it, or it can't be made", path.display());
        return None;
    };
    log::info!("listening on {}", path.display());
    let task = tokio::spawn(async move {
        while let Ok(stream) = listener.accept().await {
            let tx = tx.clone();
            tokio::spawn(handle(stream, tx));
        }
    });
    Some(Server { address, task })
}

async fn handle<S, R>(stream: S, tx: mpsc::UnboundedSender<Incoming<R>>)
where
    S: AsyncRead + AsyncWrite,
    R: serde::de::DeserializeOwned + Send + 'static,
{
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let answer = match serde_json::from_str::<R>(&line) {
            Ok(request) => {
                let (reply, rx) = oneshot::channel();
                if tx.send(Incoming { request, reply }).is_err() {
                    return;
                }
                rx.await.unwrap_or_else(|_| error("Rhylo is shutting down"))
            }
            Err(e) => {
                log::warn!("socket: bad request: {e}");
                error(format!("bad request: {e}"))
            }
        };
        let mut text = answer.to_string();
        text.push('\n');
        if write.write_all(text.as_bytes()).await.is_err() {
            return;
        }
    }
}

pub struct Client {
    lines: tokio::io::Lines<BufReader<ReadHalf<link::Stream>>>,
    write: WriteHalf<link::Stream>,
}

pub const NOT_RUNNING: &str = "Rhylo isn't running";

impl Client {
    pub async fn connect(path: &Path) -> Result<Self, String> {
        let stream = link::connect(path).await.map_err(|_| NOT_RUNNING.to_string())?;
        let (read, write) = tokio::io::split(stream);
        Ok(Self {
            lines: BufReader::new(read).lines(),
            write,
        })
    }

    pub async fn call(&mut self, request: &Request) -> Result<Value, String> {
        let mut text = serde_json::to_string(request).map_err(|e| e.to_string())?;
        text.push('\n');
        self.write.write_all(text.as_bytes()).await.map_err(|_| NOT_RUNNING.to_string())?;
        let line = self
            .lines
            .next_line()
            .await
            .map_err(|_| NOT_RUNNING.to_string())?
            .ok_or_else(|| NOT_RUNNING.to_string())?;
        let v: Value = serde_json::from_str(&line).map_err(|e| format!("unexpected answer from Rhylo ({e})"))?;
        if v["ok"].as_bool() == Some(true) {
            Ok(v)
        } else {
            Err(v["error"].as_str().unwrap_or("Rhylo could not answer").to_string())
        }
    }
}

pub async fn call(request: &Request) -> Result<Value, String> {
    Client::connect(&crate::config::socket_path()).await?.call(request).await
}

pub fn call_blocking(request: &Request) -> Result<Value, String> {
    let mut text = serde_json::to_string(request).map_err(|e| e.to_string())?;
    text.push('\n');
    let line = link::exchange(&crate::config::socket_path(), &text, ANSWER_WAIT).map_err(|e| match e {
        Lost::NotRunning => NOT_RUNNING.to_string(),
        Lost::NoAnswer => "Rhylo did not answer".to_string(),
    })?;
    let v: Value = serde_json::from_str(&line).map_err(|e| format!("unexpected answer from Rhylo ({e})"))?;
    if v["ok"].as_bool() == Some(true) {
        Ok(v)
    } else {
        Err(v["error"].as_str().unwrap_or("Rhylo could not answer").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn answers_requests_over_the_socket() {
        let path = std::env::temp_dir().join(format!("rhylo-ipc-{}.sock", std::process::id()));
        let (tx, mut rx) = mpsc::unbounded_channel::<Incoming>();
        let server = serve(path.clone(), tx).unwrap();
        tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                let _ = m.reply.send(ok(json!({ "title": "Song" })));
            }
        });
        let (tx2, _rx2) = mpsc::unbounded_channel::<Incoming>();
        assert!(serve(path.clone(), tx2).is_none());
        let mut client = Client::connect(&path).await.unwrap();
        for _ in 0..2 {
            let v = client.call(&Request::NowPlaying).await.unwrap();
            assert_eq!(v["title"], "Song");
        }
        drop(server);
        assert!(!path.exists());
        assert_eq!(Client::connect(&path).await.err().as_deref(), Some(NOT_RUNNING));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn leaves_files_that_are_not_sockets_alone() {
        let path = std::env::temp_dir().join(format!("rhylo-ipc-file-{}", std::process::id()));
        std::fs::write(&path, "notes").unwrap();
        let (tx, _rx) = mpsc::unbounded_channel::<Incoming>();
        assert!(serve(path.clone(), tx).is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "notes");
        let _ = std::fs::remove_file(&path);
        let stale = std::env::temp_dir().join(format!("rhylo-ipc-stale-{}.sock", std::process::id()));
        drop(std::os::unix::net::UnixListener::bind(&stale).unwrap());
        assert!(stale.exists());
        let (tx, _rx) = mpsc::unbounded_channel::<Incoming>();
        let server = serve(stale.clone(), tx);
        assert!(server.is_some());
        drop(server);
        assert!(!stale.exists());
    }
}
