use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent};

use crate::covers::own::{self, Artwork, Draft};
use crate::covers::store::Found;
use crate::covers::{CoverChoice, Offer, Subject};
use crate::ui::textedit::{Edit, TextEdit};

const SEARCH_DEBOUNCE: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Grid,
    Add,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tile {
    Automatic,
    Still,
    Apple(Offer),
    Add,
    Own(Artwork),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Browse(usize),
    Location(usize),
    Save,
}

pub const ROWS: [Row; 5] = [Row::Browse(0), Row::Location(0), Row::Browse(1), Row::Location(1), Row::Save];
pub const SAVE: usize = 4;

#[derive(Debug, Clone, Default)]
pub enum Slot {
    #[default]
    Empty,
    Busy,
    Ready(Draft),
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct SlotForm {
    pub text: String,
    pub slot: Slot,
    pub ticket: u64,
    by_shape: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    None,
    Close,
    Choose(Tile),
    Remove(String),
    Browse(usize),
    Take(usize),
    Save,
    Copy(String),
}

#[derive(Clone)]
pub struct CoverPicker {
    pub seq: u64,
    pub subject: Subject,
    pub choice: Option<CoverChoice>,
    pub auto: Option<Option<Found>>,
    pub view: View,
    pub selected: usize,
    pub columns: usize,
    pub search: TextEdit,
    pub searching: bool,
    pub term: String,
    pub due: Option<Instant>,
    pub pending: bool,
    pub offers: Vec<Offer>,
    pub own: Vec<Artwork>,
    pub confirm_remove: Option<String>,
    pub slots: [SlotForm; 2],
    pub editing: Option<TextEdit>,
    pub saving: bool,
    pub waiting: bool,
    pub error: Option<String>,
}

impl CoverPicker {
    pub fn new(seq: u64, subject: Subject, choice: Option<CoverChoice>, own: Vec<Artwork>) -> Self {
        let term = subject.term();
        let choice = choice.filter(|c| !matches!(c, CoverChoice::Own { id } if !own.iter().any(|a| a.id == *id)));
        let mut picker = Self {
            seq,
            subject,
            choice,
            auto: None,
            view: View::Grid,
            selected: 0,
            columns: 1,
            search: TextEdit::new(term.clone()),
            searching: false,
            term,
            due: None,
            pending: true,
            offers: Vec::new(),
            own,
            confirm_remove: None,
            slots: Default::default(),
            editing: None,
            saving: false,
            waiting: false,
            error: None,
        };
        picker.select_chosen();
        picker
    }

    pub fn terms(&self) -> Vec<String> {
        if self.term == self.subject.term() && self.subject.term().starts_with(self.subject.artist()) {
            return vec![self.term.clone(), self.subject.artist().to_string()];
        }
        vec![self.term.clone()]
    }

    pub fn tiles(&self) -> Vec<Tile> {
        let mut out = vec![Tile::Automatic, Tile::Still, Tile::Add];
        if let Some(CoverChoice::Apple(chosen)) = &self.choice
            && !self.offers.iter().any(|o| o.found.album_id == chosen.found.album_id)
        {
            out.push(Tile::Apple(chosen.clone()));
        }
        out.extend(self.offers.iter().cloned().map(Tile::Apple));
        out.extend(self.own.iter().cloned().map(Tile::Own));
        out
    }

    pub fn is_chosen(&self, tile: &Tile) -> bool {
        match (tile, &self.choice) {
            (Tile::Automatic, None) | (Tile::Still, Some(CoverChoice::Still)) => true,
            (Tile::Apple(o), Some(CoverChoice::Apple(c))) => o.found.album_id == c.found.album_id,
            (Tile::Own(a), Some(CoverChoice::Own { id })) => a.id == *id,
            _ => false,
        }
    }

    fn select_chosen(&mut self) {
        self.selected = self.tiles().iter().position(|t| self.is_chosen(t)).unwrap_or(0);
    }

    pub fn own_start(tiles: &[Tile]) -> usize {
        tiles.iter().position(|t| matches!(t, Tile::Own(_))).unwrap_or(tiles.len())
    }

    pub fn set_offers(&mut self, offers: Vec<Offer>) {
        let kept = self.tiles().get(self.selected).cloned();
        self.pending = false;
        self.offers = offers;
        let tiles = self.tiles();
        self.selected = kept.and_then(|k| tiles.iter().position(|t| *t == k)).unwrap_or(0);
    }

