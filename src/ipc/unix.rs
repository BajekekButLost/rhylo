use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::net::{UnixListener, UnixStream};

pub type Stream = UnixStream;

pub struct Listener(UnixListener);

pub struct Address(PathBuf);

impl Address {
    pub fn release(&mut self, _task: &tokio::task::JoinHandle<()>) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn alive(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

fn reclaim(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        Err(_) => false,
        Ok(meta) if !meta.file_type().is_socket() => false,
        Ok(_) if alive(path) => false,
        Ok(_) => std::fs::remove_file(path).is_ok(),
    }
}

pub fn bind(path: &Path) -> Option<(Listener, Address)> {
    if !reclaim(path) {
        return None;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let listener = UnixListener::bind(path).ok()?;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    Some((Listener(listener), Address(path.to_path_buf())))
}

impl Listener {
    pub async fn accept(&mut self) -> io::Result<UnixStream> {
        self.0.accept().await.map(|(stream, _)| stream)
    }
}

pub async fn connect(path: &Path) -> io::Result<UnixStream> {
    UnixStream::connect(path).await
}

pub fn exchange(path: &Path, line: &str, wait: Duration) -> Result<String, super::Lost> {
    use std::io::{BufRead, Write};
    let stream = std::os::unix::net::UnixStream::connect(path).map_err(|_| super::Lost::NotRunning)?;
    let _ = stream.set_read_timeout(Some(wait));
    (&stream).write_all(line.as_bytes()).map_err(|_| super::Lost::NotRunning)?;
    let mut answer = String::new();
    io::BufReader::new(&stream).read_line(&mut answer).map_err(|_| super::Lost::NoAnswer)?;
    Ok(answer)
}
