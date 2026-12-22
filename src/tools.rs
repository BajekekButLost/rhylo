use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = std::fs::canonicalize(path)?;
    #[cfg(windows)]
    let real = crate::win::plain(real);
    Ok(real)
}

pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    }
    cmd
}

pub fn ffmpeg() -> Command {
    command(bundled("ffmpeg").unwrap_or_else(|| "ffmpeg".into()))
}

pub fn ffprobe() -> Command {
    command(bundled("ffprobe").unwrap_or_else(|| "ffprobe".into()))
}

#[cfg(windows)]
fn bundled(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join(crate::setup::swap::TOOLS).join(format!("{name}.exe"))).filter(|p| p.is_file())
}

#[cfg(not(windows))]
fn bundled(_name: &str) -> Option<PathBuf> {
    None
}
