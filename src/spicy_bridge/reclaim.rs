use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;

const AMOUNT: &str = "4G";

pub fn spawn() {
    std::thread::spawn(run);
}

fn run() {
    let Some(dir) = own_scope() else { return };
    let path = dir.join("memory.reclaim");
    for request in [format!("{AMOUNT} swappiness=200"), AMOUNT.to_string()] {
        let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(&path) else { return };
        match file.write_all(request.as_bytes()) {
            Ok(()) => return,
            Err(e) if e.raw_os_error() == Some(libc::EINVAL) => continue,
            Err(_) => return,
        }
    }
}

fn own_scope() -> Option<PathBuf> {
    let text = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let rel = text.lines().find_map(|l| l.strip_prefix("0::"))?.trim();
    if !rel.ends_with(".scope") {
        return None;
    }
    let dir = PathBuf::from("/sys/fs/cgroup").join(rel.trim_start_matches('/'));
    let procs = std::fs::read_to_string(dir.join("cgroup.procs")).ok()?;
    let family = family(std::process::id());
    procs
        .split_whitespace()
        .filter_map(|p| p.parse::<u32>().ok())
        .all(|p| family.contains(&p))
        .then_some(dir)
}

fn family(root: u32) -> HashSet<u32> {
    let mut members = HashSet::from([root]);
    let mut frontier = vec![root];
    while let Some(pid) = frontier.pop() {
        let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else { continue };
        for task in tasks.flatten() {
            let Ok(children) = std::fs::read_to_string(task.path().join("children")) else { continue };
            for child in children.split_whitespace().filter_map(|c| c.parse::<u32>().ok()) {
                if members.insert(child) {
                    frontier.push(child);
                }
            }
        }
    }
    members
}
