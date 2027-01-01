use ratatui::style::{Color, Modifier, Style};

use crate::anim::Rgb;
use crate::config::Background;
use crate::theme::Theme;

const TRUECOLOR_TERMS: [&str; 6] = ["kitty", "ghostty", "alacritty", "foot", "wezterm", "direct"];
const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

const GOOD: Rgb = Rgb { r: 0.42, g: 0.93, b: 0.55 };
const WARN: Rgb = Rgb { r: 1.0, g: 0.82, b: 0.3 };
const BAD: Rgb = Rgb { r: 1.0, g: 0.4, b: 0.4 };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Mono,
    Basic,
    Indexed,
    Full,
}

impl Depth {
    pub fn detect() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
        Self::of(&var("NO_COLOR"), &var("COLORTERM"), &var("TERM"))
    }

    fn of(no_color: &str, colorterm: &str, term: &str) -> Self {
        if !no_color.is_empty() {
            Depth::Mono
        } else if matches!(colorterm, "truecolor" | "24bit") || TRUECOLOR_TERMS.iter().any(|t| term.contains(t)) {
            Depth::Full
        } else if term.contains("256") {
            Depth::Indexed
        } else {
            Depth::Basic
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Good,
    Warn,
    Bad,
}

pub struct Look {
    theme: Theme,
    depth: Depth,
}

fn indexed(c: Rgb) -> u8 {
    let want = c.to_u8();
    let distance = |have: [u8; 3]| -> i32 { want.iter().zip(have).map(|(a, b)| (*a as i32 - b as i32).pow(2)).sum() };
    let nearest = want.map(|v| (0..6).min_by_key(|i| (CUBE[*i] as i32 - v as i32).abs()).unwrap_or(0));
    let cube = nearest.map(|i| CUBE[i]);
    let average = want.iter().map(|v| *v as i32).sum::<i32>() / 3;
    let step = ((average - 8 + 5) / 10).clamp(0, 23) as u8;
    if distance([8 + step * 10; 3]) < distance(cube) {
        232 + step
    } else {
        (16 + 36 * nearest[0] + 6 * nearest[1] + nearest[2]) as u8
    }
}

impl Look {
    pub fn new(theme: Theme, depth: Depth) -> Self {
        Self { theme, depth }
    }

    fn shade(&self, c: Rgb) -> Option<Color> {
        match self.depth {
            Depth::Full => Some(c.to_color()),
            Depth::Indexed => Some(Color::Indexed(indexed(c))),
            Depth::Basic | Depth::Mono => None,
        }
    }

    fn named(&self, c: Color) -> Style {
        if self.depth == Depth::Basic { Style::default().fg(c) } else { Style::default() }
    }

    pub fn ink(&self, alpha: f32) -> Style {
        match self.shade(self.theme.base.mix(self.theme.text, alpha)) {
            Some(c) => Style::default().fg(c),
            None if alpha < 0.5 => Style::default().add_modifier(Modifier::DIM),
            None => Style::default(),
        }
    }

    pub fn accent(&self) -> Style {
        self.shade(self.theme.accent).map_or_else(|| self.named(Color::Cyan), |c| Style::default().fg(c))
    }

    pub fn mood(&self, mood: Mood) -> Style {
        let (c, name) = match mood {
            Mood::Good => (GOOD, Color::Green),
            Mood::Warn => (WARN, Color::Yellow),
            Mood::Bad => (BAD, Color::Red),
        };
        let light = self.theme.base.luminance() > 0.5;
        let c = if light { c.mix(Rgb::BLACK, 0.45) } else { c };
        self.shade(c).map_or_else(|| self.named(name), |c| Style::default().fg(c))
    }

    pub fn row(&self, y: u16, height: u16) -> Option<Color> {
        if self.theme.paint == Background::None {
            return None;
        }
        self.shade(self.theme.bg_at(y, height))
    }

    pub fn backdrop(&self) -> Option<Rgb> {
        self.theme.backdrop().filter(|_| self.depth == Depth::Full)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_says_how_many_colours_it_has() {
        assert_eq!(Depth::of("", "truecolor", "xterm-256color"), Depth::Full);
        assert_eq!(Depth::of("", "", "xterm-kitty"), Depth::Full);
        assert_eq!(Depth::of("", "", "screen-256color"), Depth::Indexed);
        assert_eq!(Depth::of("", "", "linux"), Depth::Basic);
        assert_eq!(Depth::of("1", "truecolor", "xterm-kitty"), Depth::Mono);
    }

    #[test]
    fn colours_land_on_the_nearest_palette_entry() {
        assert_eq!(indexed(Rgb::BLACK), 16);
        assert_eq!(indexed(Rgb::WHITE), 231);
        assert_eq!(indexed(Rgb::new(1.0, 0.0, 0.0)), 196);
        assert_eq!(indexed(Rgb::new(0.5, 0.5, 0.5)), 244);
    }

    #[test]
    fn few_colours_never_paint_a_background() {
        let theme = Theme { paint: Background::Solid, ..Theme::plain(None) };
        assert!(Look::new(theme, Depth::Full).row(0, 10).is_some());
        assert_eq!(Look::new(theme, Depth::Basic).row(0, 10), None);
        assert_eq!(Look::new(theme, Depth::Mono).accent(), Style::default());
    }
}
