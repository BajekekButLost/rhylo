use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::windows::named_pipe::ServerOptions;
use windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_Programs, FOLDERID_PublicDesktop, FOLDERID_UserProgramFiles};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

use super::payload::{self, Payload};
use super::plan::{Found, Plan, Report, Scope, Task};
use super::swap;
use crate::origin::{Package, WINDOWS_MARKER as MARKER};
use crate::win::system::{self, Elevated};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Rhylo";
const PROGRAM: &str = "rhylo.exe";
const LICENSE: &str = "rhylo-license.txt";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PATIENCE: Duration = Duration::from_secs(4);

pub struct Source {
    pub exe: PathBuf,
    pub payload: Payload,
}

pub fn source() -> Option<Source> {
    let exe = std::env::current_exe().ok()?;
    let payload = payload::find(&mut fs::File::open(&exe).ok()?).ok()??;
    Some(Source { exe, payload })
}

fn hive(scope: Scope) -> &'static Key {
    match scope {
        Scope::User => CURRENT_USER,
        Scope::Machine => LOCAL_MACHINE,
    }
}

pub fn default_dir(scope: Scope) -> PathBuf {
    let base = match scope {
        Scope::User => system::folder(&FOLDERID_UserProgramFiles).or_else(|| system::folder(&FOLDERID_LocalAppData).map(|d| d.join("Programs"))),
        Scope::Machine => system::folder(&FOLDERID_ProgramFiles),
    };
    base.unwrap_or_else(|| PathBuf::from(r"C:\")).join("Rhylo")
}

pub fn found_in(scope: Scope) -> Option<Found> {
    let key = hive(scope).open(UNINSTALL).ok()?;
    let dir = PathBuf::from(key.get_string("InstallLocation").ok()?);
    let version = key.get_string("DisplayVersion").ok()?;
    dir.join(PROGRAM).is_file().then_some(Found { version, scope, dir })
}

pub fn found() -> Option<Found> {
    found_in(Scope::User).or_else(|| found_in(Scope::Machine))
}

fn links(scope: Scope) -> [Option<PathBuf>; 2] {
    let (programs, desktop) = match scope {
        Scope::User => (FOLDERID_Programs, FOLDERID_Desktop),
        Scope::Machine => (FOLDERID_CommonPrograms, FOLDERID_PublicDesktop),
    };
    [programs, desktop].map(|id| system::folder(&id).map(|d| d.join("Rhylo.lnk")))
}

fn explain(e: io::Error, dir: &Path) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => format!("There's no permission to write to {}. Pick another folder and try again.", dir.display()),
        io::ErrorKind::StorageFull => "The disk is full. Free up some space and try again.".into(),
        _ => format!("Copying to {} failed: {e}.", dir.display()),
    }
}

fn install(plan: &Plan, source: &Source, report: &mut dyn FnMut(Report)) -> Result<(), String> {
    let dir = &plan.dir;
    let total = source.payload.total().max(1);
    if system::free_space(dir).is_some_and(|free| free < total + total / 5) {
        return Err(format!("There isn't enough free space on this disk, Rhylo needs about {}.", size(total)));
    }
    let failed = |e| explain(e, dir);
    fs::create_dir_all(dir).map_err(failed)?;
    swap::clean(dir);
    let staging = dir.join(swap::STAGING);
    let _ = fs::remove_dir_all(&staging);
    let mut files = payload::unpack(&source.exe, source.payload, PROGRAM, &staging, |done| report(Report::Progress(done as f32 / total as f32 * 0.96)))
        .and_then(|mut files| {
            let package = if plan.task == Task::Portable { Package::Portable } else { Package::Setup { machine: plan.scope == Scope::Machine } };
            fs::write(staging.join(MARKER), package.marker())?;
            files.push(MARKER.into());
            Ok(files)
        })
        .inspect_err(|_| {
            let _ = fs::remove_dir_all(&staging);
        })
        .map_err(failed)?;
    files.sort_by_key(|f| f == Path::new(PROGRAM));
    swap::swap_in(dir, &files).map_err(failed)?;
    swap::drop_unlisted_tools(dir, &files);
    system::remove_on_reboot(&swap::clean(dir));
    report(Report::Progress(0.97));
    if plan.task == Task::Portable {
        return Ok(());
    }
    register(plan, total).map_err(|e| format!("Windows didn't accept the installation: {}.", e.message()))?;
    if plan.task == Task::Install {
        let [start, desktop] = links(plan.scope);
        let program = dir.join(PROGRAM);
        for link in [start, desktop.filter(|_| plan.desktop)].into_iter().flatten() {
            system::shortcut(&link, &program).map_err(|e| format!("The shortcut couldn't be created: {}.", e.message()))?;
        }
    }
    system::refresh_shell();
    Ok(())
}

fn register(plan: &Plan, bytes: u64) -> windows_registry::Result<()> {
    let program = plan.dir.join(PROGRAM);
    let quoted = format!("\"{}\"", program.display());
    let key = hive(plan.scope).create(UNINSTALL)?;
    key.set_string("DisplayName", "Rhylo")?;
    key.set_string("DisplayVersion", VERSION)?;
    key.set_string("DisplayIcon", program.to_string_lossy())?;
    key.set_string("Publisher", "Bajekek")?;
    key.set_string("InstallLocation", plan.dir.to_string_lossy())?;
    key.set_string("UninstallString", format!("{quoted} uninstall"))?;
    key.set_string("QuietUninstallString", format!("{quoted} uninstall --silent"))?;
    key.set_string("URLInfoAbout", format!("https://github.com/{}", crate::update::REPO))?;
    key.set_u32("EstimatedSize", u32::try_from(bytes / 1024).unwrap_or(u32::MAX))?;
    key.set_u32("NoModify", 1)?;
    key.set_u32("NoRepair", 1)
}

