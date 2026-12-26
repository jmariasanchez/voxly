mod sentences;
mod timing;
pub use timing::Highlight;

use crate::{prepare::Dictionary, quality};
use anyhow::{Context, Result, ensure};
use ptts::{
    checkpoint::read_config,
    flow_lm::NormalRng,
    preprocess::{Lang, Normalize},
    synth::{Quant, Session, SpeechOptions, Synth},
    tts_model::prepare_text_prompt,
};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub struct Model {
    pub id: &'static str,
    pub label: &'static str,
    pub voices: &'static [&'static str],
    pub size: &'static str,
}

// gradium/phonon-4.5m-en-9voices (CC BY-NC 4.0) requires authenticated access.
pub const MODELS: &[Model] = &[
    Model {
        id: "gradium/phonon-31m-en",
        label: "Phonon 31M English (Apache 2.0)",
        voices: &["default"],
        size: "65 MB",
    },
    Model {
        id: "gradium/phonon-4.5m-en-9voices",
        label: "Phonon 4.5M English (CC BY-NC 4.0)",
        voices: &[
            "Tilly", "Reuben", "Sterling", "Russell", "Toby", "Harper", "Marlowe", "Brooklyn",
            "Freya",
        ],
        size: "11.8 MB",
    },
];

const REVISION: &str = "0a1604157a6c659480e779361a61f809451d0d49";
struct Asset {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}
const ASSETS: &[Asset] = &[
    Asset {
        name: "config.json",
        bytes: 4634,
        sha256: "b5d0f88353638370d94035b7d73d7d6577c0554d78f8d7ecfd40490aae39ae85",
    },
    Asset {
        name: "tokenizer.json",
        bytes: 277967,
        sha256: "691a00068fa7b989f2f3e5ae5daa2d1a5bb319f2d5360deafcfb19a8bb6e7936",
    },
    Asset {
        name: "default-voice.safetensors",
        bytes: 256136,
        sha256: "dc537478eaadc1a5257fcda2e3501ab81e14c111a5d95a5838f350db2afd0f1a",
    },
    Asset {
        name: "model.q8.gguf",
        bytes: 64512352,
        sha256: "a7d9aad2cd6dc66473f24a08bc6d2939030ef4d751ef82349361fbef3272dbae",
    },
];

fn check(cancelled: &impl Fn() -> bool) -> Result<()> {
    ensure!(!cancelled(), "Speech cancelled");
    Ok(())
}

fn default_dirs() -> Option<(PathBuf, PathBuf)> {
    let root = dirs::cache_dir()?;
    let path = |app: &str| root.join(app).join(MODELS[0].id).join(REVISION);
    Some((path("voxly"), path("vox")))
}

/// UI hint only. Loading still verifies every SHA-256 digest.
pub fn default_cached() -> bool {
    default_dirs().is_some_and(|(dir, old)| assets_present(&dir) || assets_present(&old))
}

fn assets_present(dir: &Path) -> bool {
    ASSETS.iter().all(|asset| {
        fs::metadata(dir.join(asset.name))
            .is_ok_and(|meta| meta.is_file() && meta.len() == asset.bytes)
    })
}

