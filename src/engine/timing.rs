//! Phonon emits PCM, not word timestamps. Estimate boundaries within each measured
//! phrase and move them towards nearby dips in the speech envelope. Never carry
//! timing error into the next phrase.
use super::Recorded;
use std::{ops::Range, sync::Arc};

pub struct Highlight {
    pub text: Arc<str>,
    pub duration: f64,
    pub trailing_words: usize,
    words: Vec<(f64, Range<usize>)>,
}

impl Highlight {
    pub(super) fn align(text: Arc<str>, range: Range<usize>, rate: u32, audio: &Recorded) -> Self {
        let duration = audio.len as f64 / f64::from(rate);
        let stride = (rate as usize / 100).max(1);
        let mut energy = vec![0f32; audio.len.div_ceil(stride)];
        for (i, sample) in audio.blocks.iter().flatten().enumerate() {
            energy[i / stride] += sample.abs();
        }
        let peak = energy.iter().copied().fold(f32::EPSILON, f32::max);
        let voiced = |e: &f32| *e > peak * 0.03;
        let first = energy.iter().position(voiced).unwrap_or(0);
        let end = energy
            .iter()
            .rposition(voiced)
            .map_or(energy.len(), |i| i + 1);
        let mut words = Vec::new();
        let mut offset = range.start;
        let mut weight = 0.;
        for word in text[range.clone()].split_whitespace() {
            offset += text[offset..].find(word).unwrap();
            words.push((weight, offset..offset + word.len()));
            offset += word.len();
            weight += 2. + word.chars().filter(|c| c.is_alphanumeric()).count() as f64;
            if word.ends_with([',', ':', ';']) {
                weight += 2.;
            }
        }
        let span = (end - first) as f64;
        let mut previous = 0;
        for (start, _) in &mut words {
            let ideal = first + (span * *start / weight) as usize;
            let radius = ((span / weight) as usize + 1).min(12);
            let lo = ideal.saturating_sub(radius).max(previous);
            let hi = (ideal + radius + 1).min(end);
            let score =
                |i: usize| energy[i] / peak + 0.22 * i.abs_diff(ideal) as f32 / radius as f32;
            let best = (lo..hi)
                .min_by(|&a, &b| score(a).total_cmp(&score(b)))
                .unwrap_or(lo);
            previous = best + 1;
            *start = (best * stride) as f64 / rate as f64;
        }
        let trailing_words = text[range.end..].split_whitespace().count();
        Self {
            text,
            duration,
            trailing_words,
            words,
        }
    }

    pub fn word(&self, seconds: f64) -> Range<usize> {
        let at = self.words.partition_point(|(start, _)| *start <= seconds);
        self.words[at.saturating_sub(1)].1.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Cursor;

    #[test]
    fn word_alignment_uses_pcm_gaps_across_blocks_and_utf8_ranges() {
        let mut samples = vec![0.4; 1000];
        samples[460..480].fill(0.);
        let audio = Recorded {
            cursor: Cursor::default(),
            key: [0; 32],
            len: samples.len(),
            blocks: samples.chunks(73).map(|x| x.to_vec()).collect(),
        };
        let line = "Start. Café  déjà next.";
        let mark = Highlight::align(line.into(), 7..line.find(" next").unwrap(), 1000, &audio);
        assert_eq!(&line[mark.word(0.)], "Café");
        assert_eq!(&line[mark.word(0.48)], "déjà");
        assert_eq!(&line[mark.word(1.5)], "déjà");
        assert_eq!(mark.duration, 1.);
        assert_eq!(mark.trailing_words, 1);
    }
}
