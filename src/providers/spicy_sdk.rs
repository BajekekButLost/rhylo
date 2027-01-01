use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, watch};

use super::{ProviderError, ProviderResult};
pub use crate::spicy_bridge::PointerKind;
use crate::spicy_bridge::{Inbound, Method, Outbound};

type Waker = Box<dyn Fn() + Send + Sync>;

static BRIDGE: Mutex<Option<Arc<Bridge>>> = Mutex::new(None);
static ENABLED: AtomicBool = AtomicBool::new(true);
static EMBEDDED: AtomicBool = AtomicBool::new(false);
static KEEP_SECS: AtomicU64 = AtomicU64::new(6 * 60 * 60);
static CHALLENGE_ACTIVE: AtomicBool = AtomicBool::new(false);
static CHALLENGE_EVENTS: AtomicU64 = AtomicU64::new(0);
static FRAME_SEQ: AtomicU64 = AtomicU64::new(0);
static WAKER: Mutex<Option<Waker>> = Mutex::new(None);

#[derive(Debug)]
pub struct ChallengeFrame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const STOPPED: &str = "the Spicy Lyrics helper stopped";
const CLOSED: &str = "the Spicy Lyrics helper was closed";
const CRASHED: &str = "the Spicy Lyrics helper stopped unexpectedly";
const TOO_SLOW: &str = "Spicy Lyrics took too long to answer";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

static PRETEND: Mutex<Option<Arc<ChallengeFrame>>> = Mutex::new(None);

pub fn pretend(check: Option<image::RgbaImage>) {
    let frame = check.map(|img| {
        Arc::new(ChallengeFrame {
            seq: FRAME_SEQ.fetch_add(1, Ordering::Relaxed) + 1,
            width: img.width(),
            height: img.height(),
            rgba: img.into_raw(),
        })
    });
    let changed = frame.is_some() || pretending();
    *lock(&PRETEND) = frame;
    if changed {
        wake();
    }
}

pub fn pretending() -> bool {
    lock(&PRETEND).is_some()
}

pub fn challenge_active() -> bool {
    CHALLENGE_ACTIVE.load(Ordering::Relaxed) || pretending()
}

pub fn challenge_events() -> u64 {
    CHALLENGE_EVENTS.load(Ordering::Relaxed)
}

pub fn set_embedded(on: bool) {
    EMBEDDED.store(on, Ordering::Relaxed);
}

pub fn embedded() -> bool {
    EMBEDDED.load(Ordering::Relaxed)
}

pub fn on_challenge_change(wake: impl Fn() + Send + Sync + 'static) {
    *lock(&WAKER) = Some(Box::new(wake));
}

fn wake() {
    if let Some(w) = lock(&WAKER).as_ref() {
        w();
    }
}

fn current() -> Option<Arc<Bridge>> {
    lock(&BRIDGE).clone()
}

pub fn challenge_frame() -> Option<Arc<ChallengeFrame>> {
    let pretend = lock(&PRETEND).clone();
    pretend.or_else(|| current()?.frame())
}

pub fn pointer(kind: PointerKind, x: f64, y: f64) {
    if pretending() {
        if kind == PointerKind::Up {
            pretend(None);
        }
        return;
    }
    if let Some(b) = current() {
        b.pointer(kind, x, y);
    }
}

pub fn dismiss() {
    if pretending() {
        return pretend(None);
    }
    if let Some(b) = current() {
        b.dismiss();
    }
}

fn decode_frame(png: &str) -> Option<ChallengeFrame> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(png.trim()).ok()?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?.into_rgba8();
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    Some(ChallengeFrame {
        seq: FRAME_SEQ.fetch_add(1, Ordering::Relaxed) + 1,
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::SeqCst);
    if !enabled && let Some(old) = lock(&BRIDGE).take() {
        old.shutdown();
    }
}

fn webview_dir() -> PathBuf {
    let dir = if cfg!(windows) { crate::config::state_dir() } else { crate::config::data_dir() };
    dir.join("spicy-webview")
}

