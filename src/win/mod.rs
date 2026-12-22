pub mod chooser;
pub mod clipboard;
pub mod console;
pub mod stats;

use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, w};

pub const APP_ID: &str = "Bajekek.Rhylo";

static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn identify() {
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) };
}

pub fn set_window(handle: isize) {
    WINDOW.store(handle, Ordering::Relaxed);
}

pub fn window() -> Option<HWND> {
    match WINDOW.load(Ordering::Relaxed) {
        0 => None,
        handle => Some(HWND(handle as *mut _)),
    }
}

pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL);
    }
}

pub fn alert(text: &str) {
    unsafe {
        MessageBoxW(window(), &HSTRING::from(text), w!("Rhylo"), MB_OK | MB_ICONERROR);
    }
}

pub fn report_panics() {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        hook(info);
        if std::thread::current().name() == Some("main") && !console::has_stderr() {
            alert(&format!("Rhylo ran into a problem and has to close.\n\n{info}"));
        }
    }));
}

pub fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_the_verbatim_prefix_of_drive_paths() {
        assert_eq!(plain(PathBuf::from(r"\\?\C:\Apps\rhylo.exe")), PathBuf::from(r"C:\Apps\rhylo.exe"));
        assert_eq!(plain(PathBuf::from(r"\\?\UNC\host\share")), PathBuf::from(r"\\?\UNC\host\share"));
        assert_eq!(plain(PathBuf::from(r"C:\Apps")), PathBuf::from(r"C:\Apps"));
    }
}
