use std::borrow::Cow;
use std::cell::RefCell;
use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::config::Config;

const SPACE: &str = "[\t\n\u{b}\u{c}\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]";
const END: &str = "(?![A-Za-z0-9_])";
const OPEN: &str = r"[(\[（【]";
const CLOSE: &str = r"[)\]）】]";
const PLAIN: &str = r"[^()\[\]（）【】]";
const DASH: &str = "[-–—]";

static FEATURING: LazyLock<Regex> = LazyLock::new(|| {
    let feat = format!("(?i:featuring|feat|ft){END}[.:]?");
    let with_slash = format!("(?i:w)/(?!(?i:o){END})");
    let with = format!("(?i:with){END}(?!{SPACE}+(?:(?i:me|you|him|her|them|it)|[uU][sS]){END})");
    let tail = format!("{PLAIN}*?(?={SPACE}*(?:{OPEN}|{DASH}{SPACE}|$))");
    let bracketed = format!(r"{SPACE}*{OPEN}{SPACE}*(?:{feat}|{with_slash}|{with})(?:{PLAIN}|\([^()]*\)|\[[^\[\]]*\])*{CLOSE}?");
    let dashed = format!("{SPACE}*{DASH}{SPACE}*(?:{feat}|{with_slash}){tail}");
    let inline = format!("{SPACE}+(?:(?i:featuring){END}|(?i:feat|ft)[.:]|{with_slash}){tail}");
    Regex::new(&format!("{bracketed}|{dashed}|{inline}")).expect("featuring pattern compiles")
});

thread_local! {
    static LAST: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
}

fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

pub fn clean(title: &str) -> String {
    let Ok(stripped) = FEATURING.try_replacen(title, 0, "") else { return title.to_string() };
    let trimmed = stripped.trim_matches(js_space);
    if trimmed.is_empty() { title.to_string() } else { trimmed.to_string() }
}

pub fn shown<'a>(title: &'a str, cfg: &Config) -> Cow<'a, str> {
    if !cfg.appearance.clean_titles {
        return Cow::Borrowed(title);
    }
    LAST.with_borrow_mut(|(input, output)| {
        if input != title {
            *output = clean(title);
            title.clone_into(input);
        }
        Cow::Owned(output.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_bracketed_featuring() {
        assert_eq!(clean("Song (feat. X)"), "Song");
        assert_eq!(clean("Song [ft. X & Y]"), "Song");
        assert_eq!(clean("Song (with X)"), "Song");
        assert_eq!(clean("Song (w/ X)"), "Song");
        assert_eq!(clean("Song (FEATURING X)"), "Song");
        assert_eq!(clean("Song（feat. X）"), "Song");
        assert_eq!(clean("Song 【feat. X】"), "Song");
        assert_eq!(clean("Song (feat. X (Y))"), "Song");
        assert_eq!(clean("Song (feat. X) [Live]"), "Song [Live]");
        assert_eq!(clean("Song (feat. X"), "Song");
    }

    #[test]
    fn keeps_with_pronouns_and_without() {
        assert_eq!(clean("Song (with you)"), "Song (with you)");
        assert_eq!(clean("Song (With Me)"), "Song (With Me)");
        assert_eq!(clean("Song (with us)"), "Song (with us)");
        assert_eq!(clean("Song (w/o X)"), "Song (w/o X)");
        assert_eq!(clean("Song (with youth)"), "Song");
    }

    #[test]
    fn strips_dashed_and_inline_featuring() {
        assert_eq!(clean("Song - feat. X"), "Song");
        assert_eq!(clean("Song — ft. X - Live"), "Song - Live");
        assert_eq!(clean("Song feat. X"), "Song");
        assert_eq!(clean("Song featuring X"), "Song");
        assert_eq!(clean("Song ft: X (Remix)"), "Song (Remix)");
        assert_eq!(clean("Song w/ X"), "Song");
    }

    #[test]
    fn leaves_other_titles_alone() {
        assert_eq!(clean("Song"), "Song");
        assert_eq!(clean("Song (Remix)"), "Song (Remix)");
        assert_eq!(clean("Song - Remastered 2011"), "Song - Remastered 2011");
        assert_eq!(clean("Feather (Live)"), "Feather (Live)");
        assert_eq!(clean("Song (Featherweight)"), "Song (Featherweight)");
        assert_eq!(clean("Song feat X"), "Song feat X");
        assert_eq!(clean("Fifty-Fifty"), "Fifty-Fifty");
    }

    #[test]
    fn keeps_the_original_when_nothing_is_left() {
        assert_eq!(clean("(feat. X)"), "(feat. X)");
        assert_eq!(clean("  "), "  ");
    }

    #[test]
    fn matches_javascript_semantics() {
        assert_eq!(clean("Song (featé X)"), "Song");
        assert_eq!(clean("Song (with uſ)"), "Song");
        assert_eq!(clean("\u{feff}Song\u{feff}"), "Song");
        assert_eq!(clean("Song\u{85}"), "Song\u{85}");
    }

    #[test]
    fn follows_the_setting() {
        let mut cfg = Config::default();
        assert_eq!(shown("Song (feat. X)", &cfg), "Song");
        assert_eq!(shown("Other (with Y)", &cfg), "Other");
        cfg.appearance.clean_titles = false;
        assert_eq!(shown("Song (feat. X)", &cfg), "Song (feat. X)");
    }
}
