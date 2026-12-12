use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::hls;
use super::store::{Store, VideoMeta};
use crate::config::CoverCache;

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Stream(String),
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Save {
    pub part: PathBuf,
    pub done: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub source: Source,
    pub meta: VideoMeta,
    pub save: Option<Save>,
}

pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Frame>>,
    spare: Mutex<Vec<Vec<u8>>>,
    paused: AtomicBool,
    stop: AtomicBool,
    frames: AtomicU64,
    saved: AtomicBool,
    failed: Mutex<Option<String>>,
    child: Mutex<Option<Child>>,
}

pub struct Player {
    shared: Arc<Shared>,
}

pub async fn prepare(client: &reqwest::Client, store: &Store, master: &str, want_height: u32, cache: CoverCache) -> Result<Spec> {
    let key = format!("{master}|{want_height}");
    if cache == CoverCache::Disk
        && let Some((path, meta)) = store.cached_video(&key)
    {
        return Ok(Spec {
            source: Source::File(path),
            meta,
            save: None,
        });
    }
    let text = client.get(master).send().await?.error_for_status()?.text().await?;
    let variants = hls::variants(&text, master);
    let v = hls::choose(&variants, want_height).context("the cover stream has no playable variant")?;
    let meta = VideoMeta {
        width: v.width & !1,
        height: v.height & !1,
        fps: v.fps,
    };
    let save = (cache == CoverCache::Disk).then(|| {
        store.save_meta(&key, meta);
        let done = store.video_path(&key);
        Save {
            part: done.with_extension("part"),
            done,
        }
    });
    Ok(Spec {
        source: Source::Stream(v.uri.clone()),
        meta,
        save,
    })
}

impl Player {
    pub fn start(spec: Spec, wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let inner = shared.clone();
        let _ = thread::Builder::new().name("rhylo-cover".into()).spawn(move || run(&inner, spec, &wake));
        Self { shared }
    }

    pub fn take(&self) -> Option<Frame> {
        self.shared.latest.lock().ok()?.take()
    }

