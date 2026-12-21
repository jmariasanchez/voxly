use std::collections::HashMap;

/// Remove common web and PDF artifacts before speech preparation.
pub fn clean(text: &str) -> String {
    let mut lines: Vec<Line> = Vec::new();
    let paged = text.contains('\x0c');
    let mut edges = HashMap::new();
    let mut fence = None;
    let mut start = true;
    let mut previous: Option<usize> = None;
    let mut gap = true;
    let mut last_number: Option<(usize, usize, Option<usize>)> = None;
    for part in text.split_inclusive(['\n', '\x0c']) {
        let page = part.ends_with('\x0c');
        let raw = part.trim_end_matches(['\r', '\n', '\x0c']);
        let s = raw.trim();
        let marker = ["```", "~~~"].into_iter().find(|m| s.starts_with(m));
        let code = fence.is_some()
            || marker.is_some()
            || raw.starts_with(['\t'])
            || raw.starts_with("    ");
        if fence.is_none() || fence == marker {
            fence = if fence.is_some() { None } else { marker };
        }
        let number = if code { None } else { page_number(s) };
        let i = lines.len();
        if gap && !page && !code && s.is_empty() {
            continue;
        }
        if s.is_empty()
            && let Some(j) = previous
            && looks_like_title(lines[j].raw)
        {
            lines[j].edge = true;
        }
        if let Some((n, explicit)) = number {
            // Bare numbers need evidence of pagination, not just a line break.
            let mut hide = explicit || page || (start && paged);
            if let Some((p, j, before)) = last_number
                && n == p + 1
                && previous != before
            {
                lines[j].hide = true;
                if let Some(k) = before {
                    lines[k].edge = true;
                }
                hide = true;
            }
            lines.push(Line {
                raw,
                code,
                hide,
                edge: false,
                page,
            });
            if hide && let Some(j) = previous {
                lines[j].edge = true;
            }
            start = true;
            last_number = Some((n, i, previous));
        } else {
            let edge = !code && (start || (gap && looks_like_title(s)));
            lines.push(Line {
                raw,
                code,
                hide: false,
                edge,
                page,
            });
            if !s.is_empty() {
                previous = Some(i);
                start = false;
            }
        }
        gap = s.is_empty() || page;
        if page {
            if let Some((_, j, before)) = last_number
                && before == previous
            {
                lines[j].hide = true;
            }
            if let Some(j) = previous.take() {
                lines[j].edge = true;
            }
            start = true;
        }
    }
    if let Some(j) = previous
        && (paged || looks_like_title(lines[j].raw.trim()))
    {
        lines[j].edge = true;
    }
    for (i, l) in lines.iter().enumerate() {
        if !paged && last_number.is_none() {
            let isolated = (i == 0 || lines[i - 1].raw.trim().is_empty())
                && lines
                    .get(i + 1)
                    .is_none_or(|next| next.raw.trim().is_empty());
            if isolated || !looks_like_title(l.raw) {
                continue;
            }
        }
        let s = l.raw.trim();
        if l.edge
            && !l.code
            && (3..=96).contains(&s.len())
            && !s.ends_with(['.', '?', '!'])
            && s.contains(char::is_alphabetic)
        {
            *edges.entry(s).or_insert(0usize) += 1;
        }
    }
    let mut result = String::with_capacity(text.len());
    let mut blank = false;
    for l in &lines {
        let s = l.raw.trim();
        if !l.code && s.is_empty() {
            blank = true;
            continue;
        }
        if !l.code && (l.hide || (l.edge && edges.get(s).is_some_and(|&n| n > 1)) || boilerplate(s))
        {
            blank |= l.page || l.hide;
            continue;
        }
        let checkpoint = result.len();
        if checkpoint != 0 {
            result.push('\n');
            if blank {
                result.push('\n');
            }
        }
        let offset = result.len();
        if l.code {
            result.push_str(l.raw);
        } else {
            inline(s, &mut result);
        }
        if !l.code && result[offset..].trim().is_empty() {
            result.truncate(checkpoint);
            blank |= l.page;
        } else {
            blank = l.page;
        }
    }
    result
}

struct Line<'a> {
    raw: &'a str,
    code: bool,
    hide: bool,
    edge: bool,
    page: bool,
}

fn looks_like_title(s: &str) -> bool {
    s.len() <= 80
        && s.contains(' ')
        && s.split_whitespace()
            .all(|w| w.starts_with(char::is_uppercase) || matches!(w, "of" | "and" | "the" | "|"))
}

fn page_number(s: &str) -> Option<(usize, bool)> {
    if s.len() > 32 || s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with(['-', '–']) != lower.ends_with(['-', '–']) {
        return None;
    }
    let body = lower.trim_matches(['-', ' ', '–']);
    let digits = body.strip_prefix("page ").unwrap_or(body);
    if digits == lower && !digits.contains('/') && !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let first = digits
        .split_once(" of ")
        .or_else(|| digits.split_once('/'))
        .map_or(Some(digits), |(a, b)| {
            b.trim().parse::<u16>().ok().map(|_| a.trim())
        })?;
    let n = first.parse::<u16>().ok()?;
    (n > 0 && n < 10000 && first.starts_with(|c: char| c.is_ascii_digit()))
        .then_some((n as usize, first != lower))
}