pub async fn clear_check() -> std::io::Result<()> {
    let old = lock(&BRIDGE).take();
    if let Some(old) = old {
        old.stop_now().await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let mut tries = if cfg!(windows) { 20 } else { 1 };
    loop {
        tries -= 1;
        match tokio::fs::remove_dir_all(webview_dir()).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                if tries == 0 {
                    return Err(e);
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            _ => return Ok(()),
        }
    }
}

pub fn for_key(key: &str) -> ProviderResult<Arc<Bridge>> {
    if !ENABLED.load(Ordering::SeqCst) {
        return Err(ProviderError::NotConfigured("Spicy Lyrics is turned off".into()));
    }
    let mut slot = lock(&BRIDGE);
    if let Some(b) = slot.as_ref().filter(|b| b.key == key) {
        return Ok(b.clone());
    }
    let exe = std::env::current_exe()
        .map_err(|e| ProviderError::Unavailable(format!("couldn't find the Rhylo executable: {e}"), None))?;
    let mut command: Vec<OsString> = Vec::new();
    if let Some(run) = systemd_run() {
        command.extend([run.into_os_string(), "--user".into(), "--scope".into(), "--quiet".into(), "--collect".into(), "--".into()]);
    }
    command.extend([exe.into_os_string(), "spicy-bridge".into()]);
    let bridge = Arc::new(
        Bridge::new(command, key.to_string(), webview_dir(), Timeouts::default()).embedded(embedded()),
    );
    if let Some(old) = slot.replace(bridge.clone()) {
        old.shutdown();
    }
    Ok(bridge)
}

fn systemd_run() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    if !PathBuf::from(runtime).join("systemd/private").exists() {
        return None;
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join("systemd-run"))
        .find(|p| p.is_file())
}

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    pub call: Duration,
    pub challenge: Duration,
    pub after_challenge: Duration,
    pub idle: Option<Duration>,
    pub fail_fast: Duration,
    pub exit_grace: Duration,
}

pub fn set_keep(keep: Duration) {
    KEEP_SECS.store(keep.as_secs().max(1), Ordering::Relaxed);
}

fn keep() -> Duration {
    Duration::from_secs(KEEP_SECS.load(Ordering::Relaxed))
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            call: Duration::from_secs(75),
            challenge: Duration::from_secs(300),
            after_challenge: Duration::from_secs(20),
            idle: None,
            fail_fast: Duration::from_secs(30),
            exit_grace: Duration::from_secs(5),
        }
    }
}

pub struct Bridge {
    command: Vec<OsString>,
    key: String,
    data_dir: PathBuf,
    timeouts: Timeouts,
    embed: bool,
    slot: Mutex<Option<Arc<Conn>>>,
    next_id: AtomicU64,
    shared: Arc<Shared>,
}

struct Shared {
    failure: Mutex<Option<(String, Instant)>>,
    challenge: watch::Sender<bool>,
    frame: Mutex<Option<Arc<ChallengeFrame>>>,
    dismissed: AtomicBool,
}

impl Shared {
    fn recent_failure(&self, within: Duration) -> Option<String> {
        lock(&self.failure)
            .as_ref()
            .filter(|(_, at)| at.elapsed() < within)
            .map(|(m, _)| m.clone())
    }

    fn set_challenge(&self, active: bool) {
        let was = self.challenge.send_replace(active);
        if active && !was {
            CHALLENGE_EVENTS.fetch_add(1, Ordering::Relaxed);
        }
        if active != was {
            log::info!("the Spicy Lyrics check {}", if active { "is waiting for a click" } else { "is over" });
            self.dismissed.store(false, Ordering::Relaxed);
            CHALLENGE_ACTIVE.store(active, Ordering::Relaxed);
        }
        if !active {
            lock(&self.frame).take();
        }
        if active != was {
            wake();
        }
    }

    fn set_frame(&self, png: &str) {
        if self.dismissed.load(Ordering::Relaxed) {
            return;
        }
        if let Some(frame) = decode_frame(png) {
            *lock(&self.frame) = Some(Arc::new(frame));
            wake();
        }
    }
}

type Reply = oneshot::Sender<ProviderResult<Value>>;

