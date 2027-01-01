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
pub fn open_url(url: &str) {
    crate::win::open(url);
}

#[cfg(not(windows))]
pub fn open_url(url: &str) {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let opened = std::process::Command::new(opener)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(e) = opened {
        log::warn!("could not run {opener}: {e}");
    }
}