fn boilerplate(s: &str) -> bool {
    if s.len() > 512 {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    let s = lower.trim_end_matches('.');
    matches!(
        s,
        "skip to content"
            | "skip to main content"
            | "back to top"
            | "main navigation"
            | "menu"
            | "sign in"
            | "log in"
            | "subscribe"
            | "accept all"
            | "reject all"
            | "accept cookies"
            | "accept all cookies"
            | "reject all cookies"
            | "manage cookies"
            | "cookie settings"
            | "cookie preferences"
            | "manage preferences"
            | "privacy policy"
            | "terms of use"
    ) || [
        "we use cookies to ",
        "this website uses cookies",
        "this site uses cookies",
        "by continuing to use this site, you agree",
    ]
    .iter()
    .any(|p| s.starts_with(p))
        || (s.starts_with("home ")
            && (s.contains(['|', '›', '»', '•']) || s.starts_with("home > ")))
}

fn url(s: &str) -> bool {
    ["https://", "http://", "www."].iter().any(|prefix| {
        s.get(..prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
            && s.len() > prefix.len()
    })
}

fn citation(s: &str) -> bool {
    s.split([',', ';', '-', '–']).all(|n| {
        let n = n.trim();
        (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
    })
}

fn link_end(target: &str) -> Option<usize> {
    let mut depth = 0;
    target.bytes().take(2048).position(|b| match b {
        b')' if depth == 0 => true,
        b')' => {
            depth -= 1;
            false
        }
        b'(' => {
            depth += 1;
            false
        }
        _ => false,
    })
}

// Bound lookahead even on malformed or deeply nested markup.
fn inline(mut s: &str, out: &mut String) {
    let base = out.len();
    let mut literal = false;
    while let Some(c) = s.chars().next() {
        if c == '`' {
            literal = !literal;
        }
        let rest = &s[c.len_utf8()..];
        let mut skip = 0;
        if !literal
            && c == '['
            && let Some(end) = rest.as_bytes().iter().take(256).position(|&b| b == b']')
        {
            let label = &rest[..end];
            let tail = &rest[end + 1..];
            if !label.contains('[')
                && let Some(target) = tail.strip_prefix('(')
                && let Some(close) = link_end(target)
            {
                out.push_str(label);
                s = &target[close + 1..];
                continue;
            }
            if !tail.starts_with(['(', ':'])
                && label != "0"
                && citation(label)
                && !out[base..].ends_with(['=', '_'])
            {
                skip = end + 2;
            }
        }
        if !literal
            && skip == 0
            && matches!(c, 'h' | 'H' | 'w' | 'W' | '<' | '(')
            && (out.len() == base || !out.ends_with(char::is_alphanumeric))
        {
            let wrapped = matches!(c, '<' | '(');
            let address = if wrapped { rest } else { s };
            if url(address) {
                let token = address
                    .split(|ch: char| ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '`'))
                    .next()
                    .unwrap();
                let bare = token.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']);
                skip = bare.len() + usize::from(wrapped);
                if wrapped && s[skip..].starts_with(if c == '<' { '>' } else { ')' }) {
                    skip += 1;
                }
                if out.len() == base
                    && s[skip..]
                        .trim_start_matches(['.', ',', ';', ':', '!', '?', ' '])
                        .is_empty()
                {
                    return;
                }
            }
        }
        if skip > 0 {
            s = &s[skip..];
            if out.len() == base || out.ends_with(' ') {
                s = s.trim_start();
            }
            if s.is_empty() || s.starts_with(['.', ',', ';', ':', '!', '?', ')']) {
                while out.len() > base && out.ends_with(' ') {
                    out.pop();
                }
            }
        } else {
            out.push(c);
            s = rest;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn web() {
        assert_eq!(clean("[Label](https://example.org/A_(B))."), "Label.");
        assert_eq!(
            clean(
                "Skip to main content\r\nHome | News | Search\nWe use cookies to improve your experience.\nAccept all cookies\nA report[1][2–4, 7].\nhttps://example.com\n\nSee [the data](https://example.com/x) [12]. Visit www.example.org, too."
            ),
            "A report.\n\nSee the data. Visit, too."
        );
        assert_eq!(
            clean("<https://example.org>\nA (https://x.org) study [5] found café[3]."),
            "A study found café."
        );
    }

    #[test]
    fn pages() {
        for delimiter in ["\n", "\n\x0c\n", "\x0c"] {
            let input = format!(
                "Field Notes\nOne.\nConfidential\n1{delimiter}Field Notes\nTwo.\nConfidential\n2"
            );
            assert_eq!(clean(&input), "One.\n\nTwo.");
        }
        assert_eq!(
            clean("Daily News\nOne.\nNews Desk\n\nDaily News\nTwo.\nNews Desk"),
            "One.\n\nTwo."
        );
        assert_eq!(
            clean("Header\nOne.\nfooter\x0cHeader\nTwo.\nfooter"),
            "One.\n\nTwo."
        );
        assert_eq!(
            clean("Page 1 of 3\nOne.\n- 2 -\nTwo.\nPage 3"),
            "One.\n\nTwo."
        );
    }

    #[test]
    fn prose() {
        assert_eq!(
            clean("Sing Again\n\nSing Again"),
            "Sing Again\n\nSing Again"
        );
        let text = "2024\nAgain.\n2025\nAgain.\n\nAgain.\n\nSubscribe to our theory [pending]. We baked cookies.\nThe sample [2021] had 12 items (3 missing).\n42\n-7\n1\n2\n3";
        assert_eq!(clean(text), text);
    }

    #[test]
    fn code() {
        let text = "Read `a[1] = https://example.org`.\n```rust\nlet s = items[3];\n\n// https://example.org\n```\n    print(items[4])";
        assert_eq!(clean(text), text);
    }

    #[test]
    fn large_article() {
        let input = "Text[1].\n\n".repeat(209715);
        assert_eq!(clean(&input), "Text.\n\n".repeat(209715).trim_end());
    }
}