struct ConnState {
    alive: bool,
    pending: HashMap<u64, Reply>,
    last_used: Instant,
}

struct Conn {
    state: Mutex<ConnState>,
    writer: Mutex<Option<mpsc::UnboundedSender<String>>>,
    child: Mutex<Option<Child>>,
}

impl Conn {
    fn alive(&self) -> bool {
        lock(&self.state).alive
    }

    fn send(&self, line: String) -> bool {
        lock(&self.writer).as_ref().is_some_and(|w| w.send(line).is_ok())
    }

    fn finish(&self, id: u64, result: ProviderResult<Value>) {
        let mut st = lock(&self.state);
        st.last_used = Instant::now();
        if let Some(reply) = st.pending.remove(&id) {
            let _ = reply.send(result);
        }
    }

    fn forget(&self, id: u64) {
        let mut st = lock(&self.state);
        st.pending.remove(&id);
        st.last_used = Instant::now();
    }

    fn fail_all(&self, message: &str) {
        let pending: Vec<Reply> = {
            let mut st = lock(&self.state);
            st.alive = false;
            st.pending.drain().map(|(_, r)| r).collect()
        };
        for reply in pending {
            let _ = reply.send(Err(ProviderError::Unavailable(message.to_string(), None)));
        }
        lock(&self.writer).take();
    }

    fn close(self: &Arc<Self>, grace: Duration) {
        self.fail_all(CLOSED);
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                let conn = self.clone();
                handle.spawn(async move {
                    tokio::time::sleep(grace).await;
                    conn.reap(Duration::ZERO).await;
                });
            }
            Err(_) => {
                if let Some(mut child) = lock(&self.child).take() {
                    let _ = child.start_kill();
                }
            }
        }
    }

    async fn reap(&self, wait: Duration) {
        let Some(mut child) = lock(&self.child).take() else { return };
        if tokio::time::timeout(wait, child.wait()).await.is_err() {
            let _ = child.start_kill();
            let _ = child.wait().await;
        }
    }
}

impl Bridge {
    pub fn new(command: Vec<OsString>, key: String, data_dir: PathBuf, timeouts: Timeouts) -> Self {
        let (challenge, _) = watch::channel(false);
        Self {
            command,
            key,
            data_dir,
            timeouts,
            embed: false,
            slot: Mutex::new(None),
            next_id: AtomicU64::new(1),
            shared: Arc::new(Shared {
                failure: Mutex::new(None),
                challenge,
                frame: Mutex::new(None),
                dismissed: AtomicBool::new(false),
            }),
        }
    }

    pub fn embedded(mut self, on: bool) -> Self {
        self.embed = on;
        self
    }

    pub fn shutdown(&self) {
        if let Some(conn) = lock(&self.slot).take() {
            conn.close(self.timeouts.exit_grace);
        }
        lock(&self.shared.frame).take();
    }

    async fn stop_now(&self) {
        let conn = lock(&self.slot).take();
        lock(&self.shared.frame).take();
        if let Some(conn) = conn {
            conn.fail_all(CLOSED);
            conn.reap(Duration::ZERO).await;
        }
    }

    pub fn frame(&self) -> Option<Arc<ChallengeFrame>> {
        lock(&self.shared.frame).clone()
    }

    pub fn pointer(&self, kind: PointerKind, x: f64, y: f64) -> bool {
        self.send_live(&Inbound::Pointer { kind, x, y })
    }

    pub fn dismiss(&self) -> bool {
        self.shared.dismissed.store(true, Ordering::Relaxed);
        let had = lock(&self.shared.frame).take().is_some();
        if had {
            wake();
        }
        self.send_live(&Inbound::Dismiss)
    }

    fn send_live(&self, message: &Inbound) -> bool {
        let Some(conn) = lock(&self.slot).as_ref().filter(|c| c.alive()).cloned() else { return false };
        serde_json::to_string(message).is_ok_and(|line| conn.send(line))
    }

    pub async fn get_lyrics(&self, id: &str) -> ProviderResult<Value> {
        self.call(Method::GetLyrics, Value::String(id.to_string())).await
    }

