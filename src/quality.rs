//! Bounded speech planning and output checks, independent of the model backend.
use anyhow::{Context, Result, bail, ensure};
use std::{
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

pub fn sentence_end(s: &str) -> bool {
    let s = s.trim_end_matches(['"', '”', '’', ')', ']', '\'']);
    if !s.ends_with('.') {
        return s.ends_with(['!', '?', '。', '！', '？']);
    }
    let word = s.split_whitespace().next_back().unwrap_or_default();
    !matches!(
        word,
        "Dr." | "Mr." | "Ms." | "Mrs." | "Prof." | "St." | "Jr." | "Sr." | "e.g." | "i.e."
    ) && !(word.len() == 2 && word.starts_with(char::is_uppercase))
        && !word.ends_with(".m.")
}

// Fit against the actual tokenizer after normalization, not a bytes-per-word guess.
// A bounded window can contain an unbroken identifier. Always advance by a scalar.
pub fn segment(
    text: &str,
    max: usize,
    tokens: impl Fn(&str) -> Result<usize>,
) -> Result<(&str, &str)> {
    if tokens(text)? <= max {
        return Ok((text, ""));
    }
    let (mut lo, mut hi) = (0, text.len());
    while lo < hi {
        let mid = text.ceil_char_boundary((lo + hi).div_ceil(2));
        if tokens(&text[..mid])? <= max {
            lo = mid;
        } else {
            hi = text.floor_char_boundary(mid - 1);
        }
    }
    ensure!(lo > 0, "A single character exceeds the voice token budget");
    let mut word = text[lo..].starts_with(char::is_whitespace).then_some(lo);
    if word.is_some() && sentence_end(&text[..lo]) {
        return Ok(text.split_at(lo));
    }
    let mut clause = None;
    let mut sentence = None;
    for (i, c) in text[..lo].char_indices().rev() {
        if !c.is_whitespace() || i == 0 {
            continue;
        }
        word.get_or_insert(i);
        let left = &text[..i];
        if sentence_end(left) {
            sentence = Some(i);
            break;
        }
        if i >= lo / 2 && left.ends_with([',', ':', ';']) {
            clause.get_or_insert(i);
        }
    }
    let end = sentence.or(clause).or(word).unwrap_or(lo);
    // Subword merges can make token counts non-monotonic.
    Ok(text.split_at(if tokens(&text[..end])? <= max {
        end
    } else {
        lo
    }))
}

#[derive(Default)]
struct Signal {
    quiet: usize,
    clipped: usize,
    samples: usize,
    audible: bool,
}

impl Signal {
    fn inspect(&mut self, pcm: &mut [f32], rate: usize) -> Result<()> {
        self.samples += pcm.len();
        ensure!(
            self.samples <= rate * 60,
            "Generation exceeded one minute for a short phrase"
        );
        for x in pcm {
            ensure!(x.is_finite(), "Voice produced invalid samples");
            self.clipped = if x.abs() >= 1. { self.clipped + 1 } else { 0 };
            ensure!(
                self.clipped <= rate / 10,
                "Voice produced sustained clipping"
            );
            *x = x.clamp(-1., 1.);
            if x.abs() > 0.001 {
                self.audible = true;
                self.quiet = 0;
            } else {
                self.quiet += 1;
                ensure!(self.quiet < rate * 3, "Voice produced sustained silence");
            }
        }
        Ok(())
    }
}

// A native call that never returns cannot be forcibly interrupted safely.
// Count detached producers per engine, including any stuck in teardown.
#[derive(Default)]
pub struct Workers(Arc<()>);

impl Workers {
    // Native iterators block in next() and in Drop. Limit lookahead and wait on
    // the consumer side so cancellation also works before the first frame arrives.
    pub fn stream<I>(
        &self,
        rate: u32,
        start: impl Fn(u8) -> Result<I> + Send + 'static,
        mut emit: impl FnMut(&[f32]) -> Result<()>,
        cancelled: &impl Fn() -> bool,
        timeout: Duration,
    ) -> Result<()>
    where
        I: Iterator<Item = Result<Vec<f32>>>,
    {
        ensure!(rate > 0, "Invalid sample rate");
        ensure!(!cancelled(), "Speech cancelled");
        // A replacement can arrive while cancelled sessions are still in their
        // first native call. Give those threads time to release their leases.
        let waiting = Instant::now();
        while Arc::strong_count(&self.0) > 3 {
            ensure!(
                waiting.elapsed() < timeout.min(Duration::from_secs(5)),
                "Previous speech workers have not stopped. Wait or restart Voxly"
            );
            thread::sleep(Duration::from_millis(10));
            ensure!(!cancelled(), "Speech cancelled");
        }
        let (send, recv) = mpsc::sync_channel(2);
        let lease = self.0.clone();
        let consumer = Arc::new(());
        let live = Arc::downgrade(&consumer);
        thread::Builder::new()
            .name("voxly-speech".into())
            .spawn(move || {
                let _lease = lease;
                let run = |attempt, emitted: &mut bool| -> Result<()> {
                    if live.strong_count() == 0 {
                        return Ok(());
                    }
                    let mut signal = Signal::default();
                    let mut pending = Vec::new();
                    for block in start(attempt)? {
                        if live.strong_count() == 0 {
                            return Ok(());
                        }
                        let mut block = block?;
                        signal.inspect(&mut block, rate as usize)?;
                        if !signal.audible {
                            pending.extend(block);
                            continue;
                        }
                        if !pending.is_empty() {
                            pending.extend(block);
                            block = std::mem::take(&mut pending);
                        }
                        if !block.is_empty() {
                            *emitted = true;
                            if send.send(Ok(Some(block))).is_err() {
                                return Ok(());
                            }
                        }
                    }
                    ensure!(signal.audible, "Voice produced no audible speech");
                    Ok(())
                };
                // Only a silent attempt can be replayed without duplicating words.
                let mut emitted = false;
                let mut result = run(0, &mut emitted);
                if result.is_err() && !emitted && live.strong_count() > 0 {
                    result = run(1, &mut emitted);
                }
                let _ = send.send(result.map(|()| None));
            })?;
        let mut last = Instant::now();
        loop {
            ensure!(!cancelled(), "Speech cancelled");
            match recv.recv_timeout(Duration::from_millis(50).min(timeout)) {
                Ok(Ok(Some(block))) => {
                    emit(&block)?;
                    last = Instant::now();
                }
                Ok(Ok(None)) => return Ok(()),
                Ok(Err(error)) => return Err(error).context("Speech generation failed"),
                Err(RecvTimeoutError::Disconnected) => bail!("Speech worker unexpectedly exited"),
                Err(RecvTimeoutError::Timeout) => {
                    ensure!(last.elapsed() < timeout, "Speech generation stalled")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(s: &str) -> Result<usize> {
        Ok(s.chars().count())
    }

    #[test]
    fn tokenizer_budget_prefers_sentences_clauses_and_words() -> Result<()> {
        for (text, max, expected) in [
            ("Dr. Jones left. Next topic here", 22, "Dr. Jones left."),
            ("We met Dr. Jones today", 16, "We met Dr. Jones"),
            (
                "Spend 3.14 dollars, not more than that",
                24,
                "Spend 3.14 dollars,",
            ),
            ("Wait!” Next item please", 11, "Wait!”"),
            ("No punctuation in this line", 15, "No punctuation"),
        ] {
            assert_eq!(segment(text, max, count)?.0, expected);
        }
        assert!(segment("🙃", 1, |_| Ok(2)).is_err());
        Ok(())
    }

    #[test]
    fn dense_unicode_always_advances_without_losing_text() -> Result<()> {
        let text = "界🗣️ café. 一二三四五六七八九十".repeat(40);
        let mut rest = text.as_str();
        let mut result = String::new();
        while !rest.is_empty() {
            let (part, tail) = segment(rest, 6, count)?;
            assert!((1..=6).contains(&count(part)?));
            result.push_str(part);
            rest = tail;
        }
        assert_eq!(result, text);
        Ok(())
    }

    #[test]
    fn rejects_invalid_levels_sustained_clipping_silence_and_runaway_audio() {
        for mut block in [
            vec![f32::NAN],
            vec![f32::INFINITY],
            vec![1.; 11],
            vec![0.2; 6001],
        ] {
            assert!(Signal::default().inspect(&mut block, 100).is_err());
        }
        let mut signal = Signal::default();
        let mut samples = [-2., 0.];
        signal.inspect(&mut samples, 100).unwrap();
        assert_eq!(samples[0], -1.);
        signal.inspect(&mut [0.; 298], 100).unwrap();
        assert!(signal.inspect(&mut [0.], 100).is_err());
    }

    #[test]
    fn retry_discards_only_failed_silent_attempt() -> Result<()> {
        let mut out = Vec::new();
        Workers::default().stream(
            100,
            |attempt| {
                Ok(if attempt == 0 {
                    vec![Ok(vec![0.; 20])]
                } else {
                    vec![Ok(vec![0.]), Ok(vec![0.2])]
                }
                .into_iter())
            },
            |block| {
                out.extend_from_slice(block);
                Ok(())
            },
            &|| false,
            Duration::from_secs(2),
        )?;
        assert_eq!(out, [0., 0.2]);
        Ok(())
    }

    #[test]
    fn never_replays_an_audible_prefix() {
        let mut out = Vec::new();
        let result = Workers::default().stream(
            100,
            |_| Ok([Ok(vec![0.3]), Err(anyhow::anyhow!("lost frame"))].into_iter()),
            |block| {
                out.extend_from_slice(block);
                Ok(())
            },
            &|| false,
            Duration::from_secs(2),
        );
        assert!(format!("{:#}", result.unwrap_err()).contains("lost frame"));
        assert_eq!(out, [0.3]);
    }

    #[test]
    fn latest_request_waits_for_cancelled_producers_to_exit() -> Result<()> {
        let workers = Workers::default();
        let leases = [workers.0.clone(), workers.0.clone(), workers.0.clone()];
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(leases);
        });
        let mut heard = false;
        workers.stream(
            100,
            |_| Ok(std::iter::once(Ok(vec![0.3]))),
            |_| {
                heard = true;
                Ok(())
            },
            &|| false,
            Duration::from_secs(2),
        )?;
        release.join().unwrap();
        assert!(heard);
        Ok(())
    }

    #[test]
    fn cancellation_and_deadlines_bound_stalled_native_workers() {
        let workers = Workers::default();
        let (tx, rx) = mpsc::channel::<()>();
        let rx = Arc::new(std::sync::Mutex::new(rx));
        let run = |cancel| {
            let rx = rx.clone();
            workers
                .stream(
                    100,
                    move |_| {
                        let _ = rx.lock().unwrap().recv();
                        Ok(std::iter::empty())
                    },
                    |_| panic!(),
                    &|| cancel,
                    Duration::from_millis(10),
                )
                .unwrap_err()
                .to_string()
        };
        assert!(run(true).contains("cancelled"));
        for _ in 0..3 {
            assert!(run(false).contains("stalled"));
        }
        assert!(run(false).contains("workers"));
        drop(tx);
    }
}

#[cfg(test)]
mod properties {
    use super::*;
    use hegel::{TestCase, generators as gs};

    #[hegel::test]
    fn phrases_make_progress_and_fit_the_tokenizer(tc: TestCase) {
        let text = tc.draw(gs::text().min_size(1).max_size(128));
        let budget = tc.draw(gs::integers::<usize>().min_value(4).max_value(50));
        // Approximate a subword merge: completing a word can *reduce* the cost.
        let cost = |s: &str| s.replace("read", "r").len();
        let text = format!("{text} read aloud, read. {text}🗣️");
        let mut rest = text.as_str();
        let mut joined = String::new();
        while !rest.is_empty() {
            let (phrase, next) = segment(rest, budget, |s| Ok(cost(s))).unwrap();
            assert!(!phrase.is_empty() && cost(phrase) <= budget);
            assert!(next.len() < rest.len());
            joined.push_str(phrase);
            rest = next;
        }
        assert_eq!(joined, text);
    }

    #[hegel::test]
    fn signal_validation_is_independent_of_block_size(tc: TestCase) {
        let runs = tc.draw(
            gs::vecs(gs::tuples!(
                gs::sampled_from(vec![0., 0.001, -0.2, 1., -1.3, f32::NAN, f32::INFINITY]),
                gs::integers::<usize>().min_value(1).max_value(99)
            ))
            .min_size(1)
            .max_size(12),
        );
        let chunk = tc.draw(gs::integers::<usize>().min_value(1).max_value(100));
        let mut samples: Vec<_> = runs
            .into_iter()
            .flat_map(|(x, n)| std::iter::repeat_n(x, n))
            .collect();
        let mut whole = samples.clone();
        let expected = Signal::default().inspect(&mut whole, 30);
        let mut signal = Signal::default();
        let actual = samples
            .chunks_mut(chunk)
            .try_for_each(|b| signal.inspect(b, 30));
        assert_eq!(
            actual.err().map(|e| e.to_string()),
            expected.err().map(|e| e.to_string())
        );
        if whole.iter().all(|x| x.is_finite()) {
            assert_eq!(whole, samples);
        }
    }

    #[hegel::test]
    fn retry_never_replays_delivered_blocks(tc: TestCase) {
        let blocks = tc.draw(gs::integers::<usize>().min_value(1).max_value(12));
        let fail_at = tc.draw(gs::integers::<usize>().max_value(blocks));
        let stop_at = tc.draw(gs::integers::<usize>().min_value(1).max_value(blocks + 1));
        let stopped = std::cell::Cell::new(false);
        let mut heard = Vec::new();
        let result = Workers::default().stream(
            100,
            move |attempt| {
                let count = if attempt == 0 { fail_at } else { blocks };
                let mut frames: Vec<_> = (1..=count).map(|i| Ok(vec![i as f32 / 16.])).collect();
                if count < blocks {
                    frames.push(Err(anyhow::anyhow!("injected error")));
                }
                Ok(frames.into_iter())
            },
            |block| {
                heard.extend_from_slice(block);
                stopped.set(heard.len() == stop_at);
                Ok(())
            },
            &|| stopped.get(),
            Duration::from_secs(3),
        );
        let available = if fail_at == 0 { blocks } else { fail_at };
        let expected: Vec<_> = (1..=available.min(stop_at))
            .map(|i| i as f32 / 16.)
            .collect();
        assert_eq!(heard, expected);
        assert_eq!(result.is_ok(), available == blocks && stop_at > blocks);
    }
}
