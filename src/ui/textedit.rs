use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextEdit {
    text: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Changed,
    Moved,
    Copy(String),
    Ignored,
}

impl TextEdit {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self { text, cursor: end, anchor: end }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn with_caret(&self, caret: &str) -> String {
        format!("{}{caret}{}", &self.text[..self.cursor], &self.text[self.cursor..])
    }

    pub fn into_text(self) -> String {
        self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        (self.cursor != self.anchor).then(|| (self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
    }

    pub fn selected(&self) -> Option<&str> {
        self.selection().map(|(a, b)| &self.text[a..b])
    }

    pub fn set(&mut self, text: impl Into<String>) {
        *self = Self::new(text);
    }

    pub fn clear(&mut self) {
        self.set(String::new());
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    pub fn place(&mut self, at: usize, extend: bool) {
        self.cursor = self.snap(at);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    pub fn select_word_at(&mut self, at: usize) {
        let at = self.snap(at);
        let kind = |c: char| if c.is_alphanumeric() || c == '_' { 1 } else if c.is_whitespace() { 0 } else { 2 };
        let here = self.text[at..].chars().next().or_else(|| self.text[..at].chars().next_back());
        let Some(k) = here.map(kind) else { return };
        let mut start = at;
        for (i, c) in self.text[..at].char_indices().rev() {
            if kind(c) != k {
                break;
            }
            start = i;
        }
        let mut end = at;
        for (i, c) in self.text[at..].char_indices() {
            if kind(c) != k {
                break;
            }
            end = at + i + c.len_utf8();
        }
        self.anchor = start;
        self.cursor = end;
    }

    pub fn insert(&mut self, s: &str) {
        self.delete_selection();
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
        self.anchor = self.cursor;
    }

    pub fn paste(&mut self, s: &str) {
        let clean: String = s.trim_matches(['\n', '\r']).chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
        self.insert(&clean);
    }

    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else { return false };
        self.text.replace_range(a..b, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn snap(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    fn prev(&self, from: usize) -> usize {
        self.text[..from].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self, from: usize) -> usize {
        self.text[from..].chars().next().map_or(from, |c| from + c.len_utf8())
    }

    fn word_left(&self, from: usize) -> usize {
        let mut i = from;
        while i > 0 && self.text[..i].chars().next_back().is_some_and(|c| !c.is_alphanumeric()) {
            i = self.prev(i);
        }
        while i > 0 && self.text[..i].chars().next_back().is_some_and(char::is_alphanumeric) {
            i = self.prev(i);
        }
        i
    }

    fn word_right(&self, from: usize) -> usize {
        let mut i = from;
        let n = self.text.len();
        while i < n && self.text[i..].chars().next().is_some_and(|c| !c.is_alphanumeric()) {
            i = self.next(i);
        }
        while i < n && self.text[i..].chars().next().is_some_and(char::is_alphanumeric) {
            i = self.next(i);
        }
        i
    }

    fn go(&mut self, to: usize, extend: bool) -> Edit {
        if !extend {
            if let Some((a, b)) = self.selection() {
                let to = if to < self.cursor { a } else if to > self.cursor { b } else { to };
                self.cursor = to;
                self.anchor = to;
                return Edit::Moved;
            }
        }
        self.place(to, extend);
        Edit::Moved
    }

    pub fn key(&mut self, key: KeyEvent) -> Edit {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let c = self.cursor;
        match key.code {
            KeyCode::Left if ctrl => self.go(self.word_left(c), shift),
            KeyCode::Right if ctrl => self.go(self.word_right(c), shift),
            KeyCode::Left => self.go(self.prev(c), shift),
            KeyCode::Right => self.go(self.next(c), shift),
            KeyCode::Home => self.go(0, shift),
            KeyCode::End => self.go(self.text.len(), shift),
            KeyCode::Char('a') | KeyCode::Char('A') if ctrl => {
                self.select_all();
                Edit::Moved
            }
            KeyCode::Char('c') | KeyCode::Char('C') if ctrl => self.selected().map_or(Edit::Ignored, |s| Edit::Copy(s.to_string())),
            KeyCode::Char('x') | KeyCode::Char('X') if ctrl => match self.selected().map(str::to_string) {
                Some(s) => {
                    self.delete_selection();
                    Edit::Copy(s)
                }
                None => Edit::Ignored,
            },
            KeyCode::Char('u') if ctrl => {
                self.text.replace_range(..c, "");
                self.place(0, false);
                Edit::Changed
            }
            KeyCode::Char('w') if ctrl => {
                if !self.delete_selection() {
                    let from = self.word_left(c);
                    self.text.replace_range(from..c, "");
                    self.place(from, false);
                }
                Edit::Changed
            }
            KeyCode::Backspace => {
                if !self.delete_selection() && c > 0 {
                    let from = if ctrl { self.word_left(c) } else { self.prev(c) };
                    self.text.replace_range(from..c, "");
                    self.place(from, false);
                }
                Edit::Changed
            }
            KeyCode::Delete => {
                if !self.delete_selection() && c < self.text.len() {
                    let to = if ctrl { self.word_right(c) } else { self.next(c) };
                    self.text.replace_range(c..to, "");
                }
                Edit::Changed
            }
            KeyCode::Char(ch) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                let mut buf = [0u8; 4];
                self.insert(ch.encode_utf8(&mut buf));
                Edit::Changed
            }
            _ => Edit::Ignored,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, m)
    }

    #[test]
    fn edits_in_the_middle_and_selects() {
        let mut e = TextEdit::new("hello world");
        e.key(k(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(e.cursor(), 6);
        e.key(k(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT));
        assert_eq!(e.selected(), Some("world"));
        assert_eq!(e.key(k(KeyCode::Char('c'), KeyModifiers::CONTROL)), Edit::Copy("world".into()));
        e.key(k(KeyCode::Char('X'), KeyModifiers::NONE));
        assert_eq!(e.text(), "hello X");
        e.key(k(KeyCode::Char('a'), KeyModifiers::CONTROL));
        e.key(k(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(e.text(), "");
    }

    #[test]
    fn handles_multibyte_text() {
        let mut e = TextEdit::new("héllo");
        e.key(k(KeyCode::Home, KeyModifiers::NONE));
        e.key(k(KeyCode::Right, KeyModifiers::NONE));
        e.key(k(KeyCode::Right, KeyModifiers::SHIFT));
        assert_eq!(e.selected(), Some("é"));
        e.key(k(KeyCode::Delete, KeyModifiers::NONE));
        assert_eq!(e.text(), "hllo");
        e.select_word_at(2);
        assert_eq!(e.selected(), Some("hllo"));
    }
}