    pub async fn search(&self, query: Value) -> ProviderResult<Value> {
        self.call(Method::Search, query).await
    }

    pub async fn call(&self, method: Method, arg: Value) -> ProviderResult<Value> {
        let (conn, id, rx) = self.submit(method, arg)?;
        self.wait(&conn, id, rx).await
    }

    fn submit(&self, method: Method, arg: Value) -> ProviderResult<(Arc<Conn>, u64, oneshot::Receiver<ProviderResult<Value>>)> {
        if let Some(message) = self.shared.recent_failure(self.timeouts.fail_fast) {
            return Err(ProviderError::Unavailable(message, None));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let line = serde_json::to_string(&Inbound::Call { id, method, arg })
            .map_err(|e| ProviderError::Parse(e.to_string()))?;
        for _ in 0..2 {
            let conn = {
                let mut slot = lock(&self.slot);
                match slot.as_ref().filter(|c| c.alive()) {
                    Some(c) => c.clone(),
                    None => {
                        let c = self.spawn()?;
                        *slot = Some(c.clone());
                        c
                    }
                }
            };
            let (tx, rx) = oneshot::channel();
            {
                let mut st = lock(&conn.state);
                if !st.alive {
                    continue;
                }
                st.pending.insert(id, tx);
                st.last_used = Instant::now();
            }
            if conn.send(line.clone()) {
                return Ok((conn, id, rx));
            }
            conn.forget(id);
            return Err(ProviderError::Unavailable(STOPPED.into(), None));
        }
        Err(ProviderError::Unavailable(STOPPED.into(), None))
    }

    async fn wait(&self, conn: &Conn, id: u64, mut rx: oneshot::Receiver<ProviderResult<Value>>) -> ProviderResult<Value> {
        let start = tokio::time::Instant::now();
        let longest = start + self.timeouts.challenge;
        let mut deadline = start + self.timeouts.call;
        let mut challenge = self.shared.challenge.subscribe();
        loop {
            let limit = if *challenge.borrow_and_update() { longest } else { deadline };
            tokio::select! {
                result = &mut rx => {
                    return result.unwrap_or_else(|_| Err(ProviderError::Unavailable(STOPPED.into(), None)));
                }
                Ok(()) = challenge.changed() => {
                    if !*challenge.borrow() {
                        deadline = deadline
                            .max(tokio::time::Instant::now() + self.timeouts.after_challenge)
                            .min(longest);
                    }
                }
                _ = tokio::time::sleep_until(limit) => {
                    conn.forget(id);
                    return Err(ProviderError::Unavailable(TOO_SLOW.into(), None));
                }
            }
        }
    }

    fn spawn(&self) -> ProviderResult<Arc<Conn>> {
        let (program, args) = self
            .command
            .split_first()
            .ok_or_else(|| ProviderError::NotConfigured("no Spicy Lyrics helper command".into()))?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| ProviderError::Unavailable(format!("couldn't start the Spicy Lyrics helper: {e}"), None))?;
        log::info!("started the Spicy Lyrics helper, process {}", child.id().unwrap_or_default());
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.start_kill();
            return Err(ProviderError::Unavailable(STOPPED.into(), None));
        };
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(complaints(stderr));
        }
        let init = serde_json::to_string(&Inbound::Init {
            key: self.key.clone(),
            data_dir: self.data_dir.to_string_lossy().into_owned(),
            embed: self.embed,
        })
        .map_err(|e| ProviderError::Parse(e.to_string()))?;
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(init);
        let conn = Arc::new(Conn {
            state: Mutex::new(ConnState {
                alive: true,
                pending: HashMap::new(),
                last_used: Instant::now(),
            }),
            writer: Mutex::new(Some(tx)),
            child: Mutex::new(Some(child)),
        });
        tokio::spawn(write_loop(stdin, rx));
        tokio::spawn(read_loop(conn.clone(), self.shared.clone(), stdout, self.timeouts.exit_grace));
        tokio::spawn(idle_loop(conn.clone(), self.timeouts.idle, self.timeouts.exit_grace));
        Ok(conn)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn write_loop(mut stdin: ChildStdin, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(mut line) = rx.recv().await {
        line.push('\n');
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            break;
        }
    }
}

