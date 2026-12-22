#[cfg(not(windows))]
mod ffi;
#[cfg(not(windows))]
mod host;
#[cfg(not(windows))]
mod reclaim;
mod server;
#[cfg(windows)]
#[path = "webview2.rs"]
mod host;

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, Write};
use std::sync::Mutex;

pub const PORTS: std::ops::RangeInclusive<u16> = 47815..=47824;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum Inbound {
    Init {
        key: String,
        #[serde(rename = "dataDir")]
        data_dir: String,
        #[serde(default)]
        embed: bool,
    },
    Call {
        id: u64,
        method: Method,
        arg: serde_json::Value,
    },
    Pointer {
        kind: PointerKind,
        x: f64,
        y: f64,
    },
    Dismiss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointerKind {
    Move,
    Down,
    Up,
    Leave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    #[serde(rename = "getLyrics")]
    GetLyrics,
    #[serde(rename = "search")]
    Search,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum Outbound {
    Ready,
    Fatal {
        message: String,
    },
    Challenge {
        active: bool,
        #[serde(default)]
        dismissed: bool,
    },
    Frame {
        width: u32,
        height: u32,
        png: String,
    },
    Ok {
        id: u64,
        body: serde_json::Value,
    },
    Err {
        id: u64,
        code: String,
        #[serde(default)]
        message: String,
        #[serde(default)]
        status: u16,
        #[serde(default)]
        retryable: bool,
    },
}

static OUT: Mutex<Option<File>> = Mutex::new(None);

#[cfg(windows)]
fn claim_stdout() {}

#[cfg(not(windows))]
fn claim_stdout() {
    use std::os::fd::FromRawFd;
    let fd = unsafe { libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3) };
    if fd < 0 {
        return;
    }
    if unsafe { libc::dup2(2, 1) } < 0 {
        unsafe { libc::close(fd) };
        return;
    }
    *OUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(unsafe { File::from_raw_fd(fd) });
}

fn emit(message: &Outbound) {
    let Ok(line) = serde_json::to_string(message) else {
        return;
    };
    let mut out = OUT.lock().unwrap_or_else(|e| e.into_inner());
    match out.as_mut() {
        Some(file) => {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
        None => {
            let mut stdout = std::io::stdout().lock();
            let _ = writeln!(stdout, "{line}");
            let _ = stdout.flush();
        }
    }
}

pub fn run() -> i32 {
    claim_stdout();
    let mut first = String::new();
    loop {
        first.clear();
        match std::io::stdin().lock().read_line(&mut first) {
            Ok(0) | Err(_) => return 0,
            Ok(_) if first.trim().is_empty() => continue,
            Ok(_) => break,
        }
    }
    match serde_json::from_str::<Inbound>(first.trim()) {
        Ok(Inbound::Init { key, data_dir, embed }) => host::run(key, data_dir, embed),
        _ => {
            emit(&Outbound::Fatal {
                message: "The Spicy Lyrics bridge expected an init line first".into(),
            });
            2
        }
    }
}
