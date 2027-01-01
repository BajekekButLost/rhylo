use std::path::{Path, PathBuf};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, AppMsg, Overlay};
use crate::covers::own::{self, Artwork, Draft, Shelf};
use crate::covers::store::{Found, Store};
use crate::covers::{self, CoverChoice, Offer, Subject};
#[cfg(not(windows))]
use crate::portal as chooser;
#[cfg(windows)]
use crate::win::chooser;
use crate::ui::covers::{self as covers_ui, CoverPicker, Outcome, Row, Slot, Tile, View};

pub enum CoverMsg {
    Auto(Option<Found>),
    Offers { term: String, result: Result<Vec<Offer>, String> },
    Picked { slot: usize, result: Result<Option<PathBuf>, String> },
    Taken { slot: usize, ticket: u64, result: Result<Draft, String> },
    Saved { key: String, result: Result<Artwork, String> },
    Removed { id: String, result: Result<(), String> },
}

impl App {
    pub fn cover_subject(&self) -> Option<Subject> {
        let on = self.cfg.desktop.animated_covers.enabled && self.cfg.appearance.album_art;
        self.track.as_ref().filter(|_| on).and_then(Subject::of)
    }

    pub fn set_cover_choice(&mut self, key: &str, choice: Option<CoverChoice>) {
        let changed = match choice {
            Some(c) => self.state.covers.insert(key.to_string(), c.clone()) != Some(c),
            None => self.state.covers.remove(key).is_some(),
        };
        if changed {
            self.state.save();
            self.dirty = true;
        }
    }

    pub fn open_covers(&mut self) {
        let Some(subject) = self.cover_subject() else {
            self.notify("This song has no album to choose artwork for");
            return;
        };
        self.covers_seq += 1;
        let shelf = Shelf::default();
        let choice = self.state.covers.get(&subject.key).cloned();
        let picker = CoverPicker::new(self.covers_seq, subject.clone(), choice, shelf.entries());
        let terms = picker.terms();
        let term = picker.term.clone();
        self.set_overlay(Overlay::Covers(Box::new(picker)));
        tokio::task::spawn_blocking(move || shelf.sweep());
        if self.sandbox.is_some() {
            self.spawn_covers(async { CoverMsg::Auto(None) });
            return self.search_covers(term, terms);
        }
        let client = self.client.clone();
        let days = self.cfg.desktop.animated_covers.lookup_days;
        self.spawn_covers(async move {
            let q = covers::apple::Query {
                artists: &subject.artists,
                album: &subject.album,
                title: &subject.title,
            };
            CoverMsg::Auto(covers::lookup(&client, &Store::default(), &q, days, true).await.unwrap_or_else(|e| {
                log::warn!("could not look up the animated cover: {e:#}");
                None
            }))
        });
        self.search_covers(term, terms);
    }

    fn spawn_covers<F>(&self, task: F)
    where
        F: std::future::Future<Output = CoverMsg> + Send + 'static,
    {
        let (tag, tx) = (self.tagger(), self.msg_tx.clone());
        let seq = self.covers_seq;
        tokio::spawn(async move {
            let msg = task.await;
            let _ = tx.send(tag(AppMsg::Covers { seq, msg }));
        });
    }

    fn search_covers(&self, term: String, terms: Vec<String>) {
        if let Some(result) = self.sandbox.as_ref().map(|s| s.offers.clone()) {
            self.spawn_covers(async move {
                tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                CoverMsg::Offers { term, result }
            });
            return;
        }
        let client = self.client.clone();
        self.spawn_covers(async move {
            let result = covers::apple::browse(&client, &Store::default(), &terms).await.map_err(|e| {
                log::warn!("could not search Apple Music for covers: {e:#}");
                "Could not reach Apple Music".to_string()
            });
            CoverMsg::Offers { term, result }
        });
    }

    pub(super) fn covers_tick(&mut self, now: Instant) {
        let Overlay::Covers(p) = &mut self.overlay else { return };
        if p.search_due(now) {
            let (term, terms) = (p.term.clone(), p.terms());
            self.dirty = true;
            self.search_covers(term, terms);
        }
    }

