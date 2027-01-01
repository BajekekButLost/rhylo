use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::origin::{Manager, Origin};

pub const REPO: &str = "BajekekButLost/rhylo";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const CHECK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_BINARY: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub url: String,
    pub summary: String,
    pub asset: Option<Asset>,
    pub notes: Vec<Notes>,
    pub origin: Origin,
}

impl Release {
    pub fn sample() -> Self {
        let version = "99.0.0";
        let url = format!("https://github.com/{REPO}/releases");
        let notes = "### Features\n- **Sample release** to preview the update dialog\n- Nothing is downloaded or installed\n\n### Fixes\n- The dialog opens together with the rest of the app\n- Long notes scroll inside the dialog\n";
        Self {
            version: version.into(),
            tag: format!("v{version}"),
            url: url.clone(),
            summary: "Sample release.".into(),
            asset: None,
            notes: vec![Notes {
                version: version.into(),
                url,
                date: None,
                blocks: crate::release_notes::parse(notes),
            }],
            origin: Origin::Standalone,
        }
    }

    pub fn installable(&self) -> bool {
        self.asset.is_some() && self.origin.installs()
    }

    pub fn command(&self) -> Option<String> {
        self.origin.command(self.asset.as_ref().map(|a| a.name.as_str()))
    }

    pub fn link(&self) -> String {
        match (&self.asset, self.origin) {
            (Some(a), Origin::Flatpak { .. } | Origin::AppImage) => a.url.clone(),
            _ => self.url.clone(),
        }
    }

    pub fn installing(&self) -> bool {
        matches!(self.origin, Origin::Release(_) | Origin::Windows(_))
    }