    pub fn search_due(&mut self, now: Instant) -> bool {
        if self.due.is_none_or(|at| now < at) {
            return false;
        }
        self.due = None;
        let term = self.search.text().split_whitespace().collect::<Vec<_>>().join(" ");
        let term = if term.is_empty() { self.subject.term() } else { term };
        if term == self.term && self.error.is_none() {
            return false;
        }
        self.term = term;
        self.pending = true;
        self.error = None;
        true
    }

    pub fn searched(&mut self) {
        self.due = Some(Instant::now() + SEARCH_DEBOUNCE);
    }

    pub fn open_add(&mut self) {
        self.view = View::Add;
        self.selected = 0;
        self.searching = false;
        self.editing = None;
        self.confirm_remove = None;
        self.waiting = false;
        self.error = None;
    }

    pub fn open_grid(&mut self) {
        self.view = View::Grid;
        self.editing = None;
        self.waiting = false;
        self.error = None;
        self.select_chosen();
    }

    pub fn busy(&self) -> bool {
        self.saving || self.pending || self.slots.iter().any(|s| matches!(s.slot, Slot::Busy))
    }

    pub fn ready(&self) -> bool {
        self.slots.iter().any(|s| matches!(s.slot, Slot::Ready(_)))
    }

    pub fn set_location(&mut self, slot: usize, text: String) -> Outcome {
        let form = &mut self.slots[slot];
        let text = text.trim().to_string();
        if text == form.text && !matches!(form.slot, Slot::Failed(_)) {
            return Outcome::None;
        }
        form.ticket += 1;
        form.text = text;
        form.by_shape = false;
        self.error = None;
        if form.text.is_empty() {
            form.slot = Slot::Empty;
            return Outcome::None;
        }
        form.slot = Slot::Busy;
        Outcome::Take(slot)
    }

    pub fn drop_in(&mut self, location: String) -> Outcome {
        if self.view == View::Grid {
            self.open_add();
        }
        let slot = self.slots.iter().position(|s| matches!(s.slot, Slot::Empty | Slot::Failed(_))).unwrap_or(0);
        let outcome = self.set_location(slot, location);
        self.slots[slot].by_shape = true;
        self.editing = None;
        self.selected = SAVE;
        outcome
    }

    pub fn taken(&mut self, slot: usize, ticket: u64, result: Result<Draft, String>) -> Outcome {
        let form = &mut self.slots[slot];
        if form.ticket != ticket || !matches!(form.slot, Slot::Busy) {
            return Outcome::None;
        }
        match result {
            Ok(draft) => {
                form.slot = Slot::Ready(draft);
                self.arrange();
            }
            Err(e) => {
                form.slot = Slot::Failed(e);
                self.waiting = false;
            }
        }
        if self.waiting { self.save() } else { Outcome::None }
    }

    fn arrange(&mut self) {
        let misplaced = |i: usize| match &self.slots[i].slot {
            Slot::Empty => true,
            Slot::Ready(d) => self.slots[i].by_shape && d.is_tall() != (i == 1),
            _ => false,
        };
        if misplaced(0) && misplaced(1) {
            self.slots.swap(0, 1);
            let next = self.slots[0].ticket.max(self.slots[1].ticket) + 1;
            self.slots[0].ticket = next;
            self.slots[1].ticket = next;
        }
    }

    pub fn save(&mut self) -> Outcome {
        if self.saving {
            return Outcome::None;
        }
        self.error = None;
        if self.slots.iter().any(|s| matches!(s.slot, Slot::Busy)) {
            self.waiting = true;
            return Outcome::None;
        }
        self.waiting = false;
        if !self.ready() {
            self.error = Some("Add a video or GIF to at least one of the two first".into());
            return Outcome::None;
        }
        self.saving = true;
        Outcome::Save
    }

    pub fn commit_edit(&mut self) -> Outcome {
        let Some(edit) = self.editing.take() else { return Outcome::None };
        match ROWS.get(self.selected) {
            Some(Row::Location(slot)) => self.set_location(*slot, edit.into_text()),
            _ => Outcome::None,
        }
    }

    fn focus_search(&mut self) {
        self.searching = true;
        self.confirm_remove = None;
        self.search.select_all();
    }

