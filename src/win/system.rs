use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, HWND, LPARAM, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    IShellLinkW, KF_FLAG_DEFAULT, SEE_MASK_NO_CONSOLE, SEE_MASK_NOCLOSEPROCESS, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHELLEXECUTEINFOW, SHGetKnownFolderPath,
    ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, SW_HIDE, WM_CLOSE};
use windows::core::{BOOL, GUID, HSTRING, Interface, PWSTR, Result, w};

pub enum Elevated {
    Finished(u32),
    Declined,
}

pub fn folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
        let read = GetTokenInformation(token, TokenElevation, Some((&raw mut elevation).cast()), size, &mut size);
        let _ = CloseHandle(token);
        read.is_ok() && elevation.TokenIsElevated != 0
    }
}

pub fn free_space(dir: &Path) -> Option<u64> {
    let near = dir.ancestors().find(|p| p.is_dir())?;
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(near), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

pub fn quote(arg: &OsStr) -> OsString {
    let text = arg.to_string_lossy();
    if !text.is_empty() && !text.contains([' ', '\t', '"']) {
        return arg.to_os_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in text.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                slashes = 0;
                out.push(c);
                continue;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                slashes = 0;
                out.push(c);
                continue;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out.into()
}

pub fn run_elevated(program: &Path, args: &[OsString]) -> std::result::Result<Elevated, String> {
    let line = args.iter().map(|a| quote(a).to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ");
    let (file, line) = (HSTRING::from(program), HSTRING::from(line));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NO_CONSOLE,
        hwnd: super::window().unwrap_or_default(),
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(line.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Err(e) = ShellExecuteExW(&mut info) {
            if e.code() == windows::core::HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(Elevated::Declined);
            }
            return Err(format!("Windows could not start it with administrator rights ({})", e.message()));
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Ok(Elevated::Finished(code))
    }
}

pub fn shortcut(link: &Path, target: &Path) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.SetPath(&HSTRING::from(target))?;
        if let Some(dir) = target.parent() {
            shell.SetWorkingDirectory(&HSTRING::from(dir))?;
        }
        shell.SetDescription(w!("Synced lyrics for whatever is playing"))?;
        let store: IPropertyStore = shell.cast()?;
        store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(super::APP_ID))?;
        store.Commit()?;
        if let Some(dir) = link.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        shell.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)
    }
}

pub fn refresh_shell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn running_in(dir: &Path) -> Vec<u32> {
    let own = std::process::id();
    let mut out = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let id = entry.th32ProcessID;
            if id != own && image_of(id).is_some_and(|p| inside(&p, dir)) {
                out.push(id);
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    out
}

fn inside(path: &Path, dir: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(dir))
}

fn image_of(id: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        read.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

unsafe extern "system" fn ask_to_close(window: HWND, ids: LPARAM) -> BOOL {
    unsafe {
        let ids = &*(ids.0 as *const Vec<u32>);
        let mut owner = 0;
        GetWindowThreadProcessId(window, Some(&mut owner));
        if ids.contains(&owner) {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    true.into()
}

pub fn close_running(dir: &Path, patience: Duration) {
    let ids = running_in(dir);
    if ids.is_empty() {
        return;
    }
    let _ = unsafe { EnumWindows(Some(ask_to_close), LPARAM((&raw const ids) as isize)) };
    let start = Instant::now();
    while start.elapsed() < patience && !running_in(dir).is_empty() {
        std::thread::sleep(Duration::from_millis(50));
    }
    for id in running_in(dir) {
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id) {
                let _ = TerminateProcess(process, 0);
                WaitForSingleObject(process, 2000);
                let _ = CloseHandle(process);
            }
        }
    }
}

pub fn wait_for(id: u32, limit: Duration) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) else { return true };
        let gone = WaitForSingleObject(process, limit.as_millis() as u32) != WAIT_TIMEOUT;
        let _ = CloseHandle(process);
        gone
    }
}

pub fn remove_on_reboot(files: &[PathBuf]) {
    if files.is_empty() || !is_elevated() {
        return;
    }
    for file in files {
        let _ = unsafe { MoveFileExW(&HSTRING::from(file.as_path()), None, MOVEFILE_DELAY_UNTIL_REBOOT) };
    }
}

pub fn remove_later(dir: &Path) {
    use std::os::windows::process::CommandExt;
    if dir.as_os_str().encode_wide().any(|c| c == u16::from(b'"') || c == u16::from(b'%')) {
        return;
    }
    let _ = crate::tools::command("cmd.exe")
        .raw_arg(format!("/d /c \"ping -n 3 127.0.0.1 >nul & rd /s /q \"{}\"\"", dir.display()))
        .current_dir(std::env::temp_dir())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_arguments_the_way_windows_splits_them() {
        let q = |s: &str| quote(OsStr::new(s)).into_string().unwrap();
        assert_eq!(q("plain"), "plain");
        assert_eq!(q(r"C:\Program Files\Rhylo"), r#""C:\Program Files\Rhylo""#);
        assert_eq!(q(r"C:\My Apps\"), r#""C:\My Apps\\""#);
        assert_eq!(q(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(q(""), r#""""#);
    }

    #[test]
    fn folders_match_without_case_and_only_whole_names() {
        assert!(inside(Path::new(r"C:\Apps\RHYLO\ffmpeg\ffmpeg.exe"), Path::new(r"c:\apps\Rhylo")));
        assert!(!inside(Path::new(r"C:\Apps\Rhylo2\rhylo.exe"), Path::new(r"C:\Apps\Rhylo")));
    }
}
