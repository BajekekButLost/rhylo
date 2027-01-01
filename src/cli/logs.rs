use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

use clap::{Args, Subcommand};
use serde_json::json;

use super::{confirm, fail, stdin_piped};
use crate::logs::{self, Found};

const FOLLOW_EVERY: Duration = Duration::from_millis(250);

#[derive(Args, Debug)]
pub struct LogsArgs {
    #[command(subcommand)]
    pub command: LogsCommand,
}

#[derive(Subcommand, Debug)]
pub enum LogsCommand {
    #[command(about = "List the saved logs, oldest first")]
    List {
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Print where a log file is")]
    Path(Pick),
    #[command(about = "Print a log")]
    Show {
        #[command(flatten)]
        pick: Pick,
        #[arg(short, long, help = "Keep running and print new lines as they are written")]
        follow: bool,
    },
    #[command(about = "Delete the saved logs, except those of a running Rhylo")]
    Clear {
        #[arg(short, long, help = "Delete without asking")]
        yes: bool,
    },
}

#[derive(Args, Debug)]
pub struct Pick {
    #[arg(value_name = "LOG", help = "The newest log of window, tui, widget or widget-NAME, or a file name from rhylo logs list; the newest log of all by default")]
    pub log: Option<String>,
    #[arg(short, long, help = "Take the log of the launch before it")]
    pub previous: bool,
}

fn choose<'a>(logs: &'a [Found], pick: &Pick) -> Result<&'a Found, String> {
    let newest = match pick.log.as_deref().map(str::trim) {
        None => logs.last().ok_or("there are no logs yet")?,
        Some(want) => logs
            .iter()
            .rfind(|l| l.file == want || l.name == want || want == "widget" && l.name.starts_with("widget-"))
            .ok_or_else(|| format!("there is no log of “{want}”, see rhylo logs list"))?,
    };
    if !pick.previous {
        return Ok(newest);
    }
    logs.iter()
        .rfind(|l| l.name == newest.name && l.file < newest.file)
        .ok_or_else(|| format!("there is no log before {}", newest.file))
}

pub fn run(args: LogsArgs) -> i32 {
    match args.command {
        LogsCommand::List { json } => list(json),
        LogsCommand::Path(pick) => {
            let logs = logs::list();
            println!("{}", choose(&logs, &pick).unwrap_or_else(|e| fail(e)).path.display());
        }
        LogsCommand::Show { pick, follow } => {
            let logs = logs::list();
            let log = choose(&logs, &pick).unwrap_or_else(|e| fail(e));
            if let Err(e) = show(&log.path, follow) {
                fail(format!("could not read {} ({e})", log.path.display()));
            }
        }
        LogsCommand::Clear { yes } => return clear(yes),
    }
    0
}

fn list(as_json: bool) {
    let logs = logs::list();
    if as_json {
        let rows: Vec<_> = logs
            .iter()
            .map(|l| json!({ "file": l.file, "name": l.name, "path": l.path, "bytes": size(&l.path), "running": logs::in_use(&l.path) }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        return;
    }
    let widest = logs.iter().map(|l| l.file.chars().count()).max().unwrap_or(0);
    for l in &logs {
        let running = if logs::in_use(&l.path) { "  running" } else { "" };
        println!("{:<widest$}  {:>8}{running}", l.file, crate::covers::store::human_size(size(&l.path)));
    }
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn show(path: &Path, follow: bool) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let mut stdout = std::io::stdout().lock();
    let mut at = std::io::copy(&mut file, &mut stdout)?;
    stdout.flush()?;
    if !follow {
        return Ok(());
    }
    loop {
        std::thread::sleep(FOLLOW_EVERY);
        let len = file.metadata()?.len();
        if len < at {
            at = len;
        }
        if len > at {
            file.seek(SeekFrom::Start(at))?;
            at += std::io::copy(&mut Read::by_ref(&mut file).take(len - at), &mut stdout)?;
            stdout.flush()?;
        }
    }
}

fn clear(yes: bool) -> i32 {
    if !yes {
        if stdin_piped() {
            fail("pass --yes to delete the logs without asking");
        }
        if !confirm(&format!("Delete the logs in {}?", logs::folder().display())) {
            return 1;
        }
    }
    let done = logs::clear();
    println!("{}", done.describe());
    i32::from(done.failed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(file: &str, name: &str) -> Found {
        Found {
            file: file.into(),
            name: name.into(),
            path: file.into(),
        }
    }

    #[test]
    fn picks_logs_by_kind_and_age() {
        let logs = [log("1", "window"), log("2", "widget-bar"), log("3", "window"), log("4", "widget-side")];
        let pick = |want: Option<&str>, previous| {
            let pick = Pick { log: want.map(String::from), previous };
            choose(&logs, &pick).map(|l| l.file.clone())
        };
        assert_eq!(pick(None, false).as_deref(), Ok("4"));
        assert!(pick(None, true).is_err());
        assert_eq!(pick(Some("window"), false).as_deref(), Ok("3"));
        assert_eq!(pick(Some("window"), true).as_deref(), Ok("1"));
        assert_eq!(pick(Some("widget-bar"), false).as_deref(), Ok("2"));
        assert_eq!(pick(Some("widget"), false).as_deref(), Ok("4"));
        assert_eq!(pick(Some("2"), false).as_deref(), Ok("2"));
        assert!(pick(Some("tui"), false).is_err());
        assert!(choose(&[], &Pick { log: None, previous: false }).is_err());
    }
}
