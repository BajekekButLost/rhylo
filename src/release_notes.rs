#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Bold,
    Code,
    Ref,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading(String),
    Item { depth: usize, spans: Vec<Span> },
    Text(Vec<Span>),
}

pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

pub fn parse(markdown: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut item: Option<(usize, Vec<String>)> = None;
    let mut fence = false;
    let mut comment = false;
    let flush = |out: &mut Vec<Block>, para: &mut Vec<String>, item: &mut Option<(usize, Vec<String>)>| {
        if let Some((depth, lines)) = item.take() {
            let spans = inline(&lines.join(" "));
            if !spans.is_empty() {
                out.push(Block::Item { depth, spans });
            }
        }
        if !para.is_empty() {
            let spans = inline(&para.join(" "));
            para.clear();
            if !spans.is_empty() {
                out.push(Block::Text(spans));
            }
        }
    };
    for raw in markdown.lines() {
        let line = raw.trim_end_matches('\r').trim_end();
        let trimmed = line.trim_start();
        if comment {
            if trimmed.contains("-->") {
                comment = false;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut out, &mut para, &mut item);
            fence = !fence;
            continue;
        }
        if fence {
            if !trimmed.is_empty() {
                out.push(Block::Text(vec![Span { text: trimmed.to_string(), style: Style::Code }]));
            }
            continue;
        }
        if trimmed.starts_with("<!--") {
            if !trimmed.contains("-->") {
                comment = true;
            }
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut out, &mut para, &mut item);
            continue;
        }
        if is_rule(trimmed) || is_changelog(trimmed) {
            flush(&mut out, &mut para, &mut item);
            continue;
        }
        if let Some(title) = heading(trimmed) {
            flush(&mut out, &mut para, &mut item);
            if !title.is_empty() {
                out.push(Block::Heading(title));
            }
            continue;
        }
        let indent = line.len() - trimmed.len();
        if let Some(rest) = bullet(trimmed) {
            flush(&mut out, &mut para, &mut item);
            item = Some(((indent / 2).min(3), vec![rest.to_string()]));
            continue;
        }
        let text = trimmed.trim_start_matches('>').trim_start();
        match &mut item {
            Some((_, lines)) => lines.push(text.to_string()),
            None => para.push(text.to_string()),
        }
    }
    flush(&mut out, &mut para, &mut item);
    let mut kept: Vec<Block> = Vec::with_capacity(out.len());
    for b in out {
        if matches!(b, Block::Heading(_)) && matches!(kept.last(), Some(Block::Heading(_))) {
            kept.pop();
        }
        kept.push(b);
    }
    if matches!(kept.last(), Some(Block::Heading(_))) {
        kept.pop();
    }
    kept
}

fn is_rule(line: &str) -> bool {
    let c: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    c.len() >= 3 && (c.chars().all(|c| c == '-') || c.chars().all(|c| c == '*') || c.chars().all(|c| c == '_'))
}

fn is_changelog(line: &str) -> bool {
    let bare: String = line.chars().filter(|c| !matches!(c, '*' | '_' | '#')).collect();
    bare.trim_start().to_ascii_lowercase().starts_with("full changelog")
}

fn heading(line: &str) -> Option<String> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) {
        let rest = &line[hashes..];
        if rest.is_empty() || rest.starts_with(' ') {
            return Some(plain(&inline(rest.trim().trim_end_matches('#').trim())));
        }
    }
    let inner = line.strip_prefix("**").and_then(|l| l.strip_suffix("**")).or_else(|| line.strip_prefix("__").and_then(|l| l.strip_suffix("__")))?;
    if inner.contains("**") || inner.contains("__") {
        return None;
    }
    let title = plain(&inline(inner.trim().trim_end_matches(':')));
    (!title.is_empty()).then_some(title)
}

fn bullet(line: &str) -> Option<&str> {
    for m in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(m) {
            return Some(rest.trim_start());
        }
    }
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 4 {
        let rest = &line[digits..];
        for m in [". ", ") "] {
            if let Some(rest) = rest.strip_prefix(m) {
                return Some(rest.trim_start());
            }
        }
    }
    None
}

