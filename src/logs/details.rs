use std::path::Path;
use std::time::SystemTime;

use super::Filter;
use super::clock::Stamp;
use crate::config::{self, Config};

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn header(name: &str, file: &Path, level: Filter) -> String {
    let mut rows = vec![
        ("Started", Stamp::local(SystemTime::now()).full()),
        ("Running as", format!("{name}, process {}", std::process::id())),
        ("Started with", arguments()),
        ("Build", format!("{} for {} {}", if cfg!(debug_assertions) { "debug" } else { "release" }, std::env::consts::OS, std::env::consts::ARCH)),
        ("Installed as", format!("{:?}", crate::origin::current())),
        ("Program", std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|e| format!("unknown ({e})"))),
    ];
    rows.extend(system());
    rows.extend([
        ("Config", Config::path().display().to_string()),
        ("State", config::state_file().display().to_string()),
        ("Cache", config::cache_dir().display().to_string()),
        ("Library", config::library_dir().display().to_string()),
        ("Log file", file.display().to_string()),
        ("Log level", level.as_str().to_lowercase()),
    ]);
    let mut out = format!("Rhylo {VERSION} log\n");
    for (label, value) in rows {
        if !value.trim().is_empty() {
            out.push_str(&format!("{label:<13} {}\n", value.trim()));
        }
    }
    out.push('\n');
    out
}

fn arguments() -> String {
    let args: Vec<String> = crate::dev::without_flag(std::env::args_os()).into_iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if args.is_empty() { "no options".into() } else { args.join(" ") }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn joined(names: &[&str]) -> String {
    names.iter().filter_map(|n| env(n)).collect::<Vec<_>>().join(", ")
}

fn cores() -> String {
    std::thread::available_parallelism().map(|n| format!("{n} threads")).unwrap_or_default()
}

#[cfg(target_os = "linux")]
pub fn system() -> Vec<(&'static str, String)> {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let field = |text: &str, key: &str, split: char| {
        text.lines()
            .filter_map(|l| l.split_once(split))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().trim_matches('"').to_string())
            .unwrap_or_default()
    };
    let os = field(&read("/etc/os-release"), "PRETTY_NAME", '=');
    let kernel = read("/proc/sys/kernel/osrelease").trim().to_string();
    let cpu = field(&read("/proc/cpuinfo"), "model name", ':');
    let memory = field(&read("/proc/meminfo"), "MemTotal", ':');
    let memory = memory.trim_end_matches(" kB").parse::<f64>().map(|kb| format!("{:.1} GB", kb / 1_048_576.0)).unwrap_or_default();
    vec![
        ("System", format!("{os}, Linux {kernel}").trim_start_matches(", ").to_string()),
        ("Processor", format!("{cpu}, {}", cores()).trim_start_matches(", ").to_string()),
        ("Memory", memory),
        ("Desktop", joined(&["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE"])),
        ("Displays", displays()),
        ("Terminal", joined(&["TERM", "TERM_PROGRAM", "COLORTERM"])),
        ("Language", env("LC_ALL").or_else(|| env("LANG")).unwrap_or_default()),
    ]
}

#[cfg(target_os = "linux")]
fn displays() -> String {
    ["WAYLAND_DISPLAY", "DISPLAY"].iter().filter_map(|n| env(n).map(|v| format!("{n}={v}"))).collect::<Vec<_>>().join(", ")
}

#[cfg(windows)]
pub fn system() -> Vec<(&'static str, String)> {
    let version = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").ok();
    let value = |name: &str| version.as_ref().and_then(|k| k.get_string(name).ok()).unwrap_or_default();
    vec![
        ("System", format!("{} {} (build {})", value("ProductName"), value("DisplayVersion"), value("CurrentBuildNumber"))),
        ("Processor", format!("{}, {}", env("PROCESSOR_IDENTIFIER").unwrap_or_default(), cores())),
    ]
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn system() -> Vec<(&'static str, String)> {
    vec![("Processor", cores()), ("Terminal", joined(&["TERM", "TERM_PROGRAM"]))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_the_version_and_the_system() {
        let text = header("window", Path::new("/logs/a.log"), Filter::Info);
        assert!(text.starts_with(&format!("Rhylo {VERSION} log\nStarted ")));
        assert!(text.starts_with(super::super::files::SIGNATURE));
        assert!(text.contains("\nRunning as    window, process "));
        assert!(text.contains("\nLog file      /logs/a.log\nLog level     info\n\n"));
    }
}