fn remove(plan: &Plan, report: &mut dyn FnMut(Report)) -> Result<(), String> {
    let dir = &plan.dir;
    system::close_running(dir, PATIENCE);
    report(Report::Progress(0.3));
    let program = dir.join(PROGRAM);
    let mut tries = 0;
    while let Err(e) = fs::remove_file(&program) {
        if e.kind() == io::ErrorKind::NotFound {
            break;
        }
        tries += 1;
        if tries > 20 {
            return Err(format!("{} is still in use: {e}.", program.display()));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    report(Report::Progress(0.6));
    let _ = fs::remove_dir_all(dir.join(swap::TOOLS));
    let _ = fs::remove_dir_all(dir.join(swap::STAGING));
    swap::clean(dir);
    for name in [MARKER, LICENSE] {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_dir(dir);
    for link in links(plan.scope).into_iter().flatten() {
        let _ = fs::remove_file(link);
    }
    let _ = hive(plan.scope).remove_tree(UNINSTALL);
    system::refresh_shell();
    report(Report::Progress(1.0));
    Ok(())
}

pub fn perform(plan: &Plan, source: Option<&Source>, report: &mut dyn FnMut(Report)) -> Result<(), String> {
    match (plan.task, source) {
        (Task::Remove { .. }, _) => remove(plan, report),
        (_, Some(source)) => install(plan, source, report),
        (_, None) => Err("This copy of Rhylo carries nothing to install.".into()),
    }
}

pub fn execute(plan: &Plan, source: Option<&Source>, report: &mut dyn FnMut(Report)) -> Report {
    let result = if plan.scope == Scope::Machine && plan.task != Task::Portable && !system::is_elevated() {
        match elevate(plan, report) {
            Ok(true) => Ok(()),
            Ok(false) => return Report::Declined,
            Err(e) => Err(e),
        }
    } else {
        perform(plan, source, report)
    };
    match result {
        Ok(()) => {
            if plan.task == (Task::Remove { data: true }) {
                delete_data();
            }
            Report::Done
        }
        Err(e) => Report::Failed(e),
    }
}

fn delete_data() {
    let base = crate::config::state_dir();
    for dir in [crate::config::config_dir(), crate::config::data_dir(), base] {
        let _ = fs::remove_dir_all(dir);
    }
}

fn elevate(plan: &Plan, report: &mut dyn FnMut(Report)) -> Result<bool, String> {
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let id = crate::providers::cache::fnv(&format!("{:?}{}", std::time::SystemTime::now(), std::process::id()));
    let pipe = format!(r"\\.\pipe\rhylo-setup-{id}");
    let server = {
        let _guard = runtime.enter();
        ServerOptions::new().first_pipe_instance(true).access_outbound(false).create(&pipe).map_err(|e| e.to_string())?
    };
    let (tx, rx) = std::sync::mpsc::channel();
    runtime.spawn(async move {
        if server.connect().await.is_err() {
            return;
        }
        let mut lines = BufReader::new(server).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut args = plan_args(plan);
    args.extend(["--worker".into(), pipe.into()]);
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let child = std::thread::spawn(move || system::run_elevated(&program, &args));
    let mut problem = None;
    while !child.is_finished() {
        if let Ok(line) = rx.recv_timeout(Duration::from_millis(50)) {
            follow(&line, report, &mut problem);
        }
    }
    while let Ok(line) = rx.recv_timeout(Duration::from_millis(100)) {
        follow(&line, report, &mut problem);
    }
    match child.join().map_err(|_| "The installer stopped unexpectedly.".to_string())?? {
        Elevated::Declined => Ok(false),
        Elevated::Finished(0) => Ok(true),
        Elevated::Finished(code) => Err(problem.unwrap_or_else(|| format!("The installer stopped with code {code}."))),
    }
}

fn follow(line: &str, report: &mut dyn FnMut(Report), problem: &mut Option<String>) {
    match line.split_once(' ') {
        Some(("progress", p)) => {
            if let Ok(p) = p.parse() {
                report(Report::Progress(p));
            }
        }
        Some(("failed", text)) => *problem = Some(text.to_string()),
        _ => {}
    }
}

pub fn plan_args(plan: &Plan) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    match plan.task {
        Task::Install => {}
        Task::Update => args.push("--update".into()),
        Task::Portable => args.push("--portable".into()),
        Task::Remove { .. } => args.push("uninstall".into()),
    }
    args.extend(["--scope".into(), plan.scope.name().into(), "--dir".into(), plan.dir.clone().into_os_string()]);
    if !plan.desktop {
        args.push("--no-desktop-shortcut".into());
    }
    args
}

pub fn worker(plan: &Plan, source: Option<&Source>, pipe: &str) -> i32 {
    use std::io::Write;
    let mut out = fs::OpenOptions::new().write(true).open(pipe).ok();
    let mut tell = |line: String| {
        if let Some(out) = out.as_mut() {
            let _ = writeln!(out, "{line}");
        }
    };
    let mut last = -1.0;
    let result = perform(plan, source, &mut |r| {
        if let Report::Progress(p) = r
            && (p - last >= 0.01 || p >= 0.97)
        {
            last = p;
            tell(format!("progress {p:.3}"));
        }
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            tell(format!("failed {}", e.replace(['\r', '\n'], " ")));
            1
        }
    }
}

pub fn size(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}