fn tidy(text: &str) -> String {
    let mut s = text.to_string();
    let mut from = 0;
    while let Some(at) = s[from..].find("https://github.com/").map(|i| i + from) {
        let end = s[at..].find(|c: char| c.is_whitespace() || c == ')' || c == ']').map(|i| i + at).unwrap_or(s.len());
        let url = &s[at..end];
        let parts: Vec<&str> = url.trim_end_matches(['/', '.', ',']).split('/').collect();
        let number = match parts.as_slice() {
            [_, _, _, _, _, "pull" | "issues", n] if n.chars().all(|c| c.is_ascii_digit()) => Some(n.to_string()),
            _ => None,
        };
        match number {
            Some(n) => {
                let short = format!("#{n}");
                s.replace_range(at..end, &short);
                from = at + short.len();
            }
            None => from = end,
        }
    }
    while let Some(at) = s.find(" by @") {
        let rest = &s[at + 5..];
        let name = rest.find(' ').unwrap_or(rest.len());
        let tail = &rest[name..];
        match tail.strip_prefix(" in #") {
            Some(n) if n.starts_with(|c: char| c.is_ascii_digit()) => {
                let digits = n.chars().take_while(|c| c.is_ascii_digit()).count();
                let refs = format!(" (#{})", &n[..digits]);
                let after = n[digits..].to_string();
                s = format!("{}{refs}{after}", &s[..at]);
            }
            _ => break,
        }
    }
    s
}

