use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use windows_registry::LOCAL_MACHINE;

use super::system::{self, Elevated};
use crate::setup::swap;

pub const ACTION: &str = "msi-update";
const KEY: &str = r"Software\Rhylo";
const VALUE: &str = "MsiFolder";
const DONE: [i32; 3] = [0, 1641, 3010];

pub fn for_everyone(dir: &Path) -> bool {
    let folder = LOCAL_MACHINE.open(KEY).and_then(|k| k.get_string(VALUE)).ok();
    folder.is_some_and(|f| f.trim_end_matches('\\').eq_ignore_ascii_case(dir.to_string_lossy().trim_end_matches('\\')))
}

pub fn update(msi: &Path, dir: &Path, machine: bool) -> Result<(), String> {
    if !machine || system::is_elevated() {
        return install(msi, dir, machine);
    }
    let args = [ACTION.into(), msi.into(), dir.into()];
    match system::run_elevated(&dir.join("rhylo.exe"), &args)? {
        Elevated::Declined => Err(crate::update::DECLINED.into()),
        Elevated::Finished(0) => Ok(()),
        Elevated::Finished(code) => Err(format!("the MSI package didn't install (code {code})")),
    }
}

pub fn worker(args: &[std::ffi::OsString]) -> i32 {
    let [msi, dir] = args else { return 2 };
    match install(Path::new(msi), Path::new(dir), true) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("rhylo: {e}");
            1
        }
    }
}

fn install(msi: &Path, dir: &Path, machine: bool) -> Result<(), String> {
    swap::clean(dir);
    let mut files = vec![dir.join("rhylo.exe")];
    files.extend(std::fs::read_dir(dir.join(swap::TOOLS)).into_iter().flatten().flatten().map(|e| e.path()));
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for file in files {
        if let Ok(Some(aside)) = swap::set_aside(&file) {
            moved.push((file, aside));
        }
    }
    let scope = if machine { "ALLUSERS=1" } else { "ALLUSERS=2 MSIINSTALLPERUSER=1" };
    let folder = dir.to_string_lossy();
    let status = crate::tools::command("msiexec.exe")
        .raw_arg(format!(
            "/i \"{}\" /qn /norestart {scope} REBOOT=ReallySuppress MSIRESTARTMANAGERCONTROL=Disable INSTALLFOLDER=\"{}\"",
            msi.display(),
            folder.trim_end_matches('\\')
        ))
        .status();
    let code = status.map_err(|e| format!("could not start Windows Installer ({e})")).map(|s| s.code().unwrap_or(-1));
    let result = match code {
        Ok(code) if DONE.contains(&code) => Ok(()),
        Ok(code) => Err(format!("Windows Installer stopped with code {code}")),
        Err(e) => Err(e),
    };
    if result.is_err() {
        for (file, aside) in moved {
            if !file.exists() {
                let _ = std::fs::rename(aside, file);
            }
        }
    }
    swap::clean(dir);
    result
}
