use std::{
    collections::HashMap,
    fs::File,
    io::{ErrorKind, Read},
    path::Path,
};

use anyhow::{Context, Result, ensure};

const MAX_BYTES: usize = 64 * 1024;
const MAX_GROWTH: usize = 3072;

#[derive(Default)]
pub struct Dictionary(HashMap<String, String>);

impl Dictionary {
    pub fn load() -> Result<Self> {
        if let Some(value) = crate::storage::env("DICTIONARY") {
            if let Some(json) = value.to_str().filter(|s| s.trim_start().starts_with('{')) {
                return Self::parse(json.as_bytes()).context("Invalid VOXLY_DICTIONARY");
            }
            return Self::read(Path::new(&value), false);
        }
        let Ok(dir) = crate::storage::config() else {
            return Ok(Self::default());
        };
        Self::read(
            &crate::storage::readable(&dir.join("pronunciations.json"))?,
            true,
        )
    }

    fn read(path: &Path, optional: bool) -> Result<Self> {
        let file = match File::open(path) {
            Err(e) if optional && e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            result => result.with_context(|| format!("Cannot open {}", path.display()))?,
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .with_context(|| format!("Cannot read {}", path.display()))?;
        Self::parse(&bytes).with_context(|| format!("Invalid dictionary {}", path.display()))
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= MAX_BYTES, "Dictionary exceeds 64 KiB");
        let entries: HashMap<String, String> = serde_json::from_slice(bytes)?;
        for (key, value) in &entries {
            ensure!(
                (1..=64).contains(&key.len())
                    && key.chars().all(word)
                    && key.chars().any(char::is_alphabetic),
                "Expected a single word of at most 64 bytes: {key:?}"
            );
            ensure!(
                value.len() <= 128 && !value.trim().is_empty() && !value.contains(char::is_control),
                "Invalid pronunciation for {key} (expected 1-128 bytes of text)"
            );
        }
        Ok(Self(entries))
    }

    pub fn stream(&self) -> Cleaner<'_> {
        Cleaner {
            dictionary: self,
            fence: None,
        }
    }

    #[cfg(test)]
    pub fn prepare(&self, input: &str) -> String {
        self.stream().prepare(input)
    }
}

pub struct Cleaner<'a> {
    dictionary: &'a Dictionary,
    fence: Option<&'static str>,
}

impl Cleaner<'_> {
    /// Clean one bounded passage. Leave numbers, dates and addresses to ptts.
    pub fn prepare(&mut self, input: &str) -> String {
        let mut text = String::with_capacity(input.len() + 1);
        for line in input.lines().map(str::trim) {
            if let Some(marker) = self.fence {
                if line == marker {
                    self.fence = None;
                    continue;
                }
                text.push_str(line);
            } else if let Some(marker) = ["```", "~~~"].into_iter().find(|m| {
                line.starts_with(m)
                    && line[m.len()..]
                        .chars()
                        .all(|c| word(c) || matches!(c, '+' | '-' | '#'))
            }) {
                self.fence = Some(marker);
                continue;
            } else {
                inline(strip_prefix(line), &mut text);
            }
            text.push(' ');
        }
        let mut clean = String::with_capacity(text.len());
        let mut pending_space = false;
        for c in text.chars() {
            if matches!(c, '\u{ad}' | '\u{feff}') {
                continue;
            }
            if c.is_whitespace() || c.is_control() || c == '\u{200b}' {
                pending_space = !clean.is_empty();
                continue;
            }
            if pending_space {
                clean.push(' ');
                pending_space = false;
            }
            clean.push(c);
        }
        if self.dictionary.0.is_empty() {
            return clean;
        }
        let mut output = String::with_capacity(clean.len());
        let mut rest = clean.as_str();
        let mut budget = MAX_GROWTH;
        while !rest.is_empty() {
            let start = rest.find(word).unwrap_or(rest.len());
            output.push_str(&rest[..start]);
            rest = &rest[start..];
            let end = rest.find(|c| !word(c)).unwrap_or(rest.len());
            let token = &rest[..end];
            let replacement = self.dictionary.0.get(token).map_or(token, |s| s.trim());
            // Fall back to the full passage rather than truncating its tail.
            let Some(left) = budget.checked_sub(replacement.len().saturating_sub(token.len()))
            else {
                return clean;
            };
            budget = left;
            output.push_str(replacement);
            rest = &rest[end..];
        }
        output
    }
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\u{300}'..='\u{36f}')
}

fn strip_prefix(line: &str) -> &str {
    let title = line.trim_start_matches('#');
    if line.len() - title.len() <= 6 && title.starts_with(char::is_whitespace) {
        return title.trim_start();
    }
    if let Some(item) = line.strip_prefix("- ")
        && item.trim_start().starts_with(char::is_alphabetic)
    {
        return item;
    }
    line.strip_prefix(['*', '•', '◦', '+'])
        .filter(|s| {
            s.starts_with(char::is_whitespace) && !s.trim_start().starts_with(char::is_numeric)
        })
        .unwrap_or(line)
}

