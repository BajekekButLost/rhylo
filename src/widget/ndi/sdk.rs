use std::ffi::{CStr, CString, c_char, c_float, c_int, c_void};
use std::path::PathBuf;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};

pub const FORMAT_NAME: &str = "BGRA with alpha";
const CONNECTION_WAIT: Duration = Duration::from_millis(250);
const FOURCC_BGRA: u32 = u32::from_le_bytes(*b"BGRA");
const PROGRESSIVE: c_int = 1;
const SYNTHESIZE_TIMECODE: i64 = i64::MAX;

#[repr(C)]
struct SendCreate {
    name: *const c_char,
    groups: *const c_char,
    clock_video: bool,
    clock_audio: bool,
}

#[repr(C)]
struct VideoFrame {
    xres: c_int,
    yres: c_int,
    fourcc: u32,
    frame_rate_n: c_int,
    frame_rate_d: c_int,
    picture_aspect_ratio: c_float,
    frame_format_type: c_int,
    timecode: i64,
    data: *const u8,
    line_stride: c_int,
    metadata: *const c_char,
    timestamp: i64,
}

type Instance = *mut c_void;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    Missing,
    Outdated(String),
    Refused,
    Taken(String),
}

impl std::error::Error for Fault {}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str("--ndi needs the NDI runtime (libndi.so.6), which isn't installed or isn't on the library path; get it from ndi.video or your distribution (e.g. ndi-sdk on the AUR), or point NDI_RUNTIME_DIR_V6 at its folder"),
            Self::Outdated(what) => write!(f, "the NDI runtime has no {what}; it may be too old, NDI 5 or newer is needed"),
            Self::Refused => f.write_str("the NDI runtime refused to start; it needs a CPU with SSE4.2"),
            Self::Taken(name) => write!(f, "the NDI runtime couldn't create the source “{name}”; another program on this computer may already use that name"),
        }
    }
}

struct Api {
    initialize: unsafe extern "C" fn() -> bool,
    destroy: unsafe extern "C" fn(),
    send_create: unsafe extern "C" fn(*const SendCreate) -> Instance,
    send_destroy: unsafe extern "C" fn(Instance),
    send_video_async: unsafe extern "C" fn(Instance, *const VideoFrame),
    connections: unsafe extern "C" fn(Instance, u32) -> c_int,
    tally: unsafe extern "C" fn(Instance, *mut Tally, u32) -> bool,
    source_name: unsafe extern "C" fn(Instance) -> *const Source,
    version: unsafe extern "C" fn() -> *const c_char,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub program: bool,
    pub preview: bool,
}

#[repr(C)]
struct Source {
    name: *const c_char,
    url: *const c_char,
}

unsafe fn text(s: *const c_char) -> Option<String> {
    (!s.is_null()).then(|| unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned())
}

fn short_version(full: &str) -> String {
    let number = full.split_whitespace().rev().find(|w| w.contains('.') && w.chars().all(|c| c.is_ascii_digit() || c == '.'));
    number.unwrap_or(full).to_string()
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for (var, file) in [("NDI_RUNTIME_DIR_V6", "libndi.so.6"), ("NDI_RUNTIME_DIR_V5", "libndi.so.5")] {
        if let Some(dir) = std::env::var_os(var) {
            out.push(PathBuf::from(dir).join(file));
        }
    }
    out.extend(["libndi.so.6", "libndi.so.5", "libndi.so"].map(PathBuf::from));
    out
}

unsafe fn symbol<T: Copy>(lib: *mut c_void, name: &CStr) -> Result<T> {
    let f = unsafe { libc::dlsym(lib, name.as_ptr()) };
    if f.is_null() {
        return Err(Fault::Outdated(name.to_string_lossy().into_owned()).into());
    }
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&f) })
}