    pub fn link_label(&self) -> &'static str {
        match (&self.asset, self.origin) {
            (Some(_), Origin::Flatpak { .. }) => "Download .flatpak",
            (Some(_), Origin::AppImage) => "Download AppImage",
            _ => "Open the release",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notes {
    pub version: String,
    pub url: String,
    pub date: Option<String>,
    pub blocks: Vec<crate::release_notes::Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { release: Release, done: u64, total: u64 },
    Installed { release: Release, path: PathBuf },
    Failed(String),
}

impl Status {
    pub fn busy(&self) -> bool {
        matches!(self, Status::Checking | Status::Downloading { .. })
    }

    pub fn value(&self) -> String {
        let label = self.label();
        if crate::front::desktop() {
            label.trim_end_matches(" ↵").to_string()
        } else {
            label
        }
    }

    fn label(&self) -> String {
        match self {
            Status::Idle => "check ↵".into(),
            Status::Checking => "checking…".into(),
            Status::UpToDate => "up to date · check ↵".into(),
            Status::Available(r) if r.installable() => format!("v{} available · install ↵", r.version),
            Status::Available(r) => format!("v{} available", r.version),
            Status::Downloading { release, done, total } if *total > 0 && done >= total && release.installing() => "installing…".into(),
            Status::Downloading { done, total, .. } if *total > 0 => {
                format!("downloading {}%", (done * 100 / total).min(100))
            }
            Status::Downloading { .. } => "downloading…".into(),
            Status::Installed { release, .. } => format!("v{} installed · restart ↵", release.version),
            Status::Failed(_) => "failed · retry ↵".into(),
        }
    }

    pub fn desc(&self) -> String {
        self.describe(true)
    }

    pub fn brief(&self) -> String {
        self.describe(false)
    }

    fn describe(&self, with_notes: bool) -> String {
        let notes = |r: &Release| {
            if !with_notes {
                String::new()
            } else if r.summary.is_empty() {
                format!("Release notes: {}", r.url)
            } else {
                format!("{} Release notes: {}", r.summary, r.url)
            }
        };
        let key = crate::front::confirm_key();
        let text = match self {
            Status::Idle => format!("You have Rhylo v{CURRENT}. {key} looks for a newer release on GitHub."),
            Status::Checking => "Looking for a newer release on GitHub…".into(),
            Status::UpToDate => format!("Rhylo v{CURRENT} is the latest release. {key} checks again."),
            Status::Available(r) if r.installable() => {
                let how = match r.origin.consent() {
                    Some(c) => format!("downloads {} and installs it, {}", r.origin.name(), c.before),
                    None => "downloads it and replaces this copy".into(),
                };
                format!("Rhylo v{} is out (you have v{CURRENT}). {key} {how}. {}", r.version, notes(r))
            }
            Status::Available(r) => {
                let mut parts = vec![format!("Rhylo v{} is out (you have v{CURRENT}).", r.version), r.origin.advice().to_string()];
                parts.extend(r.command().map(|c| format!("Run: {c}")));
                parts.push(notes(r));
                parts.join(" ")
            }
            Status::Downloading { release, done, total } if *total > 0 && done >= total && release.installing() => {
                let during = release.origin.consent().map(|c| format!(", {}", c.during)).unwrap_or_default();
                format!("Installing Rhylo v{}{during}…", release.version)
            }
            Status::Downloading { release, .. } => format!("Downloading Rhylo v{}…", release.version),
            Status::Installed { release, path } => format!(
                "Rhylo v{} is installed at {}. {key} restarts into it now, or it starts the next time you open Rhylo.",
                release.version,
                path.display()
            ),
            Status::Failed(e) => format!("The update failed: {e}. {key} tries again."),
        };
        text.trim_end().to_string()
    }

    pub fn hint(&self) -> Option<String> {
        match self {
            Status::Available(r) => Some(format!("update v{}", r.version)),
            Status::Downloading { .. } => Some("updating…".into()),
            Status::Installed { .. } => Some("restart to update".into()),
            _ => None,
        }
    }
}

pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().unwrap_or(Some(0))?;
    let patch = parts.next().unwrap_or(Some(0))?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

pub fn arch() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux" | "windows", "x86_64") => Some("x86_64"),
        ("linux", "aarch64") => Some("aarch64"),
        _ => None,
    }
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn summary(body: &str) -> String {
    let first = body
        .split("\n\n")
        .map(str::trim)
        .find(|p| !p.is_empty() && !p.starts_with('#'))
        .unwrap_or("");
    let line = first.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 160 {
        let cut: String = line.chars().take(159).collect();
        format!("{}…", cut.trim_end())
    } else {
        line
    }
}

fn release_from(gh: GhRelease, origin: Origin, arch: Option<&str>) -> Option<Release> {
    if gh.draft || gh.prerelease {
        return None;
    }
    let version = gh.tag_name.trim_start_matches(['v', 'V']).to_string();
    parse_version(&version)?;
    let asset = arch.and_then(|a| origin.asset_name(&gh.tag_name, a)).and_then(|want| {
        gh.assets.into_iter().find(|a| a.name == want).map(|a| Asset {
            name: a.name,
            url: a.browser_download_url,
            size: a.size,
        })
    });
    let body = gh.body.as_deref().unwrap_or("");
    let notes = Notes {
        version: version.clone(),
        url: gh.html_url.clone(),
        date: gh.published_at.as_deref().and_then(pretty_date),
        blocks: crate::release_notes::parse(body),
    };
    Some(Release {
        version,
        summary: summary(body),
        tag: gh.tag_name,
        url: gh.html_url,
        asset,
        notes: vec![notes],
        origin,
    })
}

fn pretty_date(iso: &str) -> Option<String> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let day = iso.get(..10)?;
    let mut parts = day.split('-').map(|p| p.parse::<usize>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let name = MONTHS.get(month.checked_sub(1)?)?;
    Some(format!("{name} {day}, {year}"))
}

fn collect(list: Vec<GhRelease>, current: &str, origin: Origin, arch: Option<&str>) -> Option<Release> {
    let mut newer: Vec<Release> = list
        .into_iter()
        .filter_map(|gh| release_from(gh, origin, arch))
        .filter(|r| is_newer(&r.version, current))
        .collect();
    newer.sort_by_key(|r| std::cmp::Reverse(parse_version(&r.version)));
    newer.dedup_by(|a, b| parse_version(&a.version) == parse_version(&b.version));
    let notes = newer.iter().flat_map(|r| r.notes.iter().cloned()).collect();
    let mut latest = newer.into_iter().next()?;
    latest.notes = notes;
    Some(latest)
}

fn reached(list: &[GhRelease], current: &str) -> bool {
    list.iter()
        .filter(|gh| !gh.draft && !gh.prerelease)
        .any(|gh| parse_version(&gh.tag_name).is_some_and(|v| parse_version(current).is_some_and(|c| v <= c)))
}

const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 10;

pub async fn check(client: &reqwest::Client) -> Result<Option<Release>, String> {
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let Some(resp) = get(client, &format!("releases?per_page={PER_PAGE}&page={page}")).await? else { break };
        let list: Vec<GhRelease> = resp.json().await.map_err(|e| format!("unexpected answer from GitHub ({e})"))?;
        let last = list.len() < PER_PAGE || reached(&list, CURRENT);
        all.extend(list);
        if last {
            break;
        }
    }
    Ok(collect(all, CURRENT, crate::origin::current(), arch()))
}

