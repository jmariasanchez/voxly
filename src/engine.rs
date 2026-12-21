use anyhow::{Context, Result, ensure};
use ptts::{
    checkpoint::read_config,
    preprocess::Lang,
    synth::{Quant, SpeechOptions, Synth},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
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

impl Asset {
    fn verify(
        &self,
        mut input: impl Read,
        mut output: impl Write,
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
        }
        Ok(total == self.bytes && format!("{:x}", hash.finalize()) == self.sha256)
    }

    fn cache<R: Read>(
        &self,
        dir: &Path,
        cancelled: &impl Fn() -> bool,
        fetch: impl FnOnce() -> Result<R>,
    ) -> Result<()> {
        let path = dir.join(self.name);
        check(cancelled)?;
        match File::open(&path) {
            Ok(file) => {
                if self.verify(file, io::sink(), cancelled)? {
                    return Ok(());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        let mut tmp = NamedTempFile::new_in(dir)?;
        ensure!(
            self.verify(fetch()?, &mut tmp, cancelled)?,
            "Unexpected size or SHA-256 mismatch"
        );
        check(cancelled)?;
        tmp.persist(path)?;
        Ok(())
    }
}

fn load(
    model: &Model,
    dir: &Path,
    status: &mut impl FnMut(&str),
    cancelled: &impl Fn() -> bool,
) -> Result<Synth> {
    fs::create_dir_all(dir).context("Cannot create Vox model cache")?;
    status("Checking model files");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into();
    for asset in ASSETS {
        asset
            .cache(dir, cancelled, || {
                status(&format!("Downloading {}", asset.name));
                check(cancelled)?;
                let url = format!(
                    "https://huggingface.co/{}/resolve/{REVISION}/{}",
                    model.id, asset.name
                );
                let response = agent.get(url).call().context(
                    "Cannot download from Hugging Face. Check your connection and retry",
                )?;
                Ok(response.into_body().into_reader())
            })
            .with_context(|| format!("Cannot prepare {} for {}", asset.name, model.id))?;
    }
    build(dir, false, status, cancelled)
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
            asset.verify(file, io::sink(), cancelled)?,
            "Wrong size or SHA-256 for {}",
            path.display()
        );
    }
    build(dir, true, status, cancelled)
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

#[derive(Default)]
pub struct Engine {
    synth: [Option<Synth>; MODELS.len()],
    local: Option<PathBuf>,
}

impl Engine {
    pub fn set_local(&mut self, path: Option<PathBuf>) {
        if self.local != path {
            self.synth[1] = None;
            self.local = path;
        }
    }

    pub fn speak(
        &mut self,
        model: usize,
        voice: usize,
        text: &str,
        mut status: impl FnMut(&str),
        mut audio: impl FnMut(u32, &[f32]) -> Result<()>,
        cancelled: impl Fn() -> bool,
    ) -> Result<()> {
        let index = model;
        let model = MODELS.get(index).context("Unknown Phonon model")?;
        let voice = *model.voices.get(voice).context("Unknown Phonon voice")?;
        ensure!(!text.trim().is_empty(), "No text to speak");
        check(&cancelled)?;
        let slot = &mut self.synth[index];
        let synth = match slot {
            Some(synth) => synth,
            None if index == 1 => {
                let dir = self.local.clone().or_else(|| std::env::var_os("VOX_MODEL_DIR").filter(|s| !s.is_empty()).map(PathBuf::from)).context("Choose the Phonon 4.5M folder in Voices or set VOX_MODEL_DIR (CC BY-NC 4.0)")?;
                slot.insert(load_local(&dir, &mut status, &cancelled)?)
            }
            None => {
                let dir = dirs::cache_dir()
                    .context("Cannot locate system cache")?
                    .join("vox")
                    .join(model.id)
                    .join(REVISION);
                slot.insert(load(model, &dir, &mut status, &cancelled)?)
            }
        };
        check(&cancelled)?;
        status("Generating speech");
        let voice = synth
            .voices()
            .into_iter()
            .find(|name| name.eq_ignore_ascii_case(voice))
            .with_context(|| format!("Voice {voice} is not in this checkpoint"))?;
        let stream = synth
            .stream_with(text, &SpeechOptions::default().voice(voice))
            .context("Cannot start speech generation")?;
        let rate = stream.sample_rate();
        // Dropping SpeechStream closes the decoder channels and joins its workers.
        for chunk in stream {
            check(&cancelled)?;
            audio(rate, &chunk.context("Phonon synthesis failed")?)?;
            check(&cancelled)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FILE: Asset = Asset {
        name: "sample",
        bytes: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    };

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
