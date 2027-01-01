const TERMINAL_MAX: usize = 74_000;
const CUT: &str = "… older lines left out, the terminal's clipboard only takes short text …\n";

#[derive(Debug, PartialEq, Eq)]
pub enum Copied {
    Done,
    Terminal { text: String, cut: bool },
}

#[cfg(windows)]
pub fn copy(text: &str) -> Result<(), String> {
    if crate::win::clipboard::write(text) { Ok(()) } else { Err("Could not copy to the clipboard".into()) }
}

#[cfg(not(windows))]
pub fn copy(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let mut cmds: Vec<&[&str]> = Vec::new();
    if cfg!(target_os = "macos") {
        cmds.push(&["pbcopy"]);
    } else {
        if wayland {
            cmds.push(&["wl-copy"]);
        }
        cmds.push(&["xclip", "-selection", "clipboard"]);
        cmds.push(&["xsel", "--clipboard", "--input"]);
        if !wayland {
            cmds.push(&["wl-copy"]);
        }
    }
    let mut missing = Vec::new();
    for cmd in cmds {
        let child = Command::new(cmd[0]).args(&cmd[1..]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        let Ok(mut child) = child else {
            missing.push(cmd[0]);
            continue;
        };
        let wrote = child.stdin.take().map(|mut i| i.write_all(text.as_bytes()).is_ok()).unwrap_or(false);
        let ok = child.wait().is_ok_and(|s| s.success());
        log::debug!("{} copied {} bytes: {}", cmd[0], text.len(), if wrote && ok { "done" } else { "failed" });
        if wrote && ok {
            return Ok(());
        }
    }
    if missing.is_empty() {
        return Err("Could not copy to the clipboard".into());
    }
    Err(format!("Could not copy: install {}", missing.join(" or ")))
}

pub fn copy_from_terminal(text: String, remote: bool) -> Copied {
    if !remote && copy(&text).is_ok() {
        return Copied::Done;
    }
    let short = shorten(&text, TERMINAL_MAX);
    Copied::Terminal {
        cut: short.len() < text.len(),
        text: short,
    }
}

fn shorten(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let head = text.find("\n\n").map_or(0, |i| i + 2);
    let head = if head + CUT.len() < max / 2 { &text[..head] } else { "" };
    let mut from = text.len() - (max - head.len() - CUT.len());
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let from = text[from..].find('\n').map_or(from, |i| from + i + 1);
    format!("{head}{CUT}{}", &text[from..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_start_and_the_newest_lines() {
        assert_eq!(shorten("short", 100), "short");
        let lines: String = (0..100).map(|i| format!("zeile {i} ä\n")).collect();
        let text = format!("Rhylo 1 log\nSystem x\n\n{lines}");
        let short = shorten(&text, 400);
        assert!(short.len() <= 400);
        assert!(short.starts_with(&format!("Rhylo 1 log\nSystem x\n\n{CUT}zeile ")));
        assert!(short.ends_with("zeile 99 ä\n"));
    }

    #[test]
    fn goes_through_the_terminal_over_ssh() {
        let copied = copy_from_terminal("hello".into(), true);
        assert_eq!(copied, Copied::Terminal { text: "hello".into(), cut: false });
    }
}