async fn get(client: &reqwest::Client, path: &str) -> Result<Option<reqwest::Response>, String> {
    let resp = client
        .get(format!("https://api.github.com/repos/{REPO}/{path}"))
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("could not reach GitHub ({e})"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err("GitHub is rate limiting update checks, try again later".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub answered {status}"));
    }
    Ok(Some(resp))
}

pub async fn fetch(client: &reqwest::Client, tag: Option<&str>) -> Result<Option<Release>, String> {
    let which = match tag {
        Some(t) => format!("releases/tags/{t}"),
        None => "releases/latest".into(),
    };
    let Some(resp) = get(client, &which).await? else { return Ok(None) };
    let gh: GhRelease = resp.json().await.map_err(|e| format!("unexpected answer from GitHub ({e})"))?;
    Ok(release_from(gh, crate::origin::current(), arch()))
}

pub fn install_path() -> Result<PathBuf, String> {
    let origin = crate::origin::current();
    if !origin.installs() {
        let advice = origin.advice().trim_end_matches('.');
        return Err(match origin.command(None) {
            Some(c) => format!("{advice}: {c}"),
            None => advice.to_string(),
        });
    }
    let exe = std::env::current_exe().map_err(|e| format!("could not find the running binary ({e})"))?;
    Ok(crate::tools::real_path(&exe).unwrap_or(exe))
}

pub fn is_dev_build(exe: &Path) -> bool {
    exe.ancestors().skip(1).any(|p| {
        matches!(p.file_name().and_then(|n| n.to_str()), Some("debug" | "release"))
            && p.parent().and_then(|q| q.file_name()).is_some_and(|n| n == "target")
    })
}

#[cfg(windows)]
const BUSY: i32 = windows::Win32::Foundation::ERROR_SHARING_VIOLATION.0 as i32;
#[cfg(not(windows))]
const BUSY: i32 = libc::ETXTBSY;

fn run_version(path: &Path) -> std::io::Result<std::process::Output> {
    let mut tries = 0;
    loop {
        let out = crate::tools::command(path)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        match out {
            Err(e) if e.raw_os_error() == Some(BUSY) && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

pub async fn download<F>(client: &reqwest::Client, asset: &Asset, mut progress: F) -> Result<Vec<u8>, String>
where
    F: FnMut(u64, u64),
{
    let mut resp = client
        .get(&asset.url)
        .timeout(DOWNLOAD_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("could not download {} ({e})", asset.name))?;
    if !resp.status().is_success() {
        return Err(format!("downloading {} failed with {}", asset.name, resp.status()));
    }
    let total = resp.content_length().filter(|n| *n > 0).unwrap_or(asset.size);
    if total > MAX_BINARY {
        return Err("the download is unexpectedly large".into());
    }
    let mut data = Vec::with_capacity(total as usize);
    progress(0, total);
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("the download broke off ({e})"))? {
        data.extend_from_slice(&chunk);
        if data.len() as u64 > MAX_BINARY {
            return Err("the download is unexpectedly large".into());
        }
        progress(data.len() as u64, total);
    }
    if asset.size > 0 && data.len() as u64 != asset.size {
        return Err(format!("the download is incomplete ({} of {} bytes)", data.len(), asset.size));
    }
    Ok(data)
}

pub fn replace(dest: &Path, data: &[u8], version: &str) -> Result<(), String> {
    let dir = dest.parent().ok_or("the binary has no folder")?;
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("rhylo");
    let tmp = dir.join(format!(".{name}.update-{}", std::process::id()));
    let result = write_and_swap(&tmp, dest, data, version);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_and_swap(tmp: &Path, dest: &Path, data: &[u8], version: &str) -> Result<(), String> {
    let dir = dest.parent().unwrap_or(Path::new("."));
    std::fs::write(tmp, data).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            format!("no permission to write to {}, update with the tool that installed Rhylo", dir.display())
        }
        _ => format!("could not write to {} ({e})", dir.display()),
    })?;
    set_executable(tmp)?;
    let out = run_version(tmp).map_err(|e| format!("the downloaded binary does not run ({e})"))?;
    let got = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let want = format!("rhylo {version}");
    if got.is_empty() && !out.status.success() {
        return Err(format!("the downloaded binary does not run on this system ({})", out.status));
    }
    if got != want {
        return Err(format!("the downloaded binary reports “{got}”, expected “{want}”"));
    }
    #[cfg(windows)]
    let _ = crate::setup::swap::set_aside(dest);
    std::fs::rename(tmp, dest).map_err(|e| format!("could not replace {} ({e})", dest.display()))
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("could not make the binary executable ({e})"))
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevate {
    Polkit,
    Sudo,
}

pub async fn install<F>(client: &reqwest::Client, release: &Release, elevate: Elevate, progress: F) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64),
{
    let asset = release.asset.as_ref().ok_or("there is no prebuilt package for this system")?;
    let dest = install_path()?;
    let data = download(client, asset, progress).await?;
    let version = release.version.clone();
    let path = dest.clone();
    let origin = release.origin;
    let name = asset.name.clone();
    tokio::task::spawn_blocking(move || match origin {
        Origin::Release(manager) => install_package(manager, &name, &data, &path, &version, elevate),
        #[cfg(windows)]
        Origin::Windows(package) => install_windows(package, &name, &data, &path, &version),
        _ => replace(&path, &data, &version),
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(dest)
}

#[cfg(windows)]
pub fn clear_leftovers() {
    if !matches!(crate::origin::current(), Origin::Windows(_)) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(5));
        if let Some(dir) = install_path().ok().as_deref().and_then(Path::parent) {
            crate::setup::swap::clean(dir);
        }
    });
}