    pub(super) fn covers_key(&mut self, key: KeyEvent) {
        let Overlay::Covers(p) = &mut self.overlay else { return };
        let outcome = covers_ui::handle_key(p, key);
        self.covers_outcome(outcome);
    }

    pub(super) fn covers_paste(&mut self, text: &str) {
        let Overlay::Covers(p) = &mut self.overlay else { return };
        let outcome = covers_ui::paste(p, text);
        self.covers_outcome(outcome);
    }

    pub(super) fn covers_drop(&mut self, path: &Path) -> bool {
        self.covers_drop_in(path.display().to_string())
    }

    fn covers_drop_in(&mut self, location: String) -> bool {
        let Overlay::Covers(p) = &mut self.overlay else { return false };
        let outcome = p.drop_in(location);
        self.covers_outcome(outcome);
        true
    }

    pub fn drop_sources(&mut self, sources: &[String]) {
        let picking = matches!(self.overlay, Overlay::Covers(_));
        for source in sources.iter().take(if picking { 2 } else { 1 }) {
            if source.starts_with("file://") {
                if let Ok(path) = own::local_path(source) {
                    self.drop_file(&path);
                }
            } else if picking {
                self.covers_drop_in(source.clone());
            }
        }
    }

    pub(super) fn covers_select(&mut self, i: usize) {
        let Overlay::Covers(p) = &mut self.overlay else { return };
        let outcome = if p.selected != i { p.commit_edit() } else { Outcome::None };
        p.searching = false;
        p.confirm_remove = None;
        p.selected = i;
        self.covers_outcome(outcome);
    }

    pub(super) fn covers_activates(&self, i: usize) -> bool {
        !matches!(&self.overlay, Overlay::Covers(p) if p.editing.is_some() && p.selected == i)
    }

    pub(super) fn covers_back(&mut self) {
        if let Overlay::Covers(p) = &mut self.overlay {
            p.open_grid();
        }
    }

    pub(super) fn covers_blur(&mut self) {
        let Overlay::Covers(p) = &mut self.overlay else { return };
        p.searching = false;
        p.confirm_remove = None;
        let outcome = p.commit_edit();
        self.covers_outcome(outcome);
    }