async fn complaints(stderr: ChildStderr) {
    let mut lines = BufReader::new(stderr).split(b'\n');
    while let Ok(Some(line)) = lines.next_segment().await {
        if let Some(own) = String::from_utf8_lossy(&line).strip_prefix("spicy-bridge: ") {
            log::warn!("the Spicy Lyrics helper says: {own}");
        }
    }
}

async fn read_loop(conn: Arc<Conn>, shared: Arc<Shared>, stdout: ChildStdout, grace: Duration) {
    let mut lines = BufReader::new(stdout).lines();
    let mut fatal = None;
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(msg) = serde_json::from_str::<Outbound>(&line) else { continue };
        match msg {
            Outbound::Ready => {}
            Outbound::Frame { png, .. } => shared.set_frame(&png),
            Outbound::Challenge { active, .. } => shared.set_challenge(active),
            Outbound::Ok { id, body } => conn.finish(id, Ok(body)),
            Outbound::Err { id, code, message, status, .. } => conn.finish(id, Err(map_error(&code, &message, status))),
            Outbound::Fatal { message } => {
                fatal = Some(if message.trim().is_empty() { CRASHED.to_string() } else { message });
                break;
            }
        }
    }
    let message = fatal.or_else(|| conn.alive().then(|| CRASHED.to_string()));
    if let Some(m) = &message {
        log::warn!("the Spicy Lyrics helper stopped: {m}");
        *lock(&shared.failure) = Some((m.clone(), Instant::now()));
    }
    conn.fail_all(message.as_deref().unwrap_or(CLOSED));
    shared.set_challenge(false);
    conn.reap(grace).await;
}

async fn idle_loop(conn: Arc<Conn>, fixed: Option<Duration>, grace: Duration) {
    loop {
        let idle = fixed.unwrap_or_else(keep);
        let tick = (idle / 4).clamp(Duration::from_millis(10), Duration::from_secs(30));
        tokio::time::sleep(tick).await;
        let expired = {
            let st = lock(&conn.state);
            if !st.alive {
                return;
            }
            st.pending.is_empty() && st.last_used.elapsed() >= idle
        };
        if expired {
            log::info!("closing the idle Spicy Lyrics helper");
            conn.close(grace);
            return;
        }
    }
}