    pub fn recycle(&self, data: Vec<u8>) {
        if let Ok(mut spare) = self.shared.spare.lock()
            && spare.len() < 3
        {
            spare.push(data);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    pub fn started(&self) -> bool {
        self.shared.frames.load(Ordering::Relaxed) > 0
    }

    pub fn failed(&self) -> Option<String> {
        self.shared.failed.lock().ok()?.clone()
    }

    pub fn take_saved(&self) -> bool {
        self.shared.saved.swap(false, Ordering::Relaxed)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Ok(mut child) = self.shared.child.lock()
            && let Some(c) = child.as_mut()
        {
            let _ = c.kill();
        }
    }
}

fn command(source: &Source, meta: VideoMeta, save: Option<&Save>) -> Command {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    match source {
        Source::Stream(url) => {
            cmd.args(["-reconnect", "1", "-reconnect_streamed", "1", "-i", url]);
        }
        Source::File(path) => {
            cmd.args(["-stream_loop", "-1", "-i"]).arg(path);
        }
    }
    if let Some(s) = save {
        cmd.args(["-map", "0:v:0", "-c", "copy", "-movflags", "+faststart", "-f", "mp4", "-y"]).arg(&s.part);
    }
    cmd.args(["-map", "0:v:0", "-an", "-sn", "-vf"])
        .arg(format!("scale={}:{}:out_range=tv:flags=bilinear", meta.width, meta.height))
        .args(["-pix_fmt", "yuv420p", "-f", "rawvideo", "pipe:1"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

fn fail(shared: &Shared, msg: String, wake: &dyn Fn()) {
    if let Ok(mut f) = shared.failed.lock() {
        *f = Some(msg);
    }
    wake();
}

fn run(shared: &Shared, spec: Spec, wake: &dyn Fn()) {
    let meta = spec.meta;
    let mut source = spec.source;
    let mut save = spec.save;
    let mut attempts = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        let mut child = match command(&source, meta, save.as_ref()).spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return fail(shared, "animated covers need ffmpeg".into(), wake),
            Err(e) => return fail(shared, format!("could not start ffmpeg: {e}"), wake),
        };
        let stdout = child.stdout.take();
        let stderr = child.stderr.take().map(|mut err| {
            thread::spawn(move || {
                let mut text = String::new();
                let _ = err.read_to_string(&mut text);
                text
            })
        });
        if let Ok(mut slot) = shared.child.lock() {
            *slot = Some(child);
        }
        if shared.stop.load(Ordering::Relaxed) {
            kill(shared);
        }
        let got = stdout.map(|out| pump(shared, out, meta, wake)).unwrap_or(0);
        let status = shared.child.lock().ok().and_then(|mut c| c.take()).and_then(|mut c| c.wait().ok());
        let errors = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
        if shared.stop.load(Ordering::Relaxed) {
            break;
        }
        let ok = status.is_some_and(|s| s.success());
        if let Some(s) = save.take() {
            if ok && got > 0 && std::fs::rename(&s.part, &s.done).is_ok() {
                shared.saved.store(true, Ordering::Relaxed);
                source = Source::File(s.done);
            } else {
                let _ = std::fs::remove_file(&s.part);
                save = Some(s);
            }
        }
        attempts = if got > 0 { 0 } else { attempts + 1 };
        if attempts >= 2 {
            let reason = errors.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("the stream ended before its first frame");
            return fail(shared, format!("could not play the animated cover: {}", reason.trim()), wake);
        }
    }
}

fn kill(shared: &Shared) {
    if let Ok(mut child) = shared.child.lock()
        && let Some(c) = child.as_mut()
    {
        let _ = c.kill();
    }
}

fn pump(shared: &Shared, mut out: ChildStdout, meta: VideoMeta, wake: &dyn Fn()) -> u64 {
    let size = (meta.width * meta.height * 3 / 2) as usize;
    let interval = Duration::from_secs_f64(1.0 / meta.fps.max(1.0) as f64);
    let mut next = Instant::now();
    let mut count = 0;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return count;
        }
        if shared.paused.load(Ordering::Relaxed) {
            while shared.paused.load(Ordering::Relaxed) && !shared.stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(30));
            }
            next = Instant::now();
        }
        let mut buf = shared.spare.lock().ok().and_then(|mut s| s.pop()).filter(|b| b.len() == size).unwrap_or_else(|| vec![0; size]);
        if out.read_exact(&mut buf).is_err() {
            return count;
        }
        let now = Instant::now();
        if next > now {
            thread::sleep(next - now);
        } else if now - next > interval * 4 {
            next = now;
        }
        next += interval;
        let frame = Frame {
            width: meta.width,
            height: meta.height,
            data: buf,
        };
        let old = shared.latest.lock().ok().and_then(|mut l| l.replace(frame));
        if let Some(old) = old
            && let Ok(mut spare) = shared.spare.lock()
            && spare.len() < 3
        {
            spare.push(old.data);
        }
        count += 1;
        shared.frames.fetch_add(1, Ordering::Relaxed);
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn streams_and_decodes_live() {
        let dir = std::env::temp_dir().join(format!("rhylo-covers-play-{}", std::process::id()));
        let store = Store::new(dir);
        let client = crate::providers::http_client();
        let artists = vec!["Gorillaz".to_string()];
        let found = super::super::lookup(&client, &store, &super::super::apple::Query { artists: &artists, album: "Plastic Beach", title: "" }, 30).await.unwrap().unwrap();
        let spec = prepare(&client, &store, found.tall.as_deref().unwrap(), 1440, CoverCache::Disk).await.unwrap();
        assert_eq!((spec.meta.width, spec.meta.height), (1080, 1440));
        assert!(matches!(spec.source, Source::Stream(_)) && spec.save.is_some());
        let part = spec.save.clone().unwrap().part;
        let started = Instant::now();
        let player = Player::start(spec, || {});
        while !player.started() && player.failed().is_none() && started.elapsed() < Duration::from_secs(15) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(player.failed(), None);
        eprintln!("first frame after {:?}", started.elapsed());
        let frame = player.take().unwrap();
        assert_eq!(frame.data.len(), 1080 * 1440 * 3 / 2);
        assert!(frame.data.iter().any(|b| *b > 20));
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(part.exists());
        drop(player);
        store.clear().unwrap();
    }
}
