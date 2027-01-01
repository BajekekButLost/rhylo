use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};

pub mod clips;
pub mod provider;
pub mod releases;
pub mod songs;

const FLAG: &str = "--fool-me-one-time";

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn take_flag(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    let (args, found) = split_flag(args);
    if found {
        ENABLED.store(true, Ordering::Relaxed);
        crate::logs::verbose();
    }
    args
}

pub fn without_flag(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    split_flag(args).0
}

fn split_flag(args: impl IntoIterator<Item = OsString>) -> (Vec<OsString>, bool) {
    let mut found = false;
    let mut literal = false;
    let kept = args
        .into_iter()
        .filter(|arg| {
            literal |= arg == "--";
            let hit = !literal && arg == FLAG;
            found |= hit;
            !hit
        })
        .collect();
    (kept, found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, Parser};

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_flag_is_taken_out_wherever_it_stands() {
        for list in [&["rhylo", FLAG][..], &["rhylo", FLAG, "--no-controls"], &["rhylo", "--no-controls", FLAG]] {
            let (kept, found) = split_flag(args(list));
            assert!(found && !kept.iter().any(|a| a == FLAG));
            assert!(crate::cli::Cli::try_parse_from(kept).is_ok());
        }
        assert_eq!(split_flag(args(&["rhylo", "--", FLAG])), (args(&["rhylo", "--", FLAG]), false));
        assert_eq!(split_flag(args(&["rhylo", "tui"])), (args(&["rhylo", "tui"]), false));
    }

    #[test]
    fn nothing_gives_the_flag_away() {
        let mut command = crate::cli::Cli::command();
        let help = command.render_long_help().to_string();
        assert!(!help.contains(FLAG));
        let near = format!("{}s", FLAG);
        for wrong in [near.as_str(), "--fool", "--fool-me"] {
            let error = crate::cli::Cli::try_parse_from(["rhylo", wrong]).unwrap_err().to_string();
            assert!(!error.contains(&format!("{FLAG}'")), "{error}");
        }
    }
}
