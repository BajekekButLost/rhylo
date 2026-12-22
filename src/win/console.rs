use std::fs::OpenOptions;
use std::os::windows::io::IntoRawHandle;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetConsoleWindow, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};

pub fn attach() {
    let kept = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| (which, handle(which)));
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return;
    }
    for (which, kept) in kept {
        match kept {
            Some(kept) => {
                let _ = unsafe { SetStdHandle(which, kept) };
            }
            None => open(which, if which == STD_INPUT_HANDLE { "CONIN$" } else { "CONOUT$" }),
        }
    }
}

fn handle(which: STD_HANDLE) -> Option<HANDLE> {
    unsafe { GetStdHandle(which) }.ok().filter(|h| !h.is_invalid())
}

pub fn attached() -> bool {
    !unsafe { GetConsoleWindow() }.is_invalid()
}

pub fn has_stderr() -> bool {
    handle(STD_ERROR_HANDLE).is_some()
}

fn open(which: STD_HANDLE, device: &str) {
    if let Ok(file) = OpenOptions::new().read(true).write(true).open(device) {
        let _ = unsafe { SetStdHandle(which, HANDLE(file.into_raw_handle())) };
    }
}
