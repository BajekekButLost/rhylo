use std::sync::Mutex;

use fancy_regex::Regex;

const HIDDEN: &str = "[hidden]";
const SHORTEST_SECRET: usize = 6;

const PATTERNS: [(&str, &str); 4] = [
    (r"\bsl_[a-z]{2,8}_[A-Za-z0-9_\-]+", HIDDEN),
    (r#"(?i)\b((?:set-)?cookie|(?:proxy-)?authorization)(["']?\s*[:=]\s*).+"#, "${1}${2}[hidden]"),
    (r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=\-]{8,}", "${1} [hidden]"),
    (
        r#"(?i)((?:api|access|secret|private)[-_]?key|(?:access|refresh|auth|session|id|clearance)?[-_]?token|client[-_]?secret|secret|password|passwd|signature)(["']?\s*[=:]\s*["']?)[^\s"'&,;})\[\]][^\s"'&,;})\]]*"#,
        "${1}${2}[hidden]",
    ),
];

static SECRETS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn hide(secret: &str) {
    let secret = secret.trim();
    if secret.len() < SHORTEST_SECRET {
        return;
    }
    let mut all = SECRETS.lock().unwrap_or_else(|e| e.into_inner());
    if !all.iter().any(|s| s == secret) {
        all.push(secret.to_string());
    }
}

pub struct Cleaner {
    patterns: Vec<(Regex, &'static str)>,
    homes: Vec<String>,
}

impl Cleaner {
    pub fn new() -> Self {
        Self::with_home(dirs::home_dir().map(|h| h.to_string_lossy().into_owned()))
    }

    fn with_home(home: Option<String>) -> Self {
        let home = home.map(|h| h.trim_end_matches(['/', '\\']).to_string()).filter(|h| h.len() > 2);
        let mut homes = Vec::new();
        if let Some(home) = home {
            if home.contains('\\') {
                homes.push(home.replace('\\', "\\\\"));
                homes.push(home.replace('\\', "/"));
            }
            homes.push(home);
        }
        Self {
            patterns: PATTERNS.iter().filter_map(|(p, with)| Some((Regex::new(p).ok()?, *with))).collect(),
            homes,
        }
    }

    pub fn clean(&self, text: &str) -> String {
        let mut out = printable(text);
        for secret in SECRETS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            if out.contains(secret.as_str()) {
                out = out.replace(secret.as_str(), HIDDEN);
            }
        }
        for (pattern, with) in &self.patterns {
            if let std::borrow::Cow::Owned(changed) = pattern.replace_all(&out, *with) {
                out = changed;
            }
        }
        for home in &self.homes {
            out = tilde(&out, home);
        }
        out
    }
}

fn printable(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' => Some('\n'),
            '\t' | '\r' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

fn tilde(text: &str, home: &str) -> String {
    if !text.contains(home) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(home) {
        let after = &rest[at + home.len()..];
        let whole = !after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
        out.push_str(&rest[..at]);
        out.push_str(if whole { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets() {
        hide("correct-horse-battery");
        let cleaner = Cleaner::with_home(None);
        for (text, want) in [
            ("key correct-horse-battery sent", "key [hidden] sent"),
            ("--set apiKey=correct-horse-battery --style flow", "--set apiKey=[hidden] --style flow"),
            ("using sl_sk_ab12_CD-34 now", "using [hidden] now"),
            ("apiKey = sl_sk_ab12_CD-34", "apiKey = [hidden]"),
            ("--set providers.spicyLyrics.apiKey=abc123def", "--set providers.spicyLyrics.apiKey=[hidden]"),
            ("--set providers.spicy-lyrics.api-key=abc123def --style flow", "--set providers.spicy-lyrics.api-key=[hidden] --style flow"),
            (r#"{"apiKey": "abc123", "minTier": "exact"}"#, r#"{"apiKey": "[hidden]", "minTier": "exact"}"#),
            ("https://x.test/v.m3u8?accessKey=1_22_abc&b=2", "https://x.test/v.m3u8?accessKey=[hidden]&b=2"),
            ("Cookie: a=b; cf_clearance=zzz", "Cookie: [hidden]"),
            ("Authorization: Bearer abc.def.ghi", "Authorization: [hidden]"),
            ("sent bearer abcdefgh12345", "sent bearer [hidden]"),
            ("refresh_token=zzzz next", "refresh_token=[hidden] next"),
        ] {
            assert_eq!(cleaner.clean(text), want);
        }
    }

    #[test]
    fn leaves_ordinary_lines_alone() {
        let cleaner = Cleaner::with_home(None);
        for text in ["playing Secret Garden, Password by Nobody", "word synced from lrclib in 120 ms", "basic sync", "5 tokens left"] {
            assert_eq!(cleaner.clean(text), text);
        }
    }

    #[test]
    fn shortens_the_home_folder() {
        let cleaner = Cleaner::with_home(Some("/home/sam/".into()));
        assert_eq!(cleaner.clean("/home/sam/.config and /home/samuel and /home/sam"), "~/.config and /home/samuel and ~");
        let windows = Cleaner::with_home(Some(r"C:\Users\Sam".into()));
        assert_eq!(windows.clean(r#"C:\Users\Sam\AppData "C:\\Users\\Sam\\x""#), r#"~\AppData "~\\x""#);
    }

    #[test]
    fn drops_terminal_escapes() {
        let cleaner = Cleaner::with_home(None);
        assert_eq!(cleaner.clean("a\x1b[31mb\x07\tc\nd"), "a[31mb c\nd");
    }
}