// Only consume complete markup. Unmatched delimiters are common at passage boundaries.
fn inline(mut s: &str, out: &mut String) {
    while let Some(c) = s.chars().next() {
        if let Some((label, dest)) = s.strip_prefix('[').and_then(|s| s.split_once("]("))
            && !label.is_empty()
            && !label.contains(['[', ']'])
            && let Some((url, tail)) = dest.split_once(')')
            && !url.is_empty()
            && !url.contains(['(', ' '])
        {
            out.push_str(label);
            s = tail;
            continue;
        }
        if let Some(mark) = ["```", "`", "**"].into_iter().find(|m| s.starts_with(m))
            && let Some((body, tail)) = s[mark.len()..].split_once(mark)
            && !body.is_empty()
            && body.trim() == body
        {
            out.push_str(body);
            s = tail;
            continue;
        }
        out.push(c);
        s = &s[c.len_utf8()..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_markdown_preserves_code_and_native_inputs() {
        let raw = "## **News**\r\n• [Read me](https://example.org) `a_b`\n- Item\n```rs\nlet n = -42;\n```\n";
        let dict = Dictionary::default();
        assert_eq!(dict.prepare(raw), "News Read me a_b Item let n = -42;");
        let native = "- 42 −3 -$8.99 2026-12-21 a+b@x.org https://x.org/a_b?q=5 [unfinished](foo";
        assert_eq!(dict.prepare(native), native);
    }

    #[test]
    fn fences_span_passages_and_blank_paragraphs() {
        let dict = Dictionary::default();
        for (marker, other) in [("```", "~~~"), ("~~~", "```")] {
            let mut cleaner = dict.stream();
            let body = "x".repeat(1017);
            assert_eq!(cleaner.prepare(&format!("{marker}rs\n{body}\n")), body);
            assert_eq!(cleaner.prepare("\r\n\n"), "");
            assert_eq!(cleaner.prepare(other), other);
            assert_eq!(cleaner.prepare("# **literal**"), "# **literal**");
            assert_eq!(dict.stream().prepare("# **fresh**"), "fresh");
            assert_eq!(cleaner.prepare(&format!("{marker}\n## **after**")), "after");
        }
    }

    #[test]
    fn unicode_controls_and_whole_words() {
        let dict =
            Dictionary::parse(r#"{"AI":"ML","ML":"em ell","café":"coffee"}"#.as_bytes()).unwrap();
        assert_eq!(
            dict.prepare(
                "\u{feff}AI\0ML\u{200b}ai\tAIM AI_2 éAI AI\u{301} (café)\u{a0}co\u{ad}py 👩‍💻"
            ),
            "ML em ell ai AIM AI_2 éAI AI\u{301} (coffee) copy 👩‍💻"
        );
    }

    #[test]
    fn removed_marks_neither_create_nor_erase_word_boundaries() {
        let dict = Dictionary::parse(br#"{"AI":"spoken"}"#).unwrap();
        assert_eq!(
            dict.prepare("\u{200b}\u{ad}A\u{ad}I\u{a0}\u{feff}\0A\u{feff}I\u{200b}\u{ad}"),
            "spoken spoken"
        );
        assert_eq!(dict.prepare("A\t\u{ad}\u{feff}\u{200b}I"), "A I");
        assert_eq!(dict.prepare("\0\u{ad}\u{200b}\u{feff}"), "");
    }

    #[test]
    fn rejects_invalid_and_oversize_dictionaries() {
        for bad in [
            "[]",
            r#"{"x":5}"#,
            r#"{"a b":"c"}"#,
            r#"{"a":" "}"#,
            r#"{"a":"b\nc"}"#,
        ] {
            assert!(Dictionary::parse(bad.as_bytes()).is_err());
        }
        assert!(Dictionary::parse(&[0xff]).is_err());
        assert!(Dictionary::parse(format!("{{}}{}", " ".repeat(MAX_BYTES)).as_bytes()).is_err());
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("absent.json");
        assert!(Dictionary::read(&missing, true).is_ok());
        assert!(Dictionary::read(&missing, false).is_err());
    }

    #[test]
    fn excessive_growth_keeps_the_original_words() {
        let dict = Dictionary::parse(br#"{"a":"a long pronunciation"}"#).unwrap();
        let raw = format!("{}end", "a ".repeat(500));
        assert_eq!(dict.prepare(&raw), raw);
    }
}

#[cfg(test)]
mod properties {
    use super::*;
    use hegel::{TestCase, generators as gs};

    #[hegel::test]
    fn pasted_text_is_bounded_and_control_free(tc: TestCase) {
        let input = tc.draw(gs::text().max_size(256));
        let input = format!("## {input}\r\n**{input}**\t`{input}`\u{200b}\0");
        let clean = Dictionary::default().prepare(&input);
        assert!(clean.len() <= input.len());
        assert!(!clean.contains(char::is_control));
        assert_eq!(
            clean.split_whitespace().collect::<Vec<_>>().join(" "),
            clean
        );
    }

    #[hegel::test]
    fn dictionary_respects_word_boundaries_and_never_recurses(tc: TestCase) {
        let words = tc.draw(
            gs::vecs(gs::sampled_from(vec![
                "AI",
                "ML",
                "ai",
                "café",
                "AI_2",
                "界AI",
                "MAI",
                "AI\u{301}",
            ]))
            .min_size(1)
            .max_size(30),
        );
        let separator = tc.draw(gs::sampled_from(vec![" ", ". ", " / ", ",", "!", " — "]));
        let dictionary = Dictionary::parse(br#"{"AI":"ML","ML":"em ell"}"#).unwrap();
        let expected: Vec<_> = words
            .iter()
            .map(|&s| match s {
                "AI" => "ML",
                "ML" => "em ell",
                _ => s,
            })
            .collect();
        assert_eq!(
            dictionary.prepare(&words.join(separator)),
            expected.join(separator)
        );
    }
}