#[cfg(windows)]
pub const DECLINED: &str = "the Windows permission prompt was dismissed";

#[cfg(windows)]
fn install_windows(package: crate::origin::Package, name: &str, data: &[u8], exe: &Path, version: &str) -> Result<(), String> {
    let home = exe.parent().ok_or("the program has no folder")?;
    let dir = BuildDir::create()?;
    let file = dir.0.join(name);
    std::fs::write(&file, data).map_err(|e| format!("could not save {name} ({e})"))?;
    let want = format!("rhylo {version}");
    let runs = |path: &Path| run_version(path).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let got = runs(&file).map_err(|e| format!("the downloaded installer does not run ({e})"))?;
    if got != want {
        return Err(format!("the downloaded installer reports “{got}”, expected “{want}”"));
    }
    run_setup(&file, package, home)?;
    let got = runs(exe).map_err(|e| format!("the installed Rhylo does not run ({e})"))?;
    if got != want {
        return Err(format!("the installer left “{got}” installed, expected “{want}”"));
    }
    Ok(())
}

#[cfg(windows)]
fn run_setup(setup: &Path, package: crate::origin::Package, home: &Path) -> Result<(), String> {
    let mode = if package == crate::origin::Package::Portable { "--portable" } else { "--update" };
    let scope = if package.machine() { "machine" } else { "user" };
    let out = crate::tools::command(setup)
        .args(["--silent", mode, "--scope", scope, "--dir"])
        .arg(home)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not start the installer ({e})"))?;
    if out.status.success() {
        return Ok(());
    }
    if out.status.code() == Some(2) {
        return Err(DECLINED.into());
    }
    let errors = String::from_utf8_lossy(&out.stderr);
    let last = errors.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("the installer failed");
    Err(last.trim_start_matches("rhylo: ").trim_end_matches('.').to_string())
}