    fn step_grid(&mut self, tiles: &[Tile], dx: i32, dy: i32) {
        let cols = self.columns.max(1) as i32;
        let split = Self::own_start(tiles) as i32;
        let n = tiles.len() as i32;
        let at = self.selected as i32;
        if dx != 0 {
            self.selected = (at + dx).clamp(0, n - 1) as usize;
            return;
        }
        let (start, end) = if at < split { (0, split) } else { (split, n) };
        let (row, col) = ((at - start) / cols, (at - start) % cols);
        let last = (end - start - 1) / cols;
        let next = row + dy;
        self.selected = if (0..=last).contains(&next) {
            (start + next * cols + col).min(end - 1)
        } else if next > last && start < split && split < n {
            (split + col).min(n - 1)
        } else if next < 0 && start == split {
            ((split - 1) / cols * cols + col).min(split - 1)
        } else if next < 0 {
            self.focus_search();
            return;
        } else {
            at
        } as usize;
    }
}

pub fn handle_key(p: &mut CoverPicker, key: KeyEvent) -> Outcome {
    if p.editing.is_some() {
        return edit_key(p, key);
    }
    match p.view {
        View::Grid if p.searching => search_key(p, key),
        View::Grid => grid_key(p, key),
        View::Add => add_key(p, key),
    }
}

fn edit_key(p: &mut CoverPicker, key: KeyEvent) -> Outcome {
    let Some(buf) = p.editing.as_mut() else { return Outcome::None };
    match key.code {
        KeyCode::Esc => p.editing = None,
        KeyCode::Enter => return p.commit_edit(),
        KeyCode::Tab => {
            if let Some(done) = super::library::complete_path(buf.text(), false) {
                buf.set(done);
            }
        }
        _ => {
            if let Edit::Copy(s) = buf.key(key) {
                return Outcome::Copy(s);
            }
        }
    }
    Outcome::None
}

fn search_key(p: &mut CoverPicker, key: KeyEvent) -> Outcome {
    match key.code {
        KeyCode::Esc => p.searching = false,
        KeyCode::Down | KeyCode::Tab => {
            p.searching = false;
            p.selected = 0;
        }
        KeyCode::Enter => {
            p.searching = false;
            p.due = Some(Instant::now());
        }
        _ => match p.search.key(key) {
            Edit::Changed => p.searched(),
            Edit::Copy(s) => return Outcome::Copy(s),
            _ => {}
        },
    }
    Outcome::None
}

fn grid_key(p: &mut CoverPicker, key: KeyEvent) -> Outcome {
    let tiles = p.tiles();
    p.selected = p.selected.min(tiles.len() - 1);
    if let Some(id) = p.confirm_remove.take() {
        if matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter) {
            return Outcome::Remove(id);
        }
        return Outcome::None;
    }
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => return Outcome::Close,
        KeyCode::Left | KeyCode::Char('h') => p.step_grid(&tiles, -1, 0),
        KeyCode::Right | KeyCode::Char('l') => p.step_grid(&tiles, 1, 0),
        KeyCode::Up | KeyCode::Char('k') => p.step_grid(&tiles, 0, -1),
        KeyCode::Down | KeyCode::Char('j') => p.step_grid(&tiles, 0, 1),
        KeyCode::Home | KeyCode::Char('g') => p.selected = 0,
        KeyCode::End | KeyCode::Char('G') => p.selected = tiles.len() - 1,
        KeyCode::Tab | KeyCode::BackTab => {
            let split = CoverPicker::own_start(&tiles);
            p.selected = if p.selected < split && split < tiles.len() { split } else { 0 };
        }
        KeyCode::Char('/') => p.focus_search(),
        KeyCode::Char('i') => p.open_add(),
        KeyCode::Enter | KeyCode::Char(' ') => match &tiles[p.selected] {
            Tile::Add => p.open_add(),
            tile => return Outcome::Choose(tile.clone()),
        },
        KeyCode::Char('d') | KeyCode::Delete | KeyCode::Backspace => {
            if let Tile::Own(a) = &tiles[p.selected] {
                p.confirm_remove = Some(a.id.clone());
            }
        }
        _ => {}
    }
    Outcome::None
}

