use std::path::PathBuf;

use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
use windows::core::{HRESULT, HSTRING, Result, w};

const FAILED: &str = "The file dialog did not open. Type the path or drop the file here instead";

enum Kind {
    Video,
    Folder(PathBuf),
}

pub async fn pick_video(title: &str) -> std::result::Result<Option<PathBuf>, String> {
    ask(title, Kind::Video).await
}

pub async fn pick_folder(title: &str, start: PathBuf) -> std::result::Result<Option<PathBuf>, String> {
    ask(title, Kind::Folder(start)).await
}

async fn ask(title: &str, kind: Kind) -> std::result::Result<Option<PathBuf>, String> {
    let title = title.to_string();
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(show(&title, &kind));
    });
    rx.await.map_err(|_| FAILED.to_string())?.map_err(|_| FAILED.to_string())
}

fn show(title: &str, kind: &Kind) -> Result<Option<PathBuf>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let result = run(title, kind);
        CoUninitialize();
        result
    }
}

unsafe fn run(title: &str, kind: &Kind) -> Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        dialog.SetOkButtonLabel(w!("Choose"))?;
        let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        match kind {
            Kind::Video => {
                dialog.SetOptions(options | FOS_FILEMUSTEXIST)?;
                dialog.SetFileTypes(&[
                    COMDLG_FILTERSPEC {
                        pszName: w!("Videos and GIFs"),
                        pszSpec: w!("*.mp4;*.m4v;*.mov;*.webm;*.mkv;*.avi;*.wmv;*.mpg;*.mpeg;*.ts;*.gif;*.webp;*.apng;*.png"),
                    },
                    COMDLG_FILTERSPEC {
                        pszName: w!("All files"),
                        pszSpec: w!("*.*"),
                    },
                ])?;
            }
            Kind::Folder(start) => {
                dialog.SetOptions(options | FOS_PICKFOLDERS)?;
                let near = start.ancestors().find(|p| p.is_dir());
                if let Some(near) = near
                    && let Ok(item) = SHCreateItemFromParsingName(&HSTRING::from(near), None)
                {
                    dialog.SetFolder(&item as &windows::Win32::UI::Shell::IShellItem)?;
                }
            }
        }
        match dialog.Show(super::window()) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            other => other?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(path.ok())
    }
}