    pub fn focus_covers_search(&mut self) -> bool {
        let Overlay::Covers(p) = &mut self.overlay else { return false };
        if p.view == View::Grid && !p.searching {
            covers_ui::handle_key(p, KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
        }
        self.dirty = true;
        true
    }

    pub fn clear_covers_search(&mut self) -> bool {
        let Overlay::Covers(p) = &mut self.overlay else { return false };
        p.search.set("");
        p.searching = true;
        p.confirm_remove = None;
        p.searched();
        self.dirty = true;
        true
    }

    fn covers_outcome(&mut self, outcome: Outcome) {
        self.dirty = true;
        match outcome {
            Outcome::None => {}
            Outcome::Close => self.set_overlay(Overlay::None),
            Outcome::Copy(text) => self.clipboard_out = Some(text),
            Outcome::Choose(tile) => self.choose_cover(tile),
            Outcome::Browse(slot) => self.browse_cover(slot),
            Outcome::Take(slot) => self.take_cover(slot),
            Outcome::Save => self.save_cover(),
            Outcome::Remove(id) => self.spawn_covers(async move {
                let gone = id.clone();
                let result = tokio::task::spawn_blocking(move || Shelf::default().remove(&gone)).await;
                CoverMsg::Removed {
                    id,
                    result: result.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())),
                }
            }),
        }
    }

    fn choose_cover(&mut self, tile: Tile) {
        let Overlay::Covers(p) = &self.overlay else { return };
        let (key, album) = (p.subject.key.clone(), p.subject.album.clone());
        let (choice, text) = match tile {
            Tile::Automatic => (None, format!("Picking the animated cover for “{album}” automatically")),
            Tile::Still => (Some(CoverChoice::Still), format!("Keeping the still cover for “{album}”")),
            Tile::Apple(o) => {
                let text = format!("Using the animated cover of “{}” for this album", o.name);
                (Some(CoverChoice::Apple(o)), text)
            }
            Tile::Own(a) => (Some(CoverChoice::Own { id: a.id }), format!("Using your artwork for “{album}”")),
            Tile::Add => return,
        };
        self.set_cover_choice(&key, choice);
        self.set_overlay(Overlay::None);
        self.notify(text);
    }

    fn browse_cover(&mut self, slot: usize) {
        let title = if slot == 0 { "Choose a square cover" } else { "Choose a tall cover" };
        self.spawn_covers(async move {
            CoverMsg::Picked {
                slot,
                result: chooser::pick_video(title).await,
            }
        });
    }

    fn take_cover(&mut self, slot: usize) {
        let Overlay::Covers(p) = &self.overlay else { return };
        let form = &p.slots[slot];
        let (text, ticket) = (form.text.clone(), form.ticket);
        let cfg = &self.cfg.desktop.animated_covers;
        let height = cfg.square_quality.max(cfg.tall_quality);
        let client = self.client.clone();
        self.spawn_covers(async move {
            CoverMsg::Taken {
                slot,
                ticket,
                result: Shelf::default().take(&client, &text, height).await,
            }
        });
    }

    fn save_cover(&mut self) {
        let Overlay::Covers(p) = &self.overlay else { return };
        let draft = |i: usize| match &p.slots[i].slot {
            Slot::Ready(d) => Some(d.clone()),
            _ => None,
        };
        let (square, tall) = (draft(0), draft(1));
        let subject = p.subject.clone();
        self.spawn_covers(async move {
            let result = Shelf::default().add(&subject.album, subject.artist(), square, tall).await;
            CoverMsg::Saved { key: subject.key, result }
        });
    }

    pub(super) fn on_covers(&mut self, seq: u64, msg: CoverMsg) {
        self.dirty = true;
        let picker = match &mut self.overlay {
            Overlay::Covers(p) if p.seq == seq => Some(p),
            _ => None,
        };
        match msg {
            CoverMsg::Auto(found) => {
                if let Some(p) = picker {
                    p.auto = Some(found);
                }
            }
            CoverMsg::Offers { term, result } => {
                let Some(p) = picker.filter(|p| p.term == term) else { return };
                match result {
                    Ok(offers) => p.set_offers(offers),
                    Err(e) => {
                        p.pending = false;
                        p.error = Some(e);
                    }
                }
            }
            CoverMsg::Picked { slot, result } => {
                let Some(p) = picker.filter(|p| p.view == View::Add) else { return };
                match result {
                    Ok(Some(path)) => {
                        p.editing = None;
                        p.selected = covers_ui::ROWS.iter().position(|r| *r == Row::Browse(slot)).unwrap_or(0);
                        let outcome = p.set_location(slot, path.display().to_string());
                        self.covers_outcome(outcome);
                    }
                    Ok(None) => {}
                    Err(e) => p.error = Some(e),
                }
            }
            CoverMsg::Taken { slot, ticket, result } => {
                if let Some(p) = picker {
                    let outcome = p.taken(slot, ticket, result);
                    self.covers_outcome(outcome);
                }
            }
            CoverMsg::Saved { key, result } => match result {
                Ok(art) => {
                    let open = picker.is_some();
                    self.set_cover_choice(&key, Some(CoverChoice::Own { id: art.id }));
                    if open {
                        self.set_overlay(Overlay::None);
                    }
                    self.notify(format!("Using your artwork for “{}”", art.album));
                }
                Err(e) => {
                    log::warn!("could not save your artwork: {e}");
                    match picker {
                        Some(p) => {
                            p.saving = false;
                            p.error = Some(e);
                        }
                        None => self.notify(e),
                    }
                }
            },
            CoverMsg::Removed { id, result } => {
                if let Err(e) = result {
                    log::warn!("could not remove your artwork: {e}");
                    self.notify(format!("Could not remove the artwork: {e}"));
                    return;
                }
                let uses = |c: &CoverChoice| matches!(c, CoverChoice::Own { id: used } if *used == id);
                if let Some(p) = picker {
                    p.own.retain(|a| a.id != id);
                    p.choice = p.choice.take().filter(|c| !uses(c));
                    p.selected = p.selected.min(p.tiles().len() - 1);
                }
                let before = self.state.covers.len();
                self.state.covers.retain(|_, c| !uses(c));
                if self.state.covers.len() != before {
                    self.state.save();
                }
                self.notify("Removed the artwork");
            }
        }
    }
}