fn add_key(p: &mut CoverPicker, key: KeyEvent) -> Outcome {
    p.selected = p.selected.min(ROWS.len() - 1);
    let row = ROWS[p.selected];
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => p.open_grid(),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => p.selected = (p.selected + 1).min(ROWS.len() - 1),
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => p.selected = p.selected.saturating_sub(1),
        KeyCode::Left | KeyCode::Char('h') if (2..SAVE).contains(&p.selected) => p.selected -= 2,
        KeyCode::Right | KeyCode::Char('l') if p.selected < 2 => p.selected += 2,
        KeyCode::Home => p.selected = 0,
        KeyCode::End => p.selected = SAVE,
        KeyCode::Enter | KeyCode::Char(' ') => match row {
            Row::Browse(slot) => return Outcome::Browse(slot),
            Row::Location(slot) => p.editing = Some(TextEdit::new(p.slots[slot].text.clone())),
            Row::Save => return p.save(),
        },
        KeyCode::Delete | KeyCode::Backspace => {
            if let Row::Browse(slot) | Row::Location(slot) = row {
                return p.set_location(slot, String::new());
            }
        }
        _ => {}
    }
    Outcome::None
}

fn looks_like_source(text: &str) -> bool {
    text.lines().count() == 1 && (text.starts_with("http://") || text.starts_with("https://") || own::local_path(text).is_ok_and(|p| p.is_file()))
}