pub fn package_command(manager: Manager, file: &Path) -> Vec<std::ffi::OsString> {
    let head: &[&str] = match manager {
        Manager::Pacman => &["pacman", "-U", "--noconfirm"],
        Manager::Rpm if crate::origin::on_path("dnf") => &["dnf", "install", "-y"],
        Manager::Rpm => &["rpm", "-U", "--replacepkgs"],
        Manager::Deb => &["apt-get", "install", "-y", "--allow-downgrades"],
    };
    let mut args: Vec<std::ffi::OsString> = head.iter().map(Into::into).collect();
    args.push(file.into());
    args
}

fn install_package(manager: Manager, name: &str, data: &[u8], exe: &Path, version: &str, elevate: Elevate) -> Result<(), String> {
    let dir = BuildDir::create()?;
    let file = dir.0.join(name);
    std::fs::write(&file, data).map_err(|e| format!("could not save {name} ({e})"))?;
    let args = package_command(manager, &file);
    run_elevated(&args, elevate)?;
    let out = run_version(exe).map_err(|e| format!("the installed Rhylo does not run ({e})"))?;
    let got = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let want = format!("rhylo {version}");
    if got != want {
        return Err(format!("the package manager left “{got}” installed, expected “{want}”"));
    }
    Ok(())
}

fn run_elevated(args: &[std::ffi::OsString], elevate: Elevate) -> Result<(), String> {
    let shown = args.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
    let tool = match elevate {
        Elevate::Polkit => "pkexec",
        Elevate::Sudo => "sudo",
    };
    let mut cmd = std::process::Command::new(tool);
    cmd.args(args);
    let result = match elevate {
        Elevate::Polkit => cmd
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .output()
            .map(|o| (o.status, String::from_utf8_lossy(&o.stderr).into_owned())),
        Elevate::Sudo => cmd.status().map(|s| (s, String::new())),
    };
    let (status, stderr) = match result {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(format!("{tool} is missing, run “sudo {shown}” yourself")),
        Err(e) => return Err(format!("could not run {tool} ({e})")),
    };
    if status.success() {
        return Ok(());
    }
    if elevate == Elevate::Polkit && matches!(status.code(), Some(126 | 127)) {
        return Err("the password prompt was dismissed or no polkit agent is running, run “rhylo update” in a terminal instead".into());
    }
    let last = stderr.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    if last.is_empty() {
        Err(format!("{} failed ({status})", args[0].to_string_lossy()))
    } else {
        Err(format!("{} failed: {last}", args[0].to_string_lossy()))
    }
}

fn run_tool(cmd: &mut std::process::Command, what: &str) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("could not run {what} ({e})"))?;
    if status.success() { Ok(()) } else { Err(format!("{what} failed ({status})")) }
}

fn build_in(dir: &Path, tarball: &[u8]) -> Result<Vec<u8>, String> {
    let archive = dir.join("source.tar.gz");
    let src = dir.join("source");
    std::fs::write(&archive, tarball).map_err(|e| format!("could not save the source ({e})"))?;
    std::fs::create_dir_all(&src).map_err(|e| format!("could not unpack the source ({e})"))?;
    run_tool(
        std::process::Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&src)
            .arg("--strip-components=1"),
        "tar",
    )?;
    let out = std::process::Command::new("cargo")
        .args(["build", "--release", "--locked", "--message-format=json-render-diagnostics", "--manifest-path"])
        .arg(src.join("Cargo.toml"))
        .current_dir(&src)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("could not run cargo build ({e})"))?;
    if !out.status.success() {
        return Err(format!("cargo build failed ({})", out.status));
    }
    let exe = built_executable(&String::from_utf8_lossy(&out.stdout)).ok_or("the build left no binary")?;
    std::fs::read(&exe).map_err(|e| format!("could not read the built binary {} ({e})", exe.display()))
}

fn built_executable(messages: &str) -> Option<PathBuf> {
    messages
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["reason"] == "compiler-artifact" && m["target"]["name"] == "rhylo")
        .filter(|m| m["target"]["kind"].as_array().is_some_and(|k| k.iter().any(|v| v == "bin")))
        .filter_map(|m| m["executable"].as_str().map(PathBuf::from))
        .next_back()
}

struct BuildDir(PathBuf);

