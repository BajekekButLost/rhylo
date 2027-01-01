use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

use super::{Drawing, Facts};
use crate::config::Config;

const PRIVATE: [&str; 3] = ["key", "secret", "token"];
const PERSONAL_FACTS: [&str; 3] = ["", "Target", "Message"];

fn changed(prefix: &str, now: &Value, usual: &Value, out: &mut Vec<(String, String)>) {
    if let (Value::Object(a), Value::Object(b)) = (now, usual) {
        for (key, value) in a {
            let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
            changed(&path, value, b.get(key).unwrap_or(&Value::Null), out);
        }
    } else if now != usual {
        let name = prefix.rsplit('.').next().unwrap_or(prefix).to_lowercase();
        let private = now.is_string() && PRIVATE.iter().any(|p| name.ends_with(p));
        out.push((prefix.to_string(), if private { "(removed)".into() } else { now.to_string() }));
    }
}

fn without_home(text: &str, home: Option<&Path>) -> String {
    match home.and_then(Path::to_str).filter(|h| h.len() > 1) {
        Some(home) => text.replace(home, "~").replace(&home.replace('\\', "\\\\"), "~"),
        None => text.to_string(),
    }
}

fn system() -> String {
    #[cfg(not(windows))]
    let name = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|n| n.trim_matches('"').to_string())));
    #[cfg(windows)]
    let name: Option<String> = None;
    format!("{} ({})", name.unwrap_or_else(|| std::env::consts::OS.into()), std::env::consts::ARCH)
}

fn display() -> String {
    let set = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let kind = if set("WAYLAND_DISPLAY").is_some() {
        "Wayland"
    } else if set("DISPLAY").is_some() {
        "X11"
    } else {
        return "native".into();
    };
    match set("XDG_CURRENT_DESKTOP") {
        Some(desktop) => format!("{kind}, {desktop}"),
        None => kind.into(),
    }
}

pub fn write(cfg: &Config, facts: &[Facts], drawing: &Drawing) -> String {
    write_with(cfg, facts, drawing, dirs::home_dir().as_deref())
}

fn write_with(cfg: &Config, facts: &[Facts], drawing: &Drawing, home: Option<&Path>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Rhylo {} ({})", crate::update::CURRENT, if cfg!(debug_assertions) { "debug" } else { "release" });
    let _ = writeln!(out, "System: {}", system());
    let _ = writeln!(out, "Display: {}", display());
    let _ = writeln!(out, "Graphics: {}", drawing.gpu);
    let _ = writeln!(out, "Window: {} × {} at {:.2}x", drawing.size.0, drawing.size.1, drawing.scale);
    let _ = writeln!(out, "Frames: {}", drawing.pacing);
    for group in facts {
        let _ = writeln!(out, "\n{}", group.title);
        for (name, value) in group.rows.iter().filter(|(name, _)| !PERSONAL_FACTS.contains(name)) {
            let _ = writeln!(out, "  {name}: {value}");
        }
    }
    let as_json = |c: &Config| serde_json::to_value(c).unwrap_or(Value::Null);
    let mut settings = Vec::new();
    changed("", &as_json(cfg), &as_json(&Config::default()), &mut settings);
    let _ = writeln!(out, "\nChanged settings");
    if settings.is_empty() {
        let _ = writeln!(out, "  none");
    }
    for (key, value) in settings {
        let _ = writeln!(out, "  {key}: {value}");
    }
    without_home(&out, home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_leaves_private_things_out() {
        let mut cfg = Config::default();
        cfg.providers.spicy_lyrics.api_key = "sk_very_private".into();
        cfg.providers.local_library.default_dir = "/home/someone/Music".into();
        cfg.desktop.max_fps = 144;
        let facts = [Facts {
            title: "Scrolling",
            rows: vec![("Target", "line 3: words of a song".into()), ("Lead", "250 ms".into())],
        }];
        let text = write_with(&cfg, &facts, &Drawing::default(), Some(Path::new("/home/someone")));
        assert!(!text.contains("sk_very_private") && !text.contains("someone") && !text.contains("words of a song"), "{text}");
        assert!(text.contains("~/Music") && text.contains("desktop.maxFps: 144") && text.contains("Lead: 250 ms"), "{text}");
    }
}
