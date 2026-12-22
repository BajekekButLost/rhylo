use crossterm::event::{KeyCode, KeyEvent};

use crate::config::Config;
use crate::providers::{ordered_ids, provider_name};
use crate::ui::settings::{Item, Kind, Section, SettingsOutcome, SettingsState, provider_page, sections};
use crate::ui::textedit::{Edit, TextEdit};

pub const PROVIDERS_SECTION: &str = "Providers";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub section: usize,
    pub page: Option<String>,
    pub item: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub group: String,
    pub label: String,
    pub spot: Spot,
}

#[derive(Debug, Clone, Default)]
pub struct Search {
    pub edit: TextEdit,
    pub focused: bool,
    pub pick: usize,
    pub opened: Option<Spot>,
    pub opens: u32,
}

impl Search {
    pub fn query(&self) -> &str {
        self.edit.text().trim()
    }

    pub fn active(&self) -> bool {
        !self.query().is_empty()
    }

    pub fn clear(&mut self) {
        self.edit.set("");
        self.pick = 0;
    }

    pub fn paste(&mut self, text: &str) {
        self.edit.paste(text);
        self.pick = 0;
    }
}

pub fn focus(state: &mut SettingsState) {
    state.editing = None;
    state.confirm = None;
    state.search.focused = true;
    state.search.edit.select_all();
}

pub fn open(state: &mut SettingsState, cfg: &Config, index: usize) {
    let Some(found) = search(cfg, state.pixel, state.search.query()).into_iter().nth(index) else { return };
    state.editing = None;
    state.confirm = None;
    state.section = found.spot.section;
    state.page = found.spot.page.clone();
    state.item = found.spot.item;
    state.search.pick = index;
    state.search.opened = Some(found.spot);
    state.search.opens = state.search.opens.wrapping_add(1);
}

pub fn handle_key(state: &mut SettingsState, cfg: &Config, key: KeyEvent) -> Option<SettingsOutcome> {
    if !state.search.focused {
        let busy = state.editing.is_some() || state.confirm.is_some();
        if key.code != KeyCode::Esc || busy || !state.search.active() {
            return None;
        }
        state.search.clear();
        return Some(SettingsOutcome::None);
    }
    match key.code {
        KeyCode::Esc => {
            state.search.clear();
            state.search.focused = false;
        }
        KeyCode::Tab | KeyCode::BackTab => state.search.focused = false,
        KeyCode::Enter => open(state, cfg, state.search.pick),
        KeyCode::Down => {
            let last = search(cfg, state.pixel, state.search.query()).len().saturating_sub(1);
            state.search.pick = (state.search.pick + 1).min(last);
        }
        KeyCode::Up => state.search.pick = state.search.pick.saturating_sub(1),
        _ => {
            let before = state.search.query().to_string();
            let edit = state.search.edit.key(key);
            if state.search.query() != before {
                state.search.pick = 0;
            }
            if let Edit::Copy(s) = edit {
                return Some(SettingsOutcome::Copy(s));
            }
        }
    }
    Some(SettingsOutcome::None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Start,
    Word,
    Name,
    Option,
    Group,
    Description,
}

pub fn search(cfg: &Config, pixel: bool, query: &str) -> Vec<Found> {
    search_in(cfg, &sections(cfg, pixel), query)
}

fn search_in(cfg: &Config, secs: &[Section], query: &str) -> Vec<Found> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let providers = secs.iter().position(|s| s.title == PROVIDERS_SECTION).unwrap_or(0);
    let mut groups: Vec<Vec<(Rank, Found)>> = Vec::new();
    for (section, s) in secs.iter().enumerate() {
        groups.push(matches(&words, s.title, &s.items, section, None));
    }
    for id in ordered_ids(cfg) {
        groups.push(matches(&words, provider_name(&id), &provider_page(&id), providers, Some(&id)));
    }
    groups.retain(|g| !g.is_empty());
    for g in &mut groups {
        g.sort_by_key(|(rank, _)| *rank);
    }
    groups.sort_by_key(|g| g[0].0);
    groups.into_iter().flatten().map(|(_, found)| found).collect()
}

fn matches(words: &[&str], group: &str, items: &[Item], section: usize, page: Option<&str>) -> Vec<(Rank, Found)> {
    let title = group.to_lowercase();
    items
        .iter()
        .enumerate()
        .filter_map(|(item, it)| {
            let found = Found {
                group: group.to_string(),
                label: it.label.clone(),
                spot: Spot { section, page: page.map(str::to_string), item },
            };
            rank(words, &title, it).map(|r| (r, found))
        })
        .collect()
}

fn rank(words: &[&str], group: &str, item: &Item) -> Option<Rank> {
    let label = item.label.to_lowercase();
    if label.starts_with(&words.join(" ")) {
        return Some(Rank::Start);
    }
    let desc = item.desc.to_lowercase();
    let options: Vec<String> = match &item.kind {
        Kind::Choice { options, .. } => options.iter().map(|o| o.to_lowercase()).collect(),
        _ => Vec::new(),
    };
    let one = |w: &str| {
        if starts_word(&label, w) {
            Some(Rank::Word)
        } else if label.contains(w) {
            Some(Rank::Name)
        } else if options.iter().any(|o| starts_word(o, w)) {
            Some(Rank::Option)
        } else if starts_word(group, w) {
            Some(Rank::Group)
        } else if starts_word(&desc, w) {
            Some(Rank::Description)
        } else {
            None
        }
    };
    words.iter().map(|w| one(w)).collect::<Option<Vec<Rank>>>()?.into_iter().max()
}