impl Drop for BuildDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl BuildDir {
    fn create() -> Result<Self, String> {
        use std::hash::{BuildHasher, Hasher};
        #[cfg(unix)]
        use std::os::unix::fs::DirBuilderExt;
        let root = std::env::temp_dir();
        for _ in 0..16 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            h.write_u32(std::process::id());
            let dir = root.join(format!("rhylo-build-{:016x}", h.finish()));
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            builder.mode(0o700);
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("could not create {} ({e})", dir.display())),
            }
        }
        Err(format!("could not create a build folder in {}", root.display()))
    }
}

pub fn has_cargo() -> bool {
    std::process::Command::new("cargo")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub async fn build_from_source<F>(client: &reqwest::Client, release: &Release, progress: F) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64),
{
    let dest = install_path()?;
    if !has_cargo() {
        return Err("building needs cargo, install Rust from https://rustup.rs".into());
    }
    let source = Asset {
        name: format!("{}.tar.gz", release.tag),
        url: format!("https://github.com/{REPO}/archive/refs/tags/{}.tar.gz", release.tag),
        size: 0,
    };
    let tarball = download(client, &source, progress).await?;
    let dir = BuildDir::create()?;
    let version = release.version.clone();
    let path = dest.clone();
    tokio::task::spawn_blocking(move || {
        let result = build_in(&dir.0, &tarball).and_then(|data| replace(&path, &data, &version));
        drop(dir);
        result
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(dest)
}

fn restart_args(front: &[&str]) -> Vec<std::ffi::OsString> {
    let mut args = crate::config::relaunch_args();
    args.extend(crate::overrides::relaunch_args());
    args.extend(front.iter().map(std::ffi::OsString::from));
    args
}

#[cfg(unix)]
pub fn restart(path: &Path, front: &[&str]) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(path).args(restart_args(front)).exec()
}

#[cfg(not(unix))]
pub fn restart(path: &Path, front: &[&str]) -> std::io::Error {
    match std::process::Command::new(path).args(restart_args(front)).spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v1.0.1", "1.0.0"));
        assert!(is_newer("1.1.0", "1.0.9"));
        assert!(is_newer("v2.0.0", "1.12.30"));
        assert!(!is_newer("v1.0.0", "1.0.0"));
        assert!(!is_newer("v0.12.0", "1.0.0"));
        assert!(!is_newer("nightly", "1.0.0"));
        assert_eq!(parse_version("v1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2.3.4"), None);
    }

    #[test]
    fn reads_a_github_release() {
        let json = r###"{
            "tag_name": "v1.0.1",
            "html_url": "https://github.com/BajekekButLost/rhylo/releases/tag/v1.0.1",
            "body": "## Notes\n\nRhylo 1.0.1: updates from inside\nthe app.\n\n## Features\n\n- stuff",
            "assets": [
                {"name": "rhylo-v1.0.1-aarch64-linux", "browser_download_url": "https://example.com/arm", "size": 5},
                {"name": "rhylo-v1.0.1-x86_64-linux", "browser_download_url": "https://example.com/x86", "size": 7}
            ]
        }"###;
        let gh: GhRelease = serde_json::from_str(json).unwrap();
        let r = release_from(gh, Origin::Standalone, Some("x86_64")).unwrap();
        assert_eq!(r.version, "1.0.1");
        assert_eq!(r.summary, "Rhylo 1.0.1: updates from inside the app.");
        assert_eq!(r.asset.as_ref().map(|a| (a.url.as_str(), a.size)), Some(("https://example.com/x86", 7)));
        assert!(r.installable());
        let gh: GhRelease = serde_json::from_str(json).unwrap();
        assert!(release_from(gh, Origin::Standalone, Some("riscv64")).unwrap().asset.is_none());
        let gh: GhRelease = serde_json::from_str(&json.replace("\"v1.0.1\"", "\"v1.0.1\", \"prerelease\": true")).unwrap();
        assert!(release_from(gh, Origin::Standalone, Some("x86_64")).is_none());
    }

    #[test]
    fn picks_the_asset_for_the_install_method() {
        let json = r###"{
            "tag_name": "v1.3.0",
            "html_url": "https://github.com/BajekekButLost/rhylo/releases/tag/v1.3.0",
            "assets": [
                {"name": "rhylo-v1.3.0-x86_64-linux", "browser_download_url": "https://example.com/bin", "size": 1},
                {"name": "rhylo-v1.3.0-x86_64.deb", "browser_download_url": "https://example.com/deb", "size": 2},
                {"name": "rhylo-v1.3.0-aarch64.rpm", "browser_download_url": "https://example.com/rpm", "size": 3},
                {"name": "rhylo-v1.3.0-x86_64.flatpak", "browser_download_url": "https://example.com/flatpak", "size": 4},
                {"name": "rhylo-v1.3.0-x86_64.AppImage", "browser_download_url": "https://example.com/appimage", "size": 5}
            ]
        }"###;
        let pick = |origin, arch| release_from(serde_json::from_str(json).unwrap(), origin, Some(arch)).unwrap();
        let deb = pick(Origin::Release(Manager::Deb), "x86_64");
        assert_eq!(deb.asset.as_ref().map(|a| a.url.as_str()), Some("https://example.com/deb"));
        assert!(deb.installable());
        assert_eq!(deb.link(), deb.url);
        assert!(pick(Origin::Release(Manager::Rpm), "aarch64").installable());
        assert!(!pick(Origin::Release(Manager::Rpm), "x86_64").installable());
        let flatpak = pick(Origin::Flatpak { user: false }, "x86_64");
        assert!(!flatpak.installable());
        assert_eq!(flatpak.link(), "https://example.com/flatpak");
        assert_eq!(flatpak.command().as_deref(), Some("flatpak install --reinstall ~/Downloads/rhylo-v1.3.0-x86_64.flatpak"));
        let appimage = pick(Origin::AppImage, "x86_64");
        assert!(!appimage.installable());
        assert_eq!(appimage.link(), "https://example.com/appimage");
        assert_eq!(appimage.command(), None);
        let copr = pick(Origin::Copr, "x86_64");
        assert!(copr.asset.is_none() && !copr.installable());
        let status = Status::Available(copr);
        assert!(status.brief().contains("Run: sudo dnf upgrade --refresh rhylo"), "{}", status.brief());
        assert_eq!(status.value(), "v1.3.0 available");
    }

    #[test]
    fn builds_package_manager_commands() {
        let file = Path::new("/tmp/x/rhylo-v1.3.0-x86_64.pkg.tar.zst");
        let args: Vec<String> = package_command(Manager::Pacman, file).iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["pacman", "-U", "--noconfirm", "/tmp/x/rhylo-v1.3.0-x86_64.pkg.tar.zst"]);
        let args = package_command(Manager::Deb, Path::new("/tmp/x/r.deb"));
        assert_eq!(args.first().map(|a| a.to_string_lossy().into_owned()).as_deref(), Some("apt-get"));
    }

    fn gh(tag: &str, body: &str, extra: &str) -> GhRelease {
        let json = format!(
            r#"{{"tag_name": "{tag}", "html_url": "https://example.com/{tag}", "body": {}, "published_at": "2026-12-0{}T10:00:00Z" {extra}}}"#,
            serde_json::to_string(body).unwrap(),
            tag.chars().last().unwrap()
        );
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn collects_notes_between_the_running_and_the_latest_release() {
        let list = vec![
            gh("v0.2.2", "- two two", ""),
            gh("v0.3.0-beta.1", "- beta", r#", "prerelease": true"#),
            gh("v0.2.3", "## Fixes\n- two three", r#", "assets": [{"name": "rhylo-v0.2.3-x86_64-linux", "browser_download_url": "https://example.com/bin", "size": 3}]"#),
            gh("v0.2.4", "- draft", r#", "draft": true"#),
            gh("v0.2.1", "- two one", ""),
            gh("v0.2.0", "- current", ""),
            gh("v0.1.0", "- old", ""),
        ];
        assert!(reached(&list, "0.2.0"));
        assert!(!reached(&list[..5], "0.2.0"));
        let r = collect(list, "0.2.0", Origin::Standalone, Some("x86_64")).unwrap();
        assert_eq!(r.version, "0.2.3");
        assert_eq!(r.asset.as_ref().map(|a| a.url.as_str()), Some("https://example.com/bin"));
        let versions: Vec<&str> = r.notes.iter().map(|n| n.version.as_str()).collect();
        assert_eq!(versions, ["0.2.3", "0.2.2", "0.2.1"]);
        assert_eq!(r.notes[0].date.as_deref(), Some("Dec 3, 2026"));
        assert_eq!(r.notes[0].url, "https://example.com/v0.2.3");
        assert_eq!(r.notes[0].blocks[0], crate::release_notes::Block::Heading("Fixes".into()));
        assert!(collect(vec![gh("v0.2.0", "", ""), gh("v0.1.0", "", "")], "0.2.0", Origin::Standalone, None).is_none());
        assert_eq!(pretty_date("bad"), None);
    }

    #[test]
    fn spots_development_builds() {
        assert!(is_dev_build(Path::new("/home/me/rhylo/target/release/rhylo")));
        assert!(is_dev_build(Path::new("/home/me/rhylo/target/debug/rhylo")));
        assert!(is_dev_build(Path::new("/home/me/rhylo/target/debug/deps/rhylo-1234")));
        assert!(!is_dev_build(Path::new("/home/me/.local/bin/rhylo")));
        assert!(!is_dev_build(Path::new("/opt/release/rhylo")));
    }

    #[tokio::test]
    #[ignore]
    async fn live_check_and_install() {
        let client = crate::providers::http_client();
        let newer = check(&client).await.unwrap();
        assert!(newer.as_ref().is_none_or(|r| is_newer(&r.version, CURRENT)));
        let tag = "v1.0.0";
        let name = Origin::Standalone.asset_name(tag, "x86_64").unwrap();
        let asset = Asset {
            url: format!("https://github.com/{REPO}/releases/download/{tag}/{name}"),
            name,
            size: 0,
        };
        let mut seen = 0;
        let data = download(&client, &asset, |done, _| seen = done).await.unwrap();
        assert_eq!(seen, data.len() as u64);
        let dir = std::env::temp_dir().join(format!("rhylo-live-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("rhylo");
        std::fs::write(&dest, "old").unwrap();
        replace(&dest, &data, "1.0.0").unwrap();
        assert_eq!(std::fs::metadata(&dest).unwrap().len(), data.len() as u64);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_the_built_binary_in_cargo_messages() {
        let messages = [
            r#"{"reason":"compiler-artifact","target":{"kind":["lib"],"name":"serde"},"executable":null}"#,
            "not json",
            r#"{"reason":"compiler-artifact","target":{"kind":["bin"],"name":"rhylo"},"executable":"/b/target/x86_64-unknown-linux-musl/release/rhylo"}"#,
            r#"{"reason":"build-finished","success":true}"#,
        ]
        .join("\n");
        assert_eq!(
            built_executable(&messages),
            Some(PathBuf::from("/b/target/x86_64-unknown-linux-musl/release/rhylo"))
        );
        assert_eq!(built_executable(r#"{"reason":"build-finished","success":false}"#), None);
    }

    #[test]
    fn build_folders_are_private_fresh_and_cleaned_up() {
        use std::os::unix::fs::PermissionsExt;
        let a = BuildDir::create().unwrap();
        let b = BuildDir::create().unwrap();
        assert_ne!(a.0, b.0);
        assert_eq!(std::fs::metadata(&a.0).unwrap().permissions().mode() & 0o777, 0o700);
        let path = a.0.clone();
        std::fs::write(path.join("x"), "y").unwrap();
        drop(a);
        assert!(!path.exists());
    }

    #[test]
    fn swaps_in_a_verified_binary() {
        let dir = std::env::temp_dir().join(format!("rhylo-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("rhylo");
        std::fs::write(&dest, "old").unwrap();
        let good = b"#!/bin/sh\necho 'rhylo 9.9.9'\n";
        let bad = b"#!/bin/sh\necho 'rhylo 0.0.1'\n";
        let err = replace(&dest, bad, "9.9.9").unwrap_err();
        assert!(err.contains("expected “rhylo 9.9.9”"), "{err}");
        assert_eq!(std::fs::read(&dest).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        replace(&dest, good, "9.9.9").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), good);
        let _ = std::fs::remove_dir_all(dir);
    }
}
