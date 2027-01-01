use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::own::{self, Matrix};
use super::hls;
use super::store::{Store, VideoMeta};
use crate::config::CoverCache;

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Stream(String),
    File(PathBuf),
    Own(PathBuf, Matrix),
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
    fetch: Mutex<Option<Child>>,
    ready: Mutex<Option<PathBuf>>,
}

const STALE: Duration = Duration::from_secs(2);

pub struct Player {
    shared: Arc<Shared>,
    decoder: Option<thread::Thread>,
}

pub async fn prepare(client: &reqwest::Client, store: &Store, master: &str, want_height: u32, cache: CoverCache) -> Result<Spec> {
    if own::is_local(master) {
        return own::spec_of(master, want_height).context("the artwork's files are gone");
    }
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
    let media = match client.get(&v.uri).send().await.and_then(|r| r.error_for_status()) {
        Ok(r) => r.text().await.ok(),
        Err(e) => {
            log::warn!("could not read the cover stream's playlist: {}", crate::logs::chain(&e));
            None
        }
    };
    let meta = VideoMeta {
        width: v.width & !1,
        height: v.height & !1,
        fps: v.fps,
        frames: media.as_deref().and_then(hls::duration).map(|d| (d * v.fps as f64).round() as u64).unwrap_or(0),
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
        if let (Source::Stream(url), Some(save)) = (&spec.source, &spec.save) {
            let inner = shared.clone();
            let (url, save, meta) = (url.clone(), save.clone(), spec.meta);
            let _ = thread::Builder::new().name("rhylo-cover-fetch".into()).spawn(move || download(&inner, &url, &save, meta));
        }
        let inner = shared.clone();
        let decoder = thread::Builder::new().name("rhylo-cover".into()).spawn(move || run(&inner, spec, &wake)).ok().map(|t| t.thread().clone());
        Self { shared, decoder }
    }

    fn rouse(&self) {
        if let Some(t) = self.decoder.as_ref() {
            t.unpark();
        }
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
        if self.shared.paused.swap(paused, Ordering::Relaxed) && !paused {
            self.rouse();
        }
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
        self.rouse();
        kill(&self.shared.child);
        kill(&self.shared.fetch);
    }
}

fn tolerance(meta: VideoMeta) -> u64 {
    (meta.fps.max(1.0) / 2.0).ceil() as u64
}

