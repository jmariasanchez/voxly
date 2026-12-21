use crate::quality::sentence_end;

pub(super) fn sentences(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        text = text.trim_start();
        if text.is_empty() {
            return None;
        }
        let end = boundary(text).unwrap_or(text.len());
        let (sentence, rest) = text.split_at(end);
        text = rest;
        Some(sentence.trim_end())
    })
}

fn boundary(text: &str) -> Option<usize> {
    let mut rest = text;
    let marks = ['.', '!', '?', '。', '！', '？'];
    while let Some(start) = rest.find(marks) {
        let run = &rest[start..];
        let after = run.trim_start_matches(marks);
        rest = after.trim_start_matches(['"', '”', '’', ')', ']', '\'', '」', '』', '）', '】']);
        // ASCII punctuation inside a token may belong to a URL, email or decimal.
        if !rest.starts_with(char::is_whitespace)
            && !run[..run.len() - after.len()].contains(['。', '！', '？'])
        {
            continue;
        }
        let stop = text.len() - after.len();
        let word = text[..stop]
            .split_whitespace()
            .next_back()?
            .trim_start_matches(['"', '“', '‘', '\'', '(', '[']);
        if sentence_end(word) && !initials(word) {
            return Some(text.len() - rest.len());
        }
    }
    None
}

// A single initial (including non-ASCII letters) or a dotted acronym like U.S.A.
fn initials(word: &str) -> bool {
    word.strip_suffix('.').is_some_and(|stem| {
        stem.split('.').all(|part| {
            let mut chars = part.chars();
            chars.next().is_some_and(char::is_uppercase) && chars.next().is_none()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::sentences;

    #[test]
    fn abbreviations_and_numbers() {
        assert!(
            sentences("“Dr. É. J. Smith paid 3.14 U.S. dollars.” Done.")
                .eq(["“Dr. É. J. Smith paid 3.14 U.S. dollars.”", "Done."])
        );
    }

    #[test]
    fn addresses_end_at_sentence_punctuation() {
        assert!(
            sentences("Visit https://example.org/a?x=1. Email a.b@example.com! Next.").eq([
                "Visit https://example.org/a?x=1.",
                "Email a.b@example.com!",
                "Next."
            ])
        );
    }

    #[test]
    fn quotes_clusters_and_unfinished_tail() {
        assert!(
            sentences("  “Really?!” 「はい。」好！誰？ unfinished  ").eq([
                "“Really?!”",
                "「はい。」",
                "好！",
                "誰？",
                "unfinished"
            ])
        );
        assert_eq!(sentences(" \t ").next(), None);
    }
}

#[cfg(test)]
mod properties {
    use super::sentences;
    use hegel::{TestCase, generators as gs};

    #[hegel::test]
    fn preserves_non_whitespace(tc: TestCase) {
        let left = tc.draw(gs::text().max_size(128));
        let mark = tc.draw(gs::sampled_from(vec![
            "?!”, ", ". ", "。", "！", "？」", "... ", "?x=", "\t",
        ]));
        let right = tc.draw(gs::text().max_size(128));
        let text = format!("{left}{mark}{right}");
        let mut joined = String::new();
        for sentence in sentences(&text) {
            assert!(!sentence.is_empty());
            assert_eq!(sentence, sentence.trim());
            joined.push_str(sentence);
        }
        assert_eq!(
            joined.replace(char::is_whitespace, ""),
            text.replace(char::is_whitespace, "")
        );
    }
}
