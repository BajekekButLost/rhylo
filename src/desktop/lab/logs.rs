use std::collections::VecDeque;

pub const LEVELS: [&str; 5] = ["Error", "Warn", "Info", "Debug", "Trace"];
const KEPT: usize = 5000;

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub seq: u64,
    pub time: String,
    pub level: usize,
    pub target: String,
    pub text: String,
}

impl Line {
    fn matches(&self, level: usize, words: &str) -> bool {
        self.level <= level && (words.is_empty() || self.text.to_lowercase().contains(words) || self.target.to_lowercase().contains(words))
    }
}

pub struct Logs {
    lines: VecDeque<Line>,
    seen: u64,
    shown: Vec<usize>,
    level: usize,
    words: String,
    held: bool,
    up: f32,
    row: f32,
}

impl Default for Logs {
    fn default() -> Self {
        Self {
            lines: VecDeque::new(),
            seen: 0,
            shown: Vec::new(),
            level: LEVELS.len() - 1,
            words: String::new(),
            held: false,
            up: 0.0,
            row: 0.0,
        }
    }
}

impl Logs {
    pub fn pull(&mut self) -> bool {
        if self.held {
            return false;
        }
        let fresh = fetch(self.seen);
        self.add(fresh)
    }

    fn add(&mut self, fresh: Vec<Line>) -> bool {
        let Some(last) = fresh.last().map(|l| l.seq) else { return false };
        self.seen = last;
        for line in fresh {
            for part in line.text.lines() {
                let part = Line { text: part.to_string(), ..line.clone() };
                if self.up > 0.0 && part.matches(self.level, &self.words) {
                    self.up += self.row;
                }
                self.lines.push_back(part);
            }
        }
        while self.lines.len() > KEPT {
            self.lines.pop_front();
        }
        self.sort_out();
        true
    }

    fn sort_out(&mut self) {
        self.shown = (0..self.lines.len()).filter(|i| self.lines[*i].matches(self.level, &self.words)).collect();
    }

    pub fn level(&self) -> usize {
        self.level
    }

    pub fn show(&mut self, level: usize) {
        self.level = level.min(LEVELS.len() - 1);
        self.up = 0.0;
        self.sort_out();
    }

    pub fn filter(&mut self, words: &str) {
        self.words = words.trim().to_lowercase();
        self.up = 0.0;
        self.sort_out();
    }

    pub fn held(&self) -> bool {
        self.held
    }

    pub fn hold(&mut self, on: bool) {
        self.held = on;
    }

    pub fn scroll(&mut self, up: f32) {
        self.up = (self.up + up).max(0.0);
    }

    pub fn window(&mut self, rows: usize, row: f32) -> Vec<&Line> {
        self.row = row;
        let spare = self.shown.len().saturating_sub(rows);
        self.up = self.up.min(spare as f32 * row);
        let end = self.shown.len() - ((self.up / row) as usize).min(spare);
        self.shown[end.saturating_sub(rows)..end].iter().map(|i| &self.lines[*i]).collect()
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for line in self.shown.iter().map(|i| &self.lines[*i]) {
            out.push_str(&format!("{} {:<5} {}: {}\n", line.time, LEVELS[line.level].to_uppercase(), line.target, line.text));
        }
        out
    }
}

fn fetch(seen: u64) -> Vec<Line> {
    let line = |r: crate::logs::Record| Line {
        seq: r.seq,
        time: r.time.rsplit(' ').next().unwrap_or_default().to_string(),
        level: (r.level as usize).saturating_sub(1),
        target: r.target,
        text: r.text,
    };
    crate::logs::since(seen).into_iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(seq: u64, level: usize, target: &str, text: &str) -> Line {
        Line {
            seq,
            time: "12:00:00.000".into(),
            level,
            target: target.into(),
            text: text.into(),
        }
    }

    fn texts(lines: Vec<&Line>) -> Vec<&str> {
        lines.into_iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn filters_by_level_and_words_and_stays_at_the_end() {
        let mut logs = Logs::default();
        assert!(logs.add(vec![line(1, 2, "app", "Started"), line(2, 4, "player", "position 1"), line(3, 0, "player", "lost the bus")]));
        assert_eq!(logs.seen, 3);
        assert_eq!(texts(logs.window(2, 10.0)), ["position 1", "lost the bus"]);
        logs.scroll(10.0);
        assert_eq!(texts(logs.window(2, 10.0)), ["Started", "position 1"]);
        logs.show(2);
        assert_eq!(texts(logs.window(9, 10.0)), ["Started", "lost the bus"]);
        logs.filter("PLAYER");
        assert_eq!(texts(logs.window(9, 10.0)), ["lost the bus"]);
        assert_eq!(logs.text(), "12:00:00.000 ERROR player: lost the bus\n");
        logs.filter("");
        logs.show(4);
        logs.add(vec![line(4, 3, "app", "one\ntwo")]);
        assert_eq!(texts(logs.window(2, 10.0)), ["one", "two"]);
        logs.scroll(10.0);
        assert_eq!(texts(logs.window(2, 10.0)), ["lost the bus", "one"]);
        logs.add(vec![line(5, 2, "app", "three")]);
        assert_eq!(texts(logs.window(2, 10.0)), ["lost the bus", "one"]);
    }
}