pub fn inline(text: &str) -> Vec<Span> {
    let text = tidy(text);
    let mut spans: Vec<Span> = Vec::new();
    walk(&text, Style::Plain, &mut spans);
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for sp in spans {
        let text = collapse(&sp.text);
        if text.is_empty() {
            continue;
        }
        match merged.last_mut() {
            Some(last) if last.style == sp.style => {
                if last.text.ends_with(' ') && text.starts_with(' ') {
                    last.text.push_str(text.trim_start());
                } else {
                    last.text.push_str(&text);
                }
            }
            _ => merged.push(Span { text, style: sp.style }),
        }
    }
    if let Some(first) = merged.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = merged.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    merged.retain(|s| !s.text.is_empty());
    merged
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

fn push(spans: &mut Vec<Span>, text: &str, style: Style) {
    if !text.is_empty() {
        spans.push(Span { text: text.to_string(), style });
    }
}

fn walk(text: &str, style: Style, spans: &mut Vec<Span>) {
    let mut plain = String::new();
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < text.len() {
        let rest = &text[i..];
        let prev = text[..i].chars().next_back();
        let word_start = prev.is_none_or(|c| !c.is_alphanumeric());
        if rest.starts_with('`')
            && let Some(end) = rest[1..].find('`')
        {
            push(spans, &std::mem::take(&mut plain), style);
            push(spans, &rest[1..1 + end], Style::Code);
            i += end + 2;
            continue;
        }
        if (rest.starts_with("**") || rest.starts_with("__") && word_start)
            && let Some(end) = rest[2..].find(&rest[..2])
            && end > 0
        {
            push(spans, &std::mem::take(&mut plain), style);
            walk(&rest[2..2 + end], Style::Bold, spans);
            i += end + 4;
            continue;
        }
        if rest.starts_with("![")
            && let Some((_, used)) = link(&rest[1..])
        {
            i += used + 1;
            continue;
        }
        if rest.starts_with('[')
            && let Some((label, used)) = link(rest)
        {
            push(spans, &std::mem::take(&mut plain), style);
            walk(label, style, spans);
            i += used;
            continue;
        }
        if (rest.starts_with('*') || rest.starts_with('_') && word_start)
            && rest[1..].starts_with(|c: char| !c.is_whitespace())
            && let Some(end) = rest[1..].find(&rest[..1])
            && end > 0
            && (rest.starts_with('*') || rest[1 + end + 1..].chars().next().is_none_or(|c| !c.is_alphanumeric()))
        {
            push(spans, &std::mem::take(&mut plain), style);
            walk(&rest[1..1 + end], style, spans);
            i += end + 2;
            continue;
        }
        if rest.starts_with('<')
            && let Some(end) = rest.find('>')
            && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
        {
            i += end + 1;
            continue;
        }
        if rest.starts_with("(#")
            && let Some(end) = rest.find(')')
            && rest[1..end].split(',').all(|r| is_ref(r.trim()))
        {
            push(spans, plain.trim_end(), style);
            plain.clear();
            let refs: Vec<&str> = rest[1..end].split(',').map(str::trim).collect();
            spans.push(Span { text: " ".into(), style });
            push(spans, &refs.join(" "), Style::Ref);
            i += end + 1;
            continue;
        }
        if rest.starts_with('#') && word_start {
            let digits = rest[1..].chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && rest[1 + digits..].chars().next().is_none_or(|c| !c.is_alphanumeric()) {
                push(spans, &std::mem::take(&mut plain), style);
                push(spans, &rest[..1 + digits], Style::Ref);
                i += 1 + digits;
                continue;
            }
        }
        if rest.starts_with('\\') && rest.len() > 1 && bytes[i + 1].is_ascii_punctuation() {
            plain.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        plain.push(c);
        i += c.len_utf8();
    }
    push(spans, &plain, style);
}

fn is_ref(r: &str) -> bool {
    r.strip_prefix('#').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn link(text: &str) -> Option<(&str, usize)> {
    let close = text.find("](")?;
    let label = &text[1..close];
    if label.contains('[') {
        return None;
    }
    let end = text[close + 2..].find(')')?;
    Some((label, close + 2 + end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(text: &str, style: Style) -> Span {
        Span { text: text.into(), style }
    }

    #[test]
    fn parses_generated_notes() {
        let md = "## Features\n- Smooth lyric reflow when the docked settings close (#24)\n- **Bold** move with `code` and [a link](https://example.com)\n\n## Fixes\n* Fixed it by @someone in https://github.com/BajekekButLost/rhylo/pull/31\n\n**Full Changelog**: https://github.com/BajekekButLost/rhylo/compare/v0.2.0...v0.2.1\n";
        let blocks = parse(md);
        assert_eq!(blocks, vec![
            Block::Heading("Features".into()),
            Block::Item { depth: 0, spans: vec![sp("Smooth lyric reflow when the docked settings close ", Style::Plain), sp("#24", Style::Ref)] },
            Block::Item {
                depth: 0,
                spans: vec![sp("Bold", Style::Bold), sp(" move with ", Style::Plain), sp("code", Style::Code), sp(" and a link", Style::Plain)],
            },
            Block::Heading("Fixes".into()),
            Block::Item { depth: 0, spans: vec![sp("Fixed it ", Style::Plain), sp("#31", Style::Ref)] },
        ]);
    }

    #[test]
    fn handles_paragraphs_nesting_and_noise() {
        let md = "Rhylo 1.0 is\nhere.\n\n<!-- hidden\nstuff -->\n# Big *news*\n---\n1. first\n   continued line\n  - nested snake_case_name\n## Empty\n### Notes:\n**Highlights:**\n> quoted (#3, #4)\n```\nlet x = 1;\n```";
        let blocks = parse(md);
        assert_eq!(blocks, vec![
            Block::Text(vec![sp("Rhylo 1.0 is here.", Style::Plain)]),
            Block::Heading("Big news".into()),
            Block::Item { depth: 0, spans: vec![sp("first continued line", Style::Plain)] },
            Block::Item { depth: 1, spans: vec![sp("nested snake_case_name", Style::Plain)] },
            Block::Heading("Highlights".into()),
            Block::Text(vec![sp("quoted ", Style::Plain), sp("#3 #4", Style::Ref)]),
            Block::Text(vec![sp("let x = 1;", Style::Code)]),
        ]);
    }

    #[test]
    fn keeps_odd_text_intact() {
        assert_eq!(inline("2 * 3 * 4 and a_b_c"), vec![sp("2 * 3 * 4 and a_b_c", Style::Plain)]);
        assert_eq!(inline("issue#12 stays, #12 is a ref"), vec![sp("issue#12 stays, ", Style::Plain), sp("#12", Style::Ref), sp(" is a ref", Style::Plain)]);
        assert_eq!(inline("unclosed `tick and **bold"), vec![sp("unclosed `tick and **bold", Style::Plain)]);
        assert_eq!(inline("see https://example.com/x"), vec![sp("see https://example.com/x", Style::Plain)]);
        assert!(parse("").is_empty());
        assert!(parse("## Only a heading").is_empty());
    }
}
