pub mod store;

pub fn edition_free(album: &str) -> String {
    let mut current = album.trim().to_string();
    loop {
        let stripped = strip_once(&current);
        if stripped == current {
            break;
        }
        current = stripped;
    }
    if squash(&current).is_empty() { album.trim().to_string() } else { current.trim().to_string() }
}

fn strip_once(s: &str) -> String {
    let trimmed = s.trim_end();
    if let Some(close @ (')' | ']')) = trimmed.chars().last() {
        let open = if close == ')' { '(' } else { '[' };
        if let Some(at) = trimmed.rfind(open) {
            let note = &trimmed[at + 1..trimmed.len() - 1];
            if is_edition_note(note) {
                return trimmed[..at].trim_end().to_string();
            }
        }
    }
    for dash in [" - ", " – ", " — "] {
        if let Some(at) = trimmed.rfind(dash) {
            let note = &trimmed[at + dash.len()..];
            if !note.contains(['(', ')', '[', ']']) && is_edition_note(note) {
                return trimmed[..at].trim_end().to_string();
            }
        }
    }
    s.to_string()
}

const EDITION_WORDS: [&str; 12] = ["deluxe", "edition", "remaster", "remastered", "expanded", "anniversary", "bonus", "reissue", "ep", "single", "explicit", "clean"];

pub fn is_edition_note(note: &str) -> bool {
    let words: Vec<String> = words(note);
    words.iter().any(|w| EDITION_WORDS.contains(&w.as_str())) && !words.iter().any(|w| w == "live")
}

pub fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub fn lookup_key(artist: &str, album: &str) -> String {
    format!("{}|{}", squash(artist), squash(&edition_free(album)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_edition_notes_only() {
        assert_eq!(edition_free("Plastic Beach (Deluxe Version)"), "Plastic Beach");
        assert_eq!(edition_free("Currents [Remastered] - EP"), "Currents");
        assert_eq!(edition_free("Time (Live)"), "Time (Live)");
        assert_eq!(edition_free("Alive 2007 - Live Deluxe Edition"), "Alive 2007 - Live Deluxe Edition");
        assert_eq!(edition_free("(Deluxe)"), "(Deluxe)");
        assert_eq!(edition_free("Folklore (Bonus Track Version)"), "Folklore");
    }

    #[test]
    fn keys_ignore_case_and_punctuation() {
        assert_eq!(lookup_key("Gorillaz", "Plastic Beach (Deluxe Version)"), lookup_key("gorillaz", "plastic beach"));
        assert_ne!(lookup_key("Gorillaz", "Plastic Beach"), lookup_key("Gorillaz", "Demon Days"));
    }
}
