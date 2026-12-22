use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub fn key_event(key: &Key, mods: ModifiersState) -> Option<KeyEvent> {
    let mut m = KeyModifiers::NONE;
    if mods.control_key() {
        m |= KeyModifiers::CONTROL;
    }
    if mods.alt_key() {
        m |= KeyModifiers::ALT;
    }
    if mods.shift_key() {
        m |= KeyModifiers::SHIFT;
    }
    let code = match key {
        Key::Named(named) => match named {
            NamedKey::Escape => KeyCode::Esc,
            NamedKey::Enter => KeyCode::Enter,
            NamedKey::Tab if mods.shift_key() => KeyCode::BackTab,
            NamedKey::Tab => KeyCode::Tab,
            NamedKey::Backspace => KeyCode::Backspace,
            NamedKey::Delete => KeyCode::Delete,
            NamedKey::ArrowUp => KeyCode::Up,
            NamedKey::ArrowDown => KeyCode::Down,
            NamedKey::ArrowLeft => KeyCode::Left,
            NamedKey::ArrowRight => KeyCode::Right,
            NamedKey::PageUp => KeyCode::PageUp,
            NamedKey::PageDown => KeyCode::PageDown,
            NamedKey::Home => KeyCode::Home,
            NamedKey::End => KeyCode::End,
            NamedKey::Space => KeyCode::Char(' '),
            NamedKey::F1 => KeyCode::F(1),
            NamedKey::F2 => KeyCode::F(2),
            NamedKey::F3 => KeyCode::F(3),
            NamedKey::F4 => KeyCode::F(4),
            NamedKey::F5 => KeyCode::F(5),
            NamedKey::F6 => KeyCode::F(6),
            NamedKey::F7 => KeyCode::F(7),
            NamedKey::F8 => KeyCode::F(8),
            NamedKey::F9 => KeyCode::F(9),
            NamedKey::F10 => KeyCode::F(10),
            NamedKey::F11 => KeyCode::F(11),
            NamedKey::F12 => KeyCode::F(12),
            _ => return None,
        },
        Key::Character(s) => {
            let c = s.chars().next()?;
            if c.is_alphabetic() && !c.is_uppercase() {
                m.remove(KeyModifiers::SHIFT);
            }
            KeyCode::Char(c)
        }
        _ => return None,
    };
    Some(KeyEvent::new(code, m))
}

pub fn is_paste(key: &Key, mods: ModifiersState) -> bool {
    matches!(key, Key::Character(s) if s.eq_ignore_ascii_case("v")) && mods.control_key()
        || matches!(key, Key::Named(NamedKey::Insert)) && mods.shift_key()
}

#[cfg(windows)]
pub fn copy(text: &str) -> Result<(), String> {
    if crate::win::clipboard::write(text) { Ok(()) } else { Err("Could not copy to the clipboard".into()) }
}

#[cfg(windows)]
pub fn open_url(url: &str) {
    crate::win::open(url);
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
        if wrote && ok {
            return Ok(());
        }
    }
    if missing.is_empty() {
        return Err("Could not copy to the clipboard".into());
    }
    Err(format!("Could not copy: install {}", missing.join(" or ")))
}

#[cfg(not(windows))]
pub fn open_url(url: &str) {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(opener)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