fn command(source: &Source, meta: VideoMeta, from: u64) -> Command {
    let mut cmd = crate::tools::ffmpeg();
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    if from > 0 {
        cmd.arg("-ss").arg(format!("{:.4}", (from as f64 - 0.5) / meta.fps.max(1.0) as f64));
    }
    match source {
        Source::Stream(url) => {
            cmd.args(["-reconnect", "1", "-reconnect_streamed", "1", "-i", url]);
        }
        Source::File(path) => {
            if from == 0 {
                cmd.args(["-stream_loop", "-1"]);
            }
            cmd.arg("-i").arg(path);
        }
        Source::Own(path, _) => {
            cmd.args(["-stream_loop", "-1", "-i"]).arg(path);
        }
    }
    let scale = format!("scale={}:{}:out_range=tv:flags=bilinear", meta.width, meta.height);
    let filter = match source {
        Source::Own(_, matrix) => format!("fps={},{scale}:in_color_matrix={}:out_color_matrix=bt709", meta.fps, matrix.name()),
        _ => scale,
    };
    cmd.args(["-map", "0:v:0", "-an", "-sn", "-vf"])
        .arg(filter)
        .args(["-pix_fmt", "yuv420p", "-f", "rawvideo", "pipe:1"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

fn fail(shared: &Shared, msg: String, wake: &dyn Fn()) {
    log::warn!("{msg}");
    if let Ok(mut f) = shared.failed.lock() {
        *f = Some(msg);
    }
    wake();
}

fn run(shared: &Shared, spec: Spec, wake: &dyn Fn()) {
    let meta = spec.meta;
    let mut source = spec.source;
    let mut pos = 0;
    let mut attempts = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        if let Some(path) = shared.ready.lock().ok().and_then(|mut r| r.take()) {
            source = Source::File(path);
        }
        let mut child = match command(&source, meta, pos).spawn() {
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
            kill(&shared.child);
        }
        let streaming = matches!(source, Source::Stream(_));
        let (got, cut) = stdout.map(|out| pump(shared, out, meta, streaming, wake)).unwrap_or((0, false));
        if cut {
            kill(&shared.child);
        }
        let _ = shared.child.lock().ok().and_then(|mut c| c.take()).and_then(|mut c| c.wait().ok());
        let errors = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
        if shared.stop.load(Ordering::Relaxed) {
            break;
        }
        let watched = pos + got;
        let short = meta.frames > 0 && watched + tolerance(meta) < meta.frames;
        if got > 0 {
            pos = if cut || short { watched } else { 0 };
        }
        attempts = if got > 0 || cut { 0 } else { attempts + 1 };
        if attempts >= 2 {
            let reason = errors.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("the stream ended before its first frame");
            return fail(shared, format!("could not play the animated cover: {}", reason.trim()), wake);
        }
    }
}

fn kill(slot: &Mutex<Option<Child>>) {
    if let Ok(mut child) = slot.lock()
        && let Some(c) = child.as_mut()
    {
        let _ = c.kill();
    }
}

fn download(shared: &Shared, url: &str, save: &Save, meta: VideoMeta) {
    let mut cmd = crate::tools::ffmpeg();
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i", url, "-map", "0:v:0", "-c", "copy", "-movflags", "+faststart", "-f", "mp4", "-y"])
        .arg(&save.part)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(child) = cmd.spawn() else { return };
    if let Ok(mut slot) = shared.fetch.lock() {
        *slot = Some(child);
    }
    let ok = loop {
        if shared.stop.load(Ordering::Relaxed) {
            kill(&shared.fetch);
        }
        let state = shared.fetch.lock().ok().and_then(|mut c| c.as_mut().map(|c| c.try_wait()));
        match state {
            Some(Ok(None)) => thread::sleep(Duration::from_millis(50)),
            Some(Ok(Some(status))) => break status.success(),
            _ => break false,
        }
    };
    let _ = shared.fetch.lock().ok().and_then(|mut c| c.take());
    if ok && !shared.stop.load(Ordering::Relaxed) && complete(&save.part, meta) && std::fs::rename(&save.part, &save.done).is_ok() {
        if let Ok(mut ready) = shared.ready.lock() {
            *ready = Some(save.done.clone());
        }
        log::debug!("saved an animated cover to {}", save.done.display());
        shared.saved.store(true, Ordering::Relaxed);
    } else {
        if !shared.stop.load(Ordering::Relaxed) {
            log::warn!("could not save an animated cover to {}", save.done.display());
        }
        let _ = std::fs::remove_file(&save.part);
    }
}

fn complete(path: &Path, meta: VideoMeta) -> bool {
    let out = crate::tools::ffprobe()
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let secs = out.ok().filter(|o| o.status.success()).and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| s.trim().parse::<f64>().ok());
    secs.is_some_and(|s| s * meta.fps as f64 + tolerance(meta) as f64 >= meta.frames.max(1) as f64)
}

fn pump(shared: &Shared, mut out: ChildStdout, meta: VideoMeta, streaming: bool, wake: &dyn Fn()) -> (u64, bool) {
    let size = (meta.width * meta.height * 3 / 2) as usize;
    let interval = Duration::from_secs_f64(1.0 / meta.fps.max(1.0) as f64);
    let mut next = Instant::now();
    let mut count = 0;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return (count, false);
        }
        if shared.paused.load(Ordering::Relaxed) {
            let since = Instant::now();
            while shared.paused.load(Ordering::Relaxed) && !shared.stop.load(Ordering::Relaxed) {
                thread::park();
            }
            if streaming && (since.elapsed() > STALE || shared.ready.lock().is_ok_and(|r| r.is_some())) {
                return (count, true);
            }
            next = Instant::now();
        }
        let mut buf = shared.spare.lock().ok().and_then(|mut s| s.pop()).filter(|b| b.len() == size).unwrap_or_else(|| vec![0; size]);
        if out.read_exact(&mut buf).is_err() {
            return (count, false);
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
        let found = super::super::lookup(&client, &store, &super::super::apple::Query { artists: &artists, album: "Plastic Beach", title: "" }, 30, true).await.unwrap().unwrap();
        let spec = prepare(&client, &store, found.tall.as_deref().unwrap(), 1440, CoverCache::Disk).await.unwrap();
        assert_eq!((spec.meta.width, spec.meta.height), (1080, 1440));
        assert!(spec.meta.frames > 0);
        assert!(matches!(spec.source, Source::Stream(_)) && spec.save.is_some());
        let done = spec.save.clone().unwrap().done;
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
        player.set_paused(true);
        while !player.take_saved() && started.elapsed() < Duration::from_secs(30) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(done.exists());
        assert!(complete(&done, store.cached_video(&format!("{}|1440", found.tall.as_deref().unwrap())).unwrap().1));
        player.set_paused(false);
        drop(player);
        store.clear().unwrap();
    }
}