pub fn paste(p: &mut CoverPicker, text: &str) -> Outcome {
    let trimmed = text.trim();
    if let Some(buf) = p.editing.as_mut() {
        buf.paste(text);
    } else if p.searching {
        p.search.paste(text);
        p.searched();
    } else if looks_like_source(trimmed) {
        return p.drop_in(trimmed.to_string());
    }
    Outcome::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn offer(id: &str) -> Offer {
        Offer {
            name: id.into(),
            artist: "Artist".into(),
            year: None,
            poster: None,
            found: Found {
                album_id: id.into(),
                square: Some(format!("https://x/{id}")),
                tall: None,
            },
        }
    }

    fn art(id: &str) -> Artwork {
        Artwork {
            id: id.into(),
            album: "Album".into(),
            artist: "Artist".into(),
            square: None,
            tall: None,
            added_at: 1,
        }
    }

    fn picker(choice: Option<CoverChoice>, own: Vec<Artwork>) -> CoverPicker {
        let subject = Subject {
            key: "artist|album".into(),
            artists: vec!["Artist".into()],
            album: "Album (Deluxe Edition)".into(),
            title: "Song".into(),
        };
        CoverPicker::new(1, subject, choice, own)
    }

    #[test]
    fn lists_the_chosen_cover_even_when_the_search_misses_it() {
        let mut p = picker(Some(CoverChoice::Apple(offer("7"))), vec![art("a1")]);
        assert_eq!(p.terms(), ["Artist Album", "Artist"]);
        assert_eq!(p.tiles(), [Tile::Automatic, Tile::Still, Tile::Add, Tile::Apple(offer("7")), Tile::Own(art("a1"))]);
        assert_eq!(p.selected, 3);
        p.set_offers(vec![offer("1"), offer("7")]);
        assert_eq!(p.tiles().len(), 6);
        assert_eq!(p.selected, 4);
        assert!(!p.pending);
    }

    #[test]
    fn a_deleted_artwork_counts_as_automatic() {
        let p = picker(Some(CoverChoice::Own { id: "gone".into() }), Vec::new());
        assert!(p.is_chosen(&Tile::Automatic));
    }

    #[test]
    fn moves_through_both_groups() {
        let mut p = picker(None, vec![art("a1"), art("a2")]);
        p.set_offers((0..4).map(|i| offer(&i.to_string())).collect());
        p.columns = 4;
        handle_key(&mut p, key(KeyCode::Down));
        assert_eq!(p.selected, 4);
        handle_key(&mut p, key(KeyCode::Right));
        handle_key(&mut p, key(KeyCode::Down));
        assert_eq!(p.selected, 8);
        assert_eq!(p.tiles()[p.selected], Tile::Own(art("a2")));
        handle_key(&mut p, key(KeyCode::Up));
        assert_eq!(p.selected, 5);
        handle_key(&mut p, key(KeyCode::Up));
        handle_key(&mut p, key(KeyCode::Up));
        assert!(p.searching);
        handle_key(&mut p, key(KeyCode::Down));
        assert_eq!((p.searching, p.selected), (false, 0));
    }

    #[test]
    fn removing_asks_first() {
        let mut p = picker(None, vec![art("a1")]);
        p.selected = 3;
        assert_eq!(handle_key(&mut p, key(KeyCode::Char('d'))), Outcome::None);
        assert_eq!(p.confirm_remove.as_deref(), Some("a1"));
        assert_eq!(handle_key(&mut p, key(KeyCode::Esc)), Outcome::None);
        handle_key(&mut p, key(KeyCode::Char('d')));
        assert_eq!(handle_key(&mut p, key(KeyCode::Enter)), Outcome::Remove("a1".into()));
    }

    #[test]
    fn searches_after_typing_stops() {
        let mut p = picker(None, Vec::new());
        p.set_offers(Vec::new());
        handle_key(&mut p, key(KeyCode::Char('/')));
        for c in "abc".chars() {
            handle_key(&mut p, key(KeyCode::Char(c)));
        }
        assert!(!p.search_due(Instant::now()));
        assert!(p.search_due(Instant::now() + SEARCH_DEBOUNCE));
        assert_eq!(p.terms(), ["abc"]);
        assert!(p.pending);
        handle_key(&mut p, key(KeyCode::Enter));
        assert!(!p.search_due(Instant::now()));
    }

    #[test]
    fn saving_needs_one_video_and_waits_for_downloads() {
        let mut p = picker(None, Vec::new());
        p.open_add();
        p.selected = SAVE;
        assert_eq!(handle_key(&mut p, key(KeyCode::Enter)), Outcome::None);
        assert!(p.error.is_some());
        p.selected = 1;
        handle_key(&mut p, key(KeyCode::Enter));
        for c in "https://x/a.mp4".chars() {
            handle_key(&mut p, key(KeyCode::Char(c)));
        }
        assert_eq!(handle_key(&mut p, key(KeyCode::Enter)), Outcome::Take(0));
        p.selected = SAVE;
        assert_eq!(handle_key(&mut p, key(KeyCode::Enter)), Outcome::None);
        assert!(p.waiting && !p.saving);
        let ticket = p.slots[0].ticket;
        assert_eq!(p.taken(0, ticket, Err("no".into())), Outcome::None);
        assert!(!p.waiting);
        assert!(matches!(p.slots[0].slot, Slot::Failed(_)));
    }

    #[test]
    fn dropped_files_land_where_they_fit() {
        let mut p = picker(None, Vec::new());
        assert_eq!(p.drop_in("/x/tall.mp4".into()), Outcome::Take(0));
        assert_eq!(p.drop_in("/x/wide.mp4".into()), Outcome::Take(1));
        let tickets = [p.slots[0].ticket, p.slots[1].ticket];
        p.taken(1, tickets[1], Ok(Draft::sample(1920, 1080)));
        assert_eq!(p.slots[1].text, "/x/wide.mp4");
        p.taken(0, tickets[0], Ok(Draft::sample(1080, 1920)));
        assert_eq!([p.slots[0].text.as_str(), p.slots[1].text.as_str()], ["/x/wide.mp4", "/x/tall.mp4"]);

        let mut p = picker(None, Vec::new());
        p.drop_in("/x/tall.mp4".into());
        let ticket = p.slots[0].ticket;
        p.taken(0, ticket, Ok(Draft::sample(1080, 1920)));
        assert!(matches!(p.slots[0].slot, Slot::Empty));
        assert_eq!(p.slots[1].text, "/x/tall.mp4");

        let mut p = picker(None, Vec::new());
        p.open_add();
        p.set_location(0, "/x/tall.mp4".into());
        let ticket = p.slots[0].ticket;
        p.taken(0, ticket, Ok(Draft::sample(1080, 1920)));
        assert_eq!(p.slots[0].text, "/x/tall.mp4");
    }

    #[test]
    fn pasting_a_link_opens_the_add_page() {
        let mut p = picker(None, Vec::new());
        assert_eq!(paste(&mut p, "just words"), Outcome::None);
        assert_eq!(p.view, View::Grid);
        assert_eq!(paste(&mut p, " https://x/a.gif\n"), Outcome::Take(0));
        assert_eq!(p.view, View::Add);
        assert_eq!(p.slots[0].text, "https://x/a.gif");
        assert_eq!(paste(&mut p, "https://x/b.gif"), Outcome::Take(1));
    }
}