impl Asset {
    fn verify(
        &self,
        mut input: impl Read,
        mut output: impl Write,
        mut received: impl FnMut(u64),
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool> {
        let mut hash = Sha256::new();
        let mut total = 0;
        let mut buf = [0; 65536];
        loop {
            check(cancelled)?;
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.bytes {
                return Ok(false);
            }
            hash.update(&buf[..n]);
            output.write_all(&buf[..n])?;
            received(n as u64);
        }
        Ok(total == self.bytes && format!("{:x}", hash.finalize()) == self.sha256)
    }

    fn verified(&self, dir: &Path, cancelled: &impl Fn() -> bool) -> Result<bool> {
        check(cancelled)?;
        match File::open(dir.join(self.name)) {
            Ok(file) => {
                let meta = file.metadata()?;
                ensure!(meta.is_file(), "Expected a regular model file");
                if meta.len() != self.bytes {
                    return Ok(false);
                }
                self.verify(file, io::sink(), |_| {}, cancelled)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    #[cfg(test)]
    fn cache<R: Read>(
        &self,
        dir: &Path,
        cancelled: &impl Fn() -> bool,
        mut fetch: impl FnMut() -> Result<R>,
    ) -> Result<()> {
        prepare(
            std::slice::from_ref(self),
            dir,
            &mut |_| {},
            cancelled,
            |_| fetch(),
        )
    }
}

// Coordinate independent CLI and desktop processes without leaving a lock file.
// On filesystems without advisory locks, verified atomic replacement is still safe.
fn download_lock(
    dir: &Path,
    status: &mut impl FnMut(&str),
    cancelled: &impl Fn() -> bool,
) -> Result<Option<File>> {
    let Ok(lock) = File::open(dir) else {
        return Ok(None);
    };
    let start = Instant::now();
    let mut waiting = false;
    loop {
        check(cancelled)?;
        match lock.try_lock() {
            Ok(()) => return Ok(Some(lock)),
            Err(TryLockError::Error(_)) => return Ok(None),
            Err(TryLockError::WouldBlock) => {
                if !waiting {
                    status("Waiting for voice download");
                    waiting = true;
                }
                ensure!(
                    start.elapsed() < Duration::from_secs(600),
                    "Voice download is still busy. Please retry"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn prepare<R: Read>(
    assets: &[Asset],
    dir: &Path,
    status: &mut impl FnMut(&str),
    cancelled: &impl Fn() -> bool,
    mut fetch: impl FnMut(&Asset) -> Result<R>,
) -> Result<()> {
    let mut pending = Vec::new();
    let mut lock = None;
    for asset in assets {
        let verified = || {
            asset
                .verified(dir, cancelled)
                .with_context(|| format!("Cannot check {}", asset.name))
        };
        if verified()? {
            continue;
        }
        if lock.is_none() {
            lock = download_lock(dir, status, cancelled)?;
            // Another process may have published this file since our first check.
            if lock.is_some() && verified()? {
                continue;
            }
        }
        pending.push(asset);
    }
    if pending.is_empty() {
        return Ok(());
    }
    let total: u64 = pending.iter().map(|asset| asset.bytes).sum();
    let mut downloaded = 0u64;
    let mut percent = 0;
    status("Downloading voice  ·  0%");
    for asset in pending {
        check(cancelled)?;
        let mut tmp = NamedTempFile::new_in(dir).context("Cannot create temporary model file")?;
        let input = fetch(asset).with_context(|| format!("Cannot download {}", asset.name))?;
        let received = |n: u64| {
            downloaded += n;
            let next = downloaded * 100 / total;
            if next > percent && next < 100 {
                percent = next;
                status(&format!("Downloading voice  ·  {percent}%"));
            }
        };
        ensure!(
            asset
                .verify(input, &mut tmp, received, cancelled)
                .with_context(|| format!("Cannot transfer {}", asset.name))?,
            "Unexpected size or SHA-256 mismatch for {}",
            asset.name
        );
        check(cancelled)?;
        tmp.persist(dir.join(asset.name))
            .with_context(|| format!("Cannot save {}", asset.name))?;
    }
    status("Downloading voice  ·  100%");
    Ok(())
}

fn load(
    model: &Model,
    status: &mut impl FnMut(&str),
    cancelled: &impl Fn() -> bool,
) -> Result<Synth> {
    let (dir, old) = default_dirs().context("Cannot locate system cache")?;
    status("Checking model files");
    // Reuse verified Vox weights, but only ever repair files in Voxly's own cache.
    if !assets_present(&dir)
        && assets_present(&old)
        && ASSETS
            .iter()
            .all(|a| a.verified(&old, cancelled).unwrap_or(false))
    {
        return build(&old, false, status, cancelled);
    }
    check(cancelled)?;
    fs::create_dir_all(&dir).context("Cannot create Voxly model cache")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into();
    prepare(ASSETS, &dir, status, cancelled, |asset| {
        let url = format!(
            "https://huggingface.co/{}/resolve/{REVISION}/{}",
            model.id, asset.name
        );
        let response = agent
            .get(url)
            .call()
            .context("Cannot download from Hugging Face. Check your connection and retry")?;
        Ok(response.into_body().into_reader())
    })
    .with_context(|| format!("Cannot prepare {}", model.id))?;
    build(&dir, false, status, cancelled)
}

fn load_local(
    dir: &Path,
    status: &mut impl FnMut(&str),
    cancelled: &impl Fn() -> bool,
) -> Result<Synth> {
    // Public metadata for 36894c6cb669fb9ee6cd6c733a019f0263dd7962.
    // The tokenizer has the same Git blob ID as the Apache model's tokenizer.
    const WEIGHTS: Asset = Asset {
        name: "model.q8.gguf",
        bytes: 11505152,
        sha256: "655374cc3af17bd2f1e1e49960ae68900ed7dc146114ca2674ca84b1f6ee505c",
    };
    status("Checking local Phonon files");
    for asset in [&WEIGHTS, &ASSETS[1]] {
        check(cancelled)?;
        let path = dir.join(asset.name);
        let file = File::open(&path).with_context(|| format!("Cannot read {}", path.display()))?;
        ensure!(
            asset.verify(file, io::sink(), |_| {}, cancelled)?,
            "Wrong size or SHA-256 for {}",
            path.display()
        );
    }
    build(dir, true, status, cancelled)
}

fn load_multilingual(
    dir: &Path,
    status: &mut impl FnMut(&str),
    cancelled: &impl Fn() -> bool,
) -> Result<Synth> {
    // Optional noncommercial checkpoint, revision 6cd789ef4d045ecaaf164e8c49483f90f7346c48.
    const MULTI: Asset = Asset {
        name: "model.q8.gguf",
        bytes: 74553568,
        sha256: "96fa067813244e0c6c5997b98ec2596b65ec8574b14916b48e97db056ff97e27",
    };
    for asset in [&MULTI, &ASSETS[2]] {
        let file = File::open(dir.join(asset.name))
            .with_context(|| format!("Missing multilingual {}", asset.name))?;
        ensure!(
            asset.verify(file, io::sink(), |_| {}, cancelled)?,
            "Invalid multilingual {}",
            asset.name
        );
    }
    let config = read_config(dir.join("config.json"))?;
    ensure!(
        ["en", "de", "es", "fr", "pt"]
            .iter()
            .all(|lang| config.languages.iter().any(|s| s == lang)),
        "Expected the multilingual Phonon checkpoint"
    );
    build(dir, false, status, cancelled)
}

fn detected(text: &str) -> Option<whatlang::Lang> {
    if text.chars().filter(|c| c.is_alphabetic()).take(24).count() < 24 {
        return None;
    }
    whatlang::detect(text)
        .filter(|i| i.is_reliable())
        .map(|i| i.lang())
}

fn route(language: Option<whatlang::Lang>, multilingual: bool) -> Lang {
    use whatlang::Lang as L;
    if !multilingual {
        return Lang::En;
    }
    match language {
        Some(L::Spa) => Lang::Es,
        Some(L::Fra) => Lang::Fr,
        Some(L::Deu) => Lang::De,
        Some(L::Por) => Lang::Pt,
        _ => Lang::En,
    }
}

pub enum Message<'a> {
    Status(&'a str),
    Language(&'a str),
    Phrase(Cursor),
    Highlight(Cursor, Highlight),
}

/// Coordinates in the original document, not offsets into expanded speech.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cursor {
    pub paragraph: usize,
    passage: usize,
    sentence: usize,
    phrase: usize,
}

pub struct Reading<'a> {
    pub text: &'a str,
    pub start: Cursor,
    pub dictionary: Option<&'a Dictionary>,
}

impl<'a> From<&'a str> for Reading<'a> {
    fn from(text: &'a str) -> Self {
        Self {
            text,
            start: Cursor::default(),
            dictionary: None,
        }
    }
}

impl Cursor {
    pub fn at_paragraph(paragraph: usize) -> Self {
        Self {
            paragraph,
            ..Self::default()
        }
    }
}

pub fn paragraphs(text: &str) -> impl Iterator<Item = &str> {
    text.split("\n\n").filter(|s| !s.trim().is_empty())
}

#[derive(Default)]
pub struct Transcript {
    text: String,
    // Sentence start cursor, end byte offset, cumulative word count.
    rows: Vec<(Cursor, usize, usize)>,
}

impl Transcript {
    // Index off the UI thread. Tokenization, normalization and model inference
    // stay lazy, even when the user scrolls to the end of a large document.
    pub fn new(text: &str, dictionary: &Dictionary, stopped: impl Fn() -> bool) -> Self {
        let mut script = Self::default();
        let mut cleaner = dictionary.stream();
        let mut words = 0;
        for (paragraph, block) in paragraphs(text).enumerate() {
            for (passage, window) in passages(block).enumerate() {
                if stopped() {
                    return Self::default();
                }
                let clean = cleaner.prepare(window);
                for (sentence, line) in sentences::sentences(&clean).enumerate() {
                    if line.contains(char::is_alphanumeric) {
                        let cursor = Cursor {
                            paragraph,
                            passage,
                            sentence,
                            phrase: 0,
                        };
                        script.text.push_str(line);
                        words += line.split_whitespace().count();
                        script.rows.push((cursor, script.text.len(), words));
                    }
                }
            }
        }
        script
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn row(&self, index: usize) -> Option<(Cursor, &str)> {
        let &(cursor, end, _) = self.rows.get(index)?;
        let start = if index == 0 {
            0
        } else {
            self.rows[index - 1].1
        };
        Some((cursor, &self.text[start..end]))
    }

    pub fn index(&self, cursor: Cursor) -> usize {
        let line = Cursor {
            phrase: 0,
            ..cursor
        };
        self.rows.partition_point(|(start, ..)| *start < line)
    }

    pub fn words_before(&self, row: usize) -> usize {
        if row == 0 { 0 } else { self.rows[row - 1].2 }
    }
}

fn build(
    dir: &Path,
    built_in: bool,
    status: &mut impl FnMut(&str),
    cancelled: &impl Fn() -> bool,
) -> Result<Synth> {
    status("Loading Phonon");
    check(cancelled)?;
    let config = read_config(dir.join("config.json")).context("Cannot read Phonon config.json")?;
    ensure!(
        config.closed_voices() == built_in,
        "Wrong Phonon voice configuration"
    );
    let mut builder = Synth::builder(config, dir.join("model.q8.gguf"), Lang::En)
        .quant(Quant::Q80)
        .tokenizer_file(dir.join("tokenizer.json"));
    if !built_in {
        builder = builder.add_voice("default", dir.join("default-voice.safetensors"));
    }
    builder.build().context("Cannot load Phonon checkpoint")
}

// Phonon normalizes and tokenizes the entire argument before returning audio.
// Feed it one window at a time and let its own tokenizer handle model limits.
const WINDOW: usize = 1024;
const PHONON_TOKENS: usize = 50;

fn passages(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let mut end = text.floor_char_boundary(WINDOW);
        if end < text.len() {
            let prefix = &text[..end];
            // Keep each separator with the preceding word rather than starting
            // the next passage with whitespace.
            let mut word = None;
            for (i, c) in prefix.char_indices().rev() {
                if !c.is_whitespace() {
                    continue;
                }
                word.get_or_insert(i + c.len_utf8());
                if i < WINDOW / 2 {
                    break;
                }
                if matches!(c, '\n' | '\r') || quality::sentence_end(&prefix[..i]) {
                    word = Some(i + c.len_utf8());
                    break;
                }
            }
            end = word.unwrap_or(end);
        }
        let (part, rest) = text.split_at(end);
        text = rest;
        Some(part)
    })
}

#[derive(Default)]
pub struct Engine {
    synth: [Option<Synth>; MODELS.len()],
    multilingual: Option<Synth>,
    local: Option<PathBuf>,
    workers: quality::Workers,
    pub replay: Replay,
}

// The CPU decoder batches whichever frames happen to be ready. Reusing a
// completed phrase is both faster and more precise than regenerating it.
#[derive(Default)]
pub struct Replay {
    phrases: VecDeque<Recorded>,
    samples: usize,
}

struct Recorded {
    cursor: Cursor,
    key: [u8; 32],
    blocks: Vec<Vec<f32>>,
    len: usize,
}

impl Replay {
    const LIMIT: usize = 24_000 * 60;

    fn insert(&mut self, entry: Recorded) {
        if entry.len > Self::LIMIT {
            return;
        }
        while self.samples + entry.len > Self::LIMIT || self.phrases.len() >= 128 {
            self.samples -= self.phrases.pop_front().unwrap().len;
        }
        self.samples += entry.len;
        self.phrases.push_back(entry);
    }
}

impl Engine {
    pub fn set_local(&mut self, path: Option<PathBuf>) {
        if self.local != path {
            self.replay = Replay::default();
            self.synth[1] = None;
            self.local = path;
        }
    }

    fn multilingual_session(
        &mut self,
        dir: &Path,
        progress: &mut impl FnMut(Message<'_>),
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Session>> {
        let synth = match &self.multilingual {
            Some(synth) => synth,
            None => self.multilingual.insert(load_multilingual(
                dir,
                &mut |s| progress(Message::Status(s)),
                cancelled,
            )?),
        };
        let options = SpeechOptions::default().voice("default");
        Ok(Arc::new(synth.session_default(&options)?))
    }

    pub fn speak<'a>(
        &mut self,
        model: usize,
        voice: usize,
        input: impl Into<Reading<'a>>,
        mut progress: impl FnMut(Message<'_>),
        mut audio: impl FnMut(u32, &[f32]) -> Result<()>,
        cancelled: impl Fn() -> bool,
    ) -> Result<()> {
        let Reading {
            text,
            start,
            dictionary,
        } = input.into();
        let tracking = dictionary.is_some();
        if !tracking {
            self.replay = Replay::default();
        }
        let index = model;
        let model = MODELS.get(index).context("Unknown Phonon model")?;
        let voice = *model.voices.get(voice).context("Unknown Phonon voice")?;
        ensure!(!text.trim().is_empty(), "No text to speak");
        check(&cancelled)?;
        let loaded;
        let mut cleaner = match dictionary {
            Some(dict) => dict.stream(),
            None => {
                loaded = Dictionary::load()?;
                loaded.stream()
            }
        };
        let multi_dir = crate::storage::env("MULTILINGUAL_DIR").map(PathBuf::from);
        let mut status = |s: &str| progress(Message::Status(s));
        let slot = &mut self.synth[index];
        let synth = match slot {
            Some(synth) => synth,
            None if index == 1 => {
                let dir = self.local.clone().or_else(|| crate::storage::env("MODEL_DIR").map(PathBuf::from)).context("Choose the Phonon 4.5M folder in Voices or set VOXLY_MODEL_DIR (CC BY-NC 4.0)")?;
                slot.insert(load_local(&dir, &mut status, &cancelled)?)
            }
            None => slot.insert(load(model, &mut status, &cancelled)?),
        };
        check(&cancelled)?;
        status("Generating speech");
        let voice = synth
            .voices()
            .into_iter()
            .find(|name| name.eq_ignore_ascii_case(voice))
            .with_context(|| format!("Voice {voice} is not in this checkpoint"))?;
        let session = Arc::new(
            synth
                .session_default(&SpeechOptions::default().voice(&voice))
                .context("Cannot prepare voice")?,
        );
        let mut multi_session = None;
        let mut spoken = false;
        let mut previous_notice = "";
        let unix_lines;
        let text = if text.contains("\r\n") {
            unix_lines = text.replace("\r\n", "\n");
            &unix_lines
        } else {
            text
        };
        for (p, paragraph) in paragraphs(text).enumerate() {
            let mut pause = spoken;
            for (w, passage) in passages(paragraph).enumerate() {
                check(&cancelled)?;
                let clean = cleaner.prepare(passage);
                if (p, w) < (start.paragraph, start.passage) || clean.is_empty() {
                    continue;
                }
                let language = detected(&clean);
                let lang = route(language, multi_dir.is_some());
                let (current, notice) =
                    if let Some(dir) = multi_dir.as_deref().filter(|_| lang != Lang::En) {
                        let current = match &multi_session {
                            Some(session) => session,
                            None => multi_session.insert(self.multilingual_session(
                                dir,
                                &mut progress,
                                &cancelled,
                            )?),
                        };
                        (current, "Multilingual · Noncommercial")
                    } else if language.is_some_and(|l| l != whatlang::Lang::Eng) {
                        (&session, "English voice · Check language")
                    } else {
                        (&session, "")
                    };
                if previous_notice != notice {
                    progress(Message::Language(notice));
                    previous_notice = notice;
                }
                for (sentence, line) in sentences::sentences(&clean).enumerate() {
                    if (p, w, sentence) < (start.paragraph, start.passage, start.sentence) {
                        continue;
                    }
                    let normalized = Normalize::for_lang(lang).apply(line);
                    let normalized = normalized.trim();
                    let mut shared = None;
                    let mut remaining = normalized;
                    let mut phrase = 0;
                    while !remaining.is_empty() {
                        check(&cancelled)?;
                        let offset = normalized.len() - remaining.len();
                        let (part, rest) = quality::segment(remaining, PHONON_TOKENS, |s| {
                            Ok(current.tokenize(&prepare_text_prompt(s).0)?.len())
                        })?;
                        remaining = rest.trim_start();
                        if !part.contains(char::is_alphanumeric) {
                            continue;
                        }
                        let cursor = Cursor {
                            paragraph: p,
                            passage: w,
                            sentence,
                            phrase,
                        };
                        phrase += 1;
                        if cursor < start {
                            continue;
                        }
                        let rate = current.sample_rate();
                        if pause {
                            audio(rate, &vec![0.; rate as usize * 15 / 100])?;
                            pause = false;
                        }
                        if tracking {
                            let key = Sha256::new()
                                .chain_update(model.id)
                                .chain_update(&voice)
                                .chain_update([lang as u8])
                                .chain_update(part)
                                .finalize()
                                .into();
                            let cached = self
                                .replay
                                .phrases
                                .iter()
                                .find(|r| r.cursor == cursor && r.key == key);
                            let mut generated = Recorded {
                                cursor,
                                key,
                                blocks: Vec::new(),
                                len: 0,
                            };
                            if cached.is_none() {
                                speak_part(
                                    &self.workers,
                                    current,
                                    part,
                                    &mut |rate, pcm| {
                                        generated.len += pcm.len();
                                        generated.blocks.push(pcm.to_vec());
                                        // Keep reporting the previous phrase's playback while decoding.
                                        audio(rate, &[])
                                    },
                                    &cancelled,
                                )?;
                            }
                            let record = cached.unwrap_or(&generated);
                            let text = shared.get_or_insert_with(|| Arc::<str>::from(normalized));
                            progress(Message::Highlight(
                                cursor,
                                Highlight::align(
                                    text.clone(),
                                    offset..offset + part.len(),
                                    rate,
                                    record,
                                ),
                            ));
                            progress(Message::Phrase(cursor));
                            for block in &record.blocks {
                                check(&cancelled)?;
                                audio(rate, block)?;
                            }
                            if cached.is_none() {
                                self.replay.insert(generated);
                            }
                        } else {
                            progress(Message::Phrase(cursor));
                            speak_part(&self.workers, current, part, &mut audio, &cancelled)?;
                        }
                        spoken = true;
                    }
                }
            }
        }
        ensure!(spoken, "No speakable words in this text");
        Ok(())
    }
}

fn speak_part(
    workers: &quality::Workers,
    session: &Arc<Session>,
    part: &str,
    audio: &mut impl FnMut(u32, &[f32]) -> Result<()>,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let (prompt, tail) = prepare_text_prompt(part);
    let tokens = session.tokenize(&prompt)?;
    let rate = session.sample_rate();
    let session = session.clone();
    workers.stream(
        rate,
        move |attempt| {
            let noise = NormalRng::new(0.3, 4242424242424242 + u64::from(attempt))?;
            Ok(session
                .stream_tokens(tokens.clone(), tail, Box::new(noise))?
                .map(|chunk| chunk.context("Phonon synthesis failed")))
        },
        |samples| audio(rate, samples),
        cancelled,
        Duration::from_secs(20),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_matches_cleaned_windows_and_every_phrase_of_a_sentence() {
        let input = format!("# Hello! Café.\n\n{}\n\nDone?", "Read this. ".repeat(200));
        let dict = Dictionary::default();
        let script = Transcript::new(&input, &dict, || false);
        assert_eq!(script.len(), 203);
        assert_eq!(script.row(0).unwrap().1, "Hello!");
        assert_eq!(script.row(1).unwrap().1, "Café.");
        assert_eq!(script.row(202), Some((Cursor::at_paragraph(2), "Done?")));
        assert!(script.row(201).unwrap().0.passage > 0);
        for i in 0..script.len() {
            let (start, _) = script.row(i).unwrap();
            assert_eq!(script.index(Cursor { phrase: 3, ..start }), i);
        }
        assert_eq!(Transcript::new(&input, &dict, || true).len(), 0);
    }

    #[test]
    fn replay_bounds_samples_and_phrase_count_without_keeping_partial_audio() {
        let mut replay = Replay::default();
        let entry = |index, len| Recorded {
            cursor: Cursor::at_paragraph(index),
            key: [0; 32],
            blocks: vec![],
            len,
        };
        replay.insert(entry(0, Replay::LIMIT));
        replay.insert(entry(1, Replay::LIMIT + 1));
        assert_eq!(replay.samples, Replay::LIMIT);
        assert_eq!(replay.phrases.back().unwrap().cursor.paragraph, 0);
        for i in 2..=130 {
            replay.insert(entry(i, 1));
        }
        assert_eq!(replay.samples, 128);
        assert_eq!(replay.phrases.len(), 128);
        assert_eq!(replay.phrases.front().unwrap().cursor.paragraph, 3);
    }

    #[test]
    fn language_routing_requires_confident_text_and_opt_in() {
        use whatlang::Lang as L;
        assert_eq!(detected("Hola, 23!"), None);
        let spanish = detected(
            "Esta es una historia sobre las familias que viven en el campo y los animales que cuidan todos los días.",
        );
        assert_eq!(spanish, Some(L::Spa));
        assert_eq!(route(spanish, false), Lang::En);
        for (language, expected) in [
            (L::Spa, Lang::Es),
            (L::Fra, Lang::Fr),
            (L::Deu, Lang::De),
            (L::Por, Lang::Pt),
            (L::Ita, Lang::En),
        ] {
            assert_eq!(route(Some(language), true), expected);
        }
        assert_eq!(route(None, true), Lang::En);
    }

    #[test]
    fn multilingual_checkpoint_must_be_present_locally() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(load_multilingual(dir.path(), &mut |_| panic!(), &|| false).is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn long_passages_preserve_every_byte_in_order() {
        for text in [
            "a short sentence".to_string(),
            "A paragraph.\n\nAnother café with tea! \t".repeat(6000),
            "no punctuation here ".repeat(12000),
            "界🎧".repeat(40000),
            " ".repeat(crate::audio::MAX_BYTES),
        ] {
            assert!(passages(&text).all(|s| !s.is_empty() && s.len() <= WINDOW));
            assert_eq!(passages(&text).collect::<String>(), text);
        }
        assert_eq!(passages("").next(), None);
    }

    #[test]
    fn passages_prefer_sentence_ends_then_whole_words() {
        let first = format!("{}Finished.” ", "word ".repeat(140));
        let text = format!("{first}{}", "price 2.75 now ".repeat(100));
        assert_eq!(passages(&text).next(), Some(first.as_str()));
        let words = "word ".repeat(300);
        assert!(passages(&words).next().unwrap().ends_with("word "));
    }
    const FILE: Asset = Asset {
        name: "sample",
        bytes: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    };

    #[test]
    fn non_file_cache_entry_fails_before_downloading() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join(FILE.name))?;
        let result = FILE.cache(dir.path(), &|| false, || -> Result<io::Empty> {
            panic!("cannot replace a directory with the download")
        });
        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn waiting_reader_rechecks_the_digest_before_fetching() -> Result<()> {
        for peer_bytes in [b"abc", b"bad"] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join(FILE.name);
            let peer = File::open(dir.path())?;
            peer.try_lock()?;
            let mut fetches = 0;
            prepare(
                &[FILE],
                dir.path(),
                &mut |s| {
                    if s == "Waiting for voice download" {
                        fs::write(&path, peer_bytes).unwrap();
                        peer.unlock().unwrap();
                    }
                },
                &|| false,
                |_| {
                    assert!(matches!(peer.try_lock(), Err(TryLockError::WouldBlock)));
                    fetches += 1;
                    Ok(&b"abc"[..])
                },
            )?;
            assert_eq!(fetches, usize::from(peer_bytes != b"abc"));
            assert_eq!(fs::read(path)?, b"abc");
            peer.try_lock()?;
        }
        Ok(())
    }

    #[test]
    fn only_cache_misses_wait_and_waiting_is_cancellable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let peer = File::open(dir.path())?;
        peer.try_lock()?;
        let stop = std::cell::Cell::new(false);
        let error = prepare(
            &[FILE],
            dir.path(),
            &mut |_| stop.set(true),
            &|| stop.get(),
            |_| -> Result<io::Empty> { panic!("unexpected download") },
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "Speech cancelled");
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        fs::write(dir.path().join(FILE.name), b"abc")?;
        prepare(
            &[FILE],
            dir.path(),
            &mut |_| panic!("a verified cache should not wait"),
            &|| false,
            |_| -> Result<io::Empty> { panic!("unexpected download") },
        )
    }

    #[test]
    fn cache_hint_requires_every_expected_size_but_not_digest() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for asset in ASSETS {
            assert!(!assets_present(dir.path()));
            let file = File::create(dir.path().join(asset.name))?;
            file.set_len(asset.bytes)?;
        }
        assert!(assets_present(dir.path()));
        fs::write(dir.path().join(ASSETS[0].name), b"short")?;
        assert!(!assets_present(dir.path()));
        Ok(())
    }

    #[test]
    fn progress_counts_only_pending_bytes_and_skips_cached_loads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let assets = [
            FILE,
            Asset {
                name: "cached",
                ..FILE
            },
            Asset {
                name: "repair",
                ..FILE
            },
        ];
        fs::write(dir.path().join("cached"), b"abc")?;
        fs::write(dir.path().join("repair"), b"bad")?;
        let mut messages = Vec::new();
        prepare(
            &assets,
            dir.path(),
            &mut |s| messages.push(s.to_owned()),
            &|| false,
            |_| Ok(&b"abc"[..]),
        )?;
        assert_eq!(
            messages,
            [
                "Downloading voice  ·  0%",
                "Downloading voice  ·  50%",
                "Downloading voice  ·  100%"
            ]
        );
        prepare(
            &assets,
            dir.path(),
            &mut |_| panic!("unexpected progress"),
            &|| false,
            |_| -> Result<io::Empty> { panic!("unexpected download") },
        )
    }

    #[test]
    fn repeated_percentages_and_invalid_completion_are_silent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let asset = Asset {
            bytes: 10_000_000,
            ..FILE
        };
        let mut messages = Vec::new();
        let result = prepare(
            &[asset],
            dir.path(),
            &mut |s| messages.push(s.to_owned()),
            &|| false,
            |_| Ok(io::repeat(0).take(10_000_000)),
        );
        assert!(result.is_err());
        let expected: Vec<_> = (0..100)
            .map(|n| format!("Downloading voice  ·  {n}%"))
            .collect();
        assert_eq!(messages, expected);
        Ok(())
    }

    #[test]
    fn repairs_corruption_and_reuses_verified_file_offline() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE.name);
        fs::write(&path, b"bad")?;
        FILE.cache(dir.path(), &|| false, || Ok(&b"abc"[..]))?;
        assert_eq!(fs::read(path)?, b"abc");
        FILE.cache(dir.path(), &|| false, || -> Result<io::Empty> {
            panic!("unexpected download")
        })
    }

    #[test]
    fn never_publishes_corrupt_or_cancelled_downloads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for bytes in ["ab", "bad", "abcd"] {
            assert!(
                FILE.cache(dir.path(), &|| false, || Ok(bytes.as_bytes()))
                    .is_err()
            );
        }
        let stop = std::cell::Cell::new(false);
        assert!(
            FILE.cache(dir.path(), &|| stop.get(), || {
                stop.set(true);
                Ok(&b"abc"[..])
            })
            .is_err()
        );
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn local_checkpoint_never_fetches_or_overwrites_missing_weights() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(MODELS[1].voices.len(), 9);
        assert_eq!(MODELS[1].voices[0], "Tilly");
        assert!(load_local(dir.path(), &mut |_| {}, &|| false).is_err());
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn rejects_invalid_or_cancelled_requests_before_loading() {
        for (model, voice, text, stop) in [
            (usize::MAX, 0, "Hi", false),
            (0, usize::MAX, "Hi", false),
            (0, 0, " ", false),
            (0, 0, "Hi", true),
        ] {
            assert!(
                Engine::default()
                    .speak(model, voice, text, |_| panic!(), |_, _| panic!(), || stop)
                    .is_err()
            );
        }
    }
}

#[cfg(test)]
mod properties {
    use super::*;
    use hegel::{TestCase, generators as gs};

    #[hegel::test]
    fn passage_boundaries_preserve_every_byte(tc: TestCase) {
        let head = tc.draw(
            gs::integers::<usize>()
                .min_value(WINDOW - 4)
                .max_value(WINDOW + 4),
        );
        let separator = tc.draw(gs::sampled_from(vec![
            ". ”", "?\n", "\r\n\r\n", "\u{200b}", "\t", "。", "🗣️", " ",
        ]));
        let tail = tc.draw(gs::text().max_size(128));
        let text = format!("{}{separator}{tail}", "x".repeat(head)).repeat(3);
        let mut offset = 0;
        for piece in passages(&text) {
            assert!((1..=WINDOW).contains(&piece.len()));
            assert_eq!(piece, &text[offset..offset + piece.len()]);
            offset += piece.len();
        }
        assert_eq!(offset, text.len());
    }
}