impl Api {
    fn load() -> Result<Self> {
        let lib = candidates()
            .into_iter()
            .filter_map(|p| CString::new(p.into_os_string().into_encoded_bytes()).ok())
            .map(|p| {
                let lib = unsafe { libc::dlopen(p.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
                log::info!("NDI runtime {}: {}", p.to_string_lossy(), if lib.is_null() { "not there" } else { "loaded" });
                lib
            })
            .find(|h| !h.is_null())
            .ok_or(Fault::Missing)?;
        unsafe {
            Ok(Self {
                initialize: symbol(lib, c"NDIlib_initialize")?,
                destroy: symbol(lib, c"NDIlib_destroy")?,
                send_create: symbol(lib, c"NDIlib_send_create")?,
                send_destroy: symbol(lib, c"NDIlib_send_destroy")?,
                send_video_async: symbol(lib, c"NDIlib_send_send_video_async_v2")?,
                connections: symbol(lib, c"NDIlib_send_get_no_connections")?,
                tally: symbol(lib, c"NDIlib_send_get_tally")?,
                source_name: symbol(lib, c"NDIlib_send_get_source_name")?,
                version: symbol(lib, c"NDIlib_version")?,
            })
        }
    }
}

pub fn available() -> Result<()> {
    Api::load().map(drop)
}

struct Link {
    api: Api,
    instance: Instance,
}

unsafe impl Send for Link {}
unsafe impl Sync for Link {}

impl Link {
    fn connections(&self, wait: Duration) -> u32 {
        unsafe { (self.api.connections)(self.instance, wait.as_millis() as u32) }.max(0) as u32
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            (self.api.send_destroy)(self.instance);
            (self.api.destroy)();
        }
    }
}

pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    fn start(link: Arc<Link>, changed: impl Fn(u32) + Send + 'static) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let watch = move || {
            let mut known = 0;
            while !stopped.load(Ordering::Relaxed) {
                let count = if known == 0 {
                    link.connections(CONNECTION_WAIT)
                } else {
                    thread::park_timeout(CONNECTION_WAIT);
                    link.connections(Duration::ZERO)
                };
                if count != known {
                    known = count;
                    changed(count);
                }
            }
        };
        let thread = thread::Builder::new().name("rhylo-ndi-watch".into()).spawn(watch).context("watching for NDI receivers")?;
        Ok(Self { stop, thread: Some(thread) })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

pub struct Sender {
    link: Arc<Link>,
    frames: [Vec<u8>; 2],
    back: usize,
    rate: (c_int, c_int),
}

impl Sender {
    pub fn new(source: &str, fps: f32) -> Result<Self> {
        let api = Api::load()?;
        if !unsafe { (api.initialize)() } {
            return Err(Fault::Refused.into());
        }
        let name = CString::new(source).map_err(|_| anyhow!("the NDI source name can't contain a NUL character"))?;
        let create = SendCreate {
            name: name.as_ptr(),
            groups: ptr::null(),
            clock_video: false,
            clock_audio: false,
        };
        let instance = unsafe { (api.send_create)(&create) };
        if instance.is_null() {
            unsafe { (api.destroy)() };
            return Err(Fault::Taken(source.to_string()).into());
        }
        let mut sender = Self {
            link: Arc::new(Link { api, instance }),
            frames: [Vec::new(), Vec::new()],
            back: 0,
            rate: (60, 1),
        };
        sender.set_fps(fps);
        Ok(sender)
    }

    pub fn set_fps(&mut self, fps: f32) {
        self.rate = ((fps as f64 * 1000.0).round() as c_int, 1000);
    }

    pub fn watch(&self, changed: impl Fn(u32) + Send + 'static) -> Result<Watcher> {
        Watcher::start(self.link.clone(), changed)
    }

    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        unsafe { (self.link.api.tally)(self.link.instance, &mut tally, 0) };
        tally
    }

    pub fn full_name(&self) -> Option<String> {
        unsafe { (self.link.api.source_name)(self.link.instance).as_ref().and_then(|s| text(s.name)) }
    }

    pub fn runtime(&self) -> String {
        short_version(&unsafe { text((self.link.api.version)()) }.unwrap_or_default())
    }

    pub fn send(&mut self, width: u32, height: u32, fill: impl FnOnce(&mut [u8])) {
        let frame = &mut self.frames[self.back];
        frame.resize(width as usize * height as usize * 4, 0);
        fill(frame);
        let video = VideoFrame {
            xres: width as c_int,
            yres: height as c_int,
            fourcc: FOURCC_BGRA,
            frame_rate_n: self.rate.0,
            frame_rate_d: self.rate.1,
            picture_aspect_ratio: 0.0,
            frame_format_type: PROGRESSIVE,
            timecode: SYNTHESIZE_TIMECODE,
            data: frame.as_ptr(),
            line_stride: (width * 4) as c_int,
            metadata: ptr::null(),
            timestamp: 0,
        };
        unsafe { (self.link.api.send_video_async)(self.link.instance, &video) };
        self.back ^= 1;
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        unsafe { (self.link.api.send_video_async)(self.link.instance, ptr::null()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_version_is_only_its_number() {
        assert_eq!(short_version("NDI SDK LINUX 14:01:53 Nov 17 2026 6.4.0.2"), "6.4.0.2");
        assert_eq!(short_version("NDI SDK LINUX 10:00:00 Jan 1 2022 v5"), "NDI SDK LINUX 10:00:00 Jan 1 2022 v5");
    }
}