fn describe(code: &str) -> &'static str {
    match code {
        "rate_limited" | "upstream_rate_limited" => "rate limited",
        "key_refused" => "Spicy Lyrics refused the key",
        "not_approved" => "the Spicy Lyrics app isn't approved yet",
        "wrong_app_type" => "this key belongs to a Server app, which only works on /v1",
        "origin_not_allowed" => "the Spicy Lyrics app doesn't allow Rhylo",
        "endpoint_disabled" => "this Spicy Lyrics method isn't switched on for the key",
        "missing_scope" => "the Spicy Lyrics key can't read lyrics",
        "invalid_argument" => "the key, track id or search was malformed",
        "sdk_outdated" => "the Spicy Lyrics SDK is outdated",
        "timeout" => "Spicy Lyrics didn't answer in time",
        "network_error" => "Spicy Lyrics couldn't be reached",
        "invalid_response" => "Spicy Lyrics sent an answer the SDK couldn't read",
        "challenge_failed" => "the Spicy Lyrics verification failed or timed out",
        "challenge_unavailable" => "the Spicy Lyrics verification couldn't load",
        "verification_failed" => "Spicy Lyrics couldn't verify this session",
        "check_unavailable" | "verification_unavailable" => "Spicy Lyrics couldn't check the key just then",
        "server_busy" => "Spicy Lyrics is busy",
        "upstream_unavailable" | "upstream_error" => "the Spicy Lyrics lyrics source is unavailable",
        "internal_error" => "Spicy Lyrics had an internal error",
        "frame_blocked" => "the Spicy Lyrics frame didn't load",
        "destroyed" => "the Spicy Lyrics client was closed",
        _ => "",
    }
}
pub fn map_error(code: &str, message: &str, status: u16) -> ProviderError {
    let text = [message.trim(), describe(code), code, "Spicy Lyrics returned an error"]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string();
    match code {
        "lyrics_not_found" | "track_not_found" => ProviderError::NotFound,
        "rate_limited" | "upstream_rate_limited" => ProviderError::RateLimited(None),
        "key_refused" | "not_approved" | "wrong_app_type" | "origin_not_allowed" | "endpoint_disabled"
        | "missing_scope" | "invalid_argument" | "sdk_outdated" => ProviderError::NotConfigured(text),
        "timeout" | "network_error" | "invalid_response" | "challenge_failed" | "challenge_unavailable"
        | "verification_failed" | "check_unavailable" | "verification_unavailable" | "server_busy"
        | "upstream_unavailable" | "upstream_error" | "internal_error" | "frame_blocked" | "destroyed" => {
            ProviderError::Unavailable(text, None)
        }
        _ => ProviderError::Http(status, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(script: &str, timeouts: Timeouts) -> Bridge {
        Bridge::new(
            vec!["sh".into(), "-c".into(), script.into()],
            "sl_pk_test".into(),
            PathBuf::from("/nonexistent/spicy-webview"),
            timeouts,
        )
    }

    fn quick() -> Timeouts {
        Timeouts {
            call: Duration::from_secs(5),
            challenge: Duration::from_secs(10),
            after_challenge: Duration::from_secs(5),
            idle: Some(Duration::from_secs(60)),
            fail_fast: Duration::from_secs(30),
            exit_grace: Duration::from_millis(200),
        }
    }

    const ECHO_OK: &str = r#"read init; printf '{"t":"ready"}\n'; while read line; do id=$(printf '%s' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/'); printf '{"t":"ok","id":%s,"body":{"echo":%s}}\n' "$id" "$id"; done"#;

    #[tokio::test]
    async fn returns_ok_bodies_by_id() {
        let b = fake(ECHO_OK, quick());
        let first = b.get_lyrics("abc").await.unwrap();
        let second = b.search(serde_json::json!({"title": "x", "limit": 10})).await.unwrap();
        assert_eq!(first["echo"], 1);
        assert_eq!(second["echo"], 2);
    }

    #[tokio::test]
    async fn sends_init_then_call() {
        let b = fake(r#"read init; read call; printf '{"t":"ok","id":1,"body":{"init":%s,"call":%s}}\n' "$init" "$call"; cat >/dev/null"#, quick());
        let body = b.get_lyrics("4PTG3Z6ehGkBFwjybzWkR8").await.unwrap();
        assert_eq!(body["init"]["t"], "init");
        assert_eq!(body["init"]["key"], "sl_pk_test");
        assert_eq!(body["init"]["dataDir"], "/nonexistent/spicy-webview");
        assert_eq!(body["init"]["embed"], false);
        assert_eq!(body["call"]["method"], "getLyrics");
        assert_eq!(body["call"]["arg"], "4PTG3Z6ehGkBFwjybzWkR8");
    }

    #[tokio::test]
    async fn embedded_bridge_asks_for_frames() {
        let b = fake(r#"read init; read call; printf '{"t":"ok","id":1,"body":{"init":%s}}\n' "$init"; cat >/dev/null"#, quick()).embedded(true);
        let body = b.get_lyrics("a").await.unwrap();
        assert_eq!(body["init"]["embed"], true);
    }

    fn png_frame(w: u32, h: u32) -> String {
        use base64::Engine;
        let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8 * 10, y as u8 * 20, 200, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        base64::engine::general_purpose::STANDARD.encode(out.into_inner())
    }

    async fn first_frame(b: &Bridge) -> Arc<ChallengeFrame> {
        for _ in 0..200 {
            if let Some(f) = b.frame() {
                return f;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no frame arrived");
    }

    #[test]
    fn decodes_frames_and_rejects_garbage() {
        let f = decode_frame(&png_frame(4, 2)).unwrap();
        assert_eq!((f.width, f.height), (4, 2));
        assert_eq!(f.rgba.len(), 4 * 2 * 4);
        assert_eq!(&f.rgba[4 * 4 + 4..4 * 4 + 8], &[10, 20, 200, 255]);
        let g = decode_frame(&png_frame(4, 2)).unwrap();
        assert!(g.seq > f.seq);
        assert!(decode_frame("not base64!").is_none());
        assert!(decode_frame("aGVsbG8=").is_none());
    }

    #[tokio::test]
    async fn frames_are_kept_while_the_check_runs_and_pointer_lines_are_written() {
        let script = format!(
            r#"read init; read call; printf '{{"t":"challenge","active":true}}\n{{"t":"frame","width":3,"height":2,"png":"{}"}}\n'; read p; printf '{{"t":"challenge","active":false}}\n{{"t":"ok","id":1,"body":{{"pointer":%s}}}}\n' "$p"; cat >/dev/null"#,
            png_frame(3, 2)
        );
        let b = Arc::new(fake(&script, quick()).embedded(true));
        assert!(!b.pointer(PointerKind::Move, 1.0, 1.0));
        let call = tokio::spawn({
            let b = b.clone();
            async move { b.get_lyrics("a").await }
        });
        let frame = first_frame(&b).await;
        assert_eq!((frame.width, frame.height), (3, 2));
        assert!(b.pointer(PointerKind::Down, 12.5, 30.0));
        let body = call.await.unwrap().unwrap();
        assert_eq!(body["pointer"]["t"], "pointer");
        assert_eq!(body["pointer"]["kind"], "down");
        assert_eq!(body["pointer"]["x"], 12.5);
        assert_eq!(body["pointer"]["y"], 30.0);
        assert!(b.frame().is_none());
    }

    #[tokio::test]
    async fn dismiss_hides_the_frame_and_tells_the_helper() {
        let script = format!(
            r#"read init; read call; printf '{{"t":"challenge","active":true}}\n{{"t":"frame","width":3,"height":2,"png":"{0}"}}\n'; read d; printf '{{"t":"frame","width":3,"height":2,"png":"{0}"}}\n{{"t":"challenge","active":false,"dismissed":true}}\n{{"t":"ok","id":1,"body":{{"dismiss":%s}}}}\n' "$d"; cat >/dev/null"#,
            png_frame(3, 2)
        );
        let b = Arc::new(fake(&script, quick()).embedded(true));
        assert!(!b.dismiss());
        let call = tokio::spawn({
            let b = b.clone();
            async move { b.get_lyrics("a").await }
        });
        first_frame(&b).await;
        assert!(b.dismiss());
        assert!(b.frame().is_none());
        let body = call.await.unwrap().unwrap();
        assert_eq!(body["dismiss"]["t"], "dismiss");
        assert!(b.frame().is_none());
    }

    #[tokio::test]
    async fn helper_exit_clears_the_frame() {
        let script = format!(
            r#"read init; read call; printf '{{"t":"challenge","active":true}}\n{{"t":"frame","width":3,"height":2,"png":"{}"}}\n'; read x; exit 3"#,
            png_frame(3, 2)
        );
        let b = Arc::new(fake(&script, quick()).embedded(true));
        let call = tokio::spawn({
            let b = b.clone();
            async move { b.get_lyrics("a").await }
        });
        first_frame(&b).await;
        assert!(b.pointer(PointerKind::Leave, 0.0, 0.0));
        assert!(matches!(call.await.unwrap(), Err(ProviderError::Unavailable(m, None)) if m == CRASHED));
        assert!(b.frame().is_none());
    }

    #[tokio::test]
    async fn maps_err_lines() {
        let b = fake(
            r#"read init; read a; printf '{"t":"err","id":1,"code":"lyrics_not_found","message":"","status":404,"retryable":false}\n'; read a; printf '{"t":"err","id":2,"code":"key_refused","message":"key revoked","status":403,"retryable":false}\n'; read a; printf '{"t":"err","id":3,"code":"challenge_failed","status":0}\n'; cat >/dev/null"#,
            quick(),
        );
        assert!(matches!(b.get_lyrics("a").await, Err(ProviderError::NotFound)));
        assert!(matches!(b.get_lyrics("b").await, Err(ProviderError::NotConfigured(m)) if m == "key revoked"));
        assert!(matches!(b.get_lyrics("c").await, Err(ProviderError::Unavailable(m, None)) if m.contains("verification failed")));
    }

    #[test]
    fn maps_error_codes() {
        assert!(matches!(map_error("track_not_found", "", 404), ProviderError::NotFound));
        assert!(matches!(map_error("upstream_rate_limited", "", 429), ProviderError::RateLimited(None)));
        assert!(matches!(map_error("sdk_outdated", "", 0), ProviderError::NotConfigured(m) if !m.is_empty()));
        assert!(matches!(map_error("frame_blocked", "", 0), ProviderError::Unavailable(m, None) if m.contains("frame")));
        assert!(matches!(map_error("invalid_track_id", "", 400), ProviderError::Http(400, m) if m == "invalid_track_id"));
        assert!(matches!(map_error("weird", "boom", 500), ProviderError::Http(500, m) if m == "boom"));
    }

    #[tokio::test]
    async fn fatal_fails_pending_and_fails_fast() {
        let dir = std::env::temp_dir().join(format!("rhylo-spicy-sdk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let count = dir.join("spawns");
        let _ = std::fs::remove_file(&count);
        let script = format!(r#"echo x >> '{}'; read init; read call; printf '{{"t":"fatal","message":"webkit missing"}}\n'"#, count.display());
        let mut t = quick();
        t.fail_fast = Duration::from_millis(300);
        let b = fake(&script, t);
        assert!(matches!(b.get_lyrics("a").await, Err(ProviderError::Unavailable(m, None)) if m == "webkit missing"));
        assert!(matches!(b.get_lyrics("b").await, Err(ProviderError::Unavailable(m, None)) if m == "webkit missing"));
        assert_eq!(std::fs::read_to_string(&count).unwrap().lines().count(), 1);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(matches!(b.get_lyrics("c").await, Err(ProviderError::Unavailable(m, None)) if m == "webkit missing"));
        assert_eq!(std::fs::read_to_string(&count).unwrap().lines().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn unexpected_exit_fails_pending() {
        let b = fake("read init; read call; exit 3", quick());
        assert!(matches!(b.get_lyrics("a").await, Err(ProviderError::Unavailable(m, None)) if m == CRASHED));
    }

    #[tokio::test]
    async fn times_out_without_answer() {
        let mut t = quick();
        t.call = Duration::from_millis(200);
        let b = fake("cat >/dev/null", t);
        assert!(matches!(b.get_lyrics("a").await, Err(ProviderError::Unavailable(m, None)) if m == TOO_SLOW));
    }

    #[tokio::test]
    async fn active_challenge_extends_the_wait() {
        let mut t = quick();
        t.call = Duration::from_millis(200);
        let b = fake(
            r#"read init; read call; printf '{"t":"challenge","active":true}\n'; sleep 0.6; printf '{"t":"challenge","active":false}\n{"t":"ok","id":1,"body":{"done":true}}\n'; cat >/dev/null"#,
            t,
        );
        let before = challenge_events();
        let body = b.get_lyrics("a").await.unwrap();
        assert_eq!(body["done"], true);
        assert!(challenge_events() > before);
    }

    #[tokio::test]
    async fn idle_shutdown_respawns_on_next_call() {
        let mut t = quick();
        t.idle = Some(Duration::from_millis(150));
        let b = fake(ECHO_OK, t);
        assert_eq!(b.get_lyrics("a").await.unwrap()["echo"], 1);
        let first = lock(&b.slot).clone().unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(!first.alive());
        assert!(lock(&first.child).is_none());
        assert_eq!(b.get_lyrics("b").await.unwrap()["echo"], 2);
        let second = lock(&b.slot).clone().unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[tokio::test]
    async fn shutdown_fails_pending_calls() {
        let b = Arc::new(fake("cat >/dev/null", quick()));
        let call = tokio::spawn({
            let b = b.clone();
            async move { b.get_lyrics("a").await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        b.shutdown();
        assert!(matches!(call.await.unwrap(), Err(ProviderError::Unavailable(m, None)) if m == CLOSED));
    }
}