fn starts_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| !text[..i].chars().next_back().is_some_and(char::is_alphanumeric))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::settings::sections_for;

    fn labels(query: &str) -> Vec<(String, String)> {
        let cfg = Config::default();
        search_in(&cfg, &sections_for(&cfg, true, true), query).into_iter().map(|f| (f.group, f.label)).collect()
    }

    fn has(found: &[(String, String)], group: &str, label: &str) -> bool {
        found.iter().any(|(g, l)| g == group && l == label)
    }

    #[test]
    fn an_empty_search_finds_nothing() {
        assert!(labels("").is_empty());
        assert!(labels("   ").is_empty());
        assert!(labels("zzqqxx").is_empty());
    }

    #[test]
    fn names_come_before_descriptions() {
        let found = labels("scroll ahead");
        assert_eq!(found[0], ("Scrolling".to_string(), "Scroll ahead".to_string()));
        let found = labels("INTERLUDE");
        assert_eq!(found[0].0, "Lyrics");
        assert_eq!(found[0].1, "Interlude dots");
    }

    #[test]
    fn categories_options_and_provider_pages_are_searched() {
        let found = labels("cache");
        assert!(has(&found, "Cache", "Cover caching"));
        assert!(has(&found, "Cache", "Remember missing covers for"));
        assert!(has(&labels("flow"), "Appearance", "Style"));
        assert!(has(&labels("api key"), "Spicy Lyrics", "API key"));
        assert!(has(&labels("lrclib"), PROVIDERS_SECTION, "LRCLIB"));
        assert!(has(&labels("lrclib tolerance"), "LRCLIB", "Duration tolerance"));
    }

    fn press(st: &mut SettingsState, cfg: &mut Config, code: KeyCode) -> SettingsOutcome {
        crate::ui::settings::handle_key(st, cfg, KeyEvent::new(code, crossterm::event::KeyModifiers::NONE))
    }

    #[test]
    fn typing_searches_and_enter_opens_the_picked_result() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        focus(&mut st);
        for c in "duration q".chars() {
            press(&mut st, &mut cfg, KeyCode::Char(c));
        }
        assert_eq!(st.search.query(), "duration q");
        press(&mut st, &mut cfg, KeyCode::Backspace);
        press(&mut st, &mut cfg, KeyCode::Backspace);
        press(&mut st, &mut cfg, KeyCode::Down);
        let want = search(&cfg, true, "duration")[1].spot.clone();
        assert_eq!((st.section, st.item, st.search.opens), (0, 0, 0));
        press(&mut st, &mut cfg, KeyCode::Enter);
        assert_eq!((st.section, &st.page, st.item), (want.section, &want.page, want.item));
        assert_eq!((st.search.opens, st.search.focused, st.search.query()), (1, true, "duration"));
        press(&mut st, &mut cfg, KeyCode::Char('x'));
        assert_eq!(st.search.pick, 0);
    }

    #[test]
    fn escape_clears_the_search_before_it_closes_settings() {
        let mut cfg = Config::default();
        let mut st = SettingsState::new(true);
        focus(&mut st);
        st.search.paste("glow");
        assert!(matches!(press(&mut st, &mut cfg, KeyCode::Esc), SettingsOutcome::None));
        assert!(!st.search.active() && !st.search.focused);
        focus(&mut st);
        st.search.paste("glow");
        press(&mut st, &mut cfg, KeyCode::Tab);
        assert!(st.search.active() && !st.search.focused);
        assert!(matches!(press(&mut st, &mut cfg, KeyCode::Esc), SettingsOutcome::None));
        assert!(!st.search.active());
        assert!(matches!(press(&mut st, &mut cfg, KeyCode::Esc), SettingsOutcome::Close));
    }

    #[test]
    fn every_word_has_to_match() {
        assert!(has(&labels("seek click"), "Scrolling", "Click to seek"));
        assert!(!has(&labels("seek zzqqxx"), "Scrolling", "Click to seek"));
    }

    #[test]
    fn groups_stay_together_and_spots_point_at_their_setting() {
        let cfg = Config::default();
        let secs = sections_for(&cfg, true, true);
        for query in ["lyrics", "cover", "a", "spicy"] {
            let found = search_in(&cfg, &secs, query);
            let mut seen: Vec<&str> = Vec::new();
            for f in &found {
                if seen.last() != Some(&f.group.as_str()) {
                    assert!(!seen.contains(&f.group.as_str()), "{} is split for {query}", f.group);
                    seen.push(&f.group);
                }
                let label = match &f.spot.page {
                    Some(id) => provider_page(id)[f.spot.item].label.clone(),
                    None => secs[f.spot.section].items[f.spot.item].label.clone(),
                };
                assert_eq!(label, f.label);
            }
        }
    }
}
