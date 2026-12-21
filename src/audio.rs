//! One streaming path for the CLI, desktop player, and atomic WAV exports.
use crate::engine::Engine;
use anyhow::{Context, Result, ensure};
use libsonic::SonicStream;
use rodio::{OutputStream, OutputStreamBuilder, Sink, Source, buffer::SamplesBuffer};
use std::{
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub const MAX_BYTES: usize = 128 * 1024;

#[derive(Default)]
pub struct Control {
    stopped: AtomicBool,
    sink: OnceLock<Arc<Sink>>,
}

impl Control {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(sink) = self.sink.get() {
            sink.stop();
        }
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub fn toggle(&self) -> Option<bool> {
        let sink = self.sink.get()?;
        if sink.is_paused() {
            sink.play()
        } else {
            sink.pause()
        }
        Some(sink.is_paused())
    }
}

pub struct Request {
    pub text: String,
    pub model: usize,
    pub voice: usize,
    pub speed: u16,
    pub output: Option<PathBuf>,
    pub control: Arc<Control>,
}

pub enum Event {
    Status(String),
    Audio { seconds: f64, level: f32 },
}

struct Export {
    wav: hound::WavWriter<BufWriter<File>>,
    temp: NamedTempFile,
    path: PathBuf,
}

impl Export {
    fn new(path: &Path, rate: u32) -> Result<Self> {
        ensure!(
            !path.try_exists()?,
            "File already exists. Choose a new filename"
        );
        let temp = NamedTempFile::new_in(path.parent().context("Missing output directory")?)?;
        let wav = hound::WavWriter::new(
            BufWriter::new(temp.reopen()?),
            hound::WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        Ok(Self {
            wav,
            temp,
            path: path.into(),
        })
    }

    fn write(&mut self, data: &[f32]) -> Result<()> {
        for &x in data {
            self.wav
                .write_sample((x.clamp(-1., 1.) * 32767.).round() as i16)?;
        }
        Ok(())
    }

    fn finish(self) -> Result<()> {
        self.wav.finalize()?;
        self.temp.as_file().sync_all()?;
        self.temp.persist_noclobber(&self.path)?;
        Ok(())
    }
}

struct Player {
    sink: Arc<Sink>,
    _stream: OutputStream,
    failed: Arc<AtomicBool>,
    position: Arc<AtomicU64>,
    reported: u64,
}

impl Player {
    fn open(control: &Control) -> Result<Self> {
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let mut stream = OutputStreamBuilder::from_default_device()?
            .with_error_callback(move |_| flag.store(true, Ordering::Release))
            .open_stream_or_fallback()?;
        stream.log_on_drop(false);
        let sink = Arc::new(Sink::connect_new(stream.mixer()));
        control
            .sink
            .set(sink.clone())
            .ok()
            .context("Playback already started")?;
        Ok(Self {
            sink,
            _stream: stream,
            failed,
            position: Arc::default(),
            reported: 0,
        })
    }

    fn append(&self, rate: u32, start: f64, data: &[f32]) {
        // Only the audio callback knows when this buffer reaches the front of the queue.
        // Publish time and peak together without locking or dispatching UI work from it.
        let position = self.position.clone();
        let peak = data.iter().map(|x| x.abs()).fold(0.0, f32::max).to_bits();
        let source = SamplesBuffer::new(1, rate, data.to_vec()).track_position();
        self.sink.append(
            source.periodic_access(Duration::from_millis(80), move |source| {
                let millis = ((start + source.get_pos().as_secs_f64()) * 1000.) as u64;
                position.store((millis << 32) | u64::from(peak), Ordering::Relaxed);
            }),
        );
    }

    fn wait(&mut self, control: &Control, limit: usize, emit: &impl Fn(Event)) -> Result<()> {
        while self.sink.len() >= limit || self.sink.is_paused() {
            ensure!(!control.stopped(), "Stopped");
            ensure!(
                !self.failed.load(Ordering::Acquire),
                "Audio device disconnected"
            );
            let position = self.position.load(Ordering::Relaxed);
            if position != self.reported && !self.sink.is_paused() {
                self.reported = position;
                emit(Event::Audio {
                    seconds: (position >> 32) as f64 / 1000.,
                    level: f32::from_bits(position as u32),
                });
            }
            thread::sleep(Duration::from_millis(12));
        }
        ensure!(!control.stopped(), "Stopped");
        Ok(())
    }
}

enum Destination {
    File(Export),
    Device(Player),
}

struct Output {
    destination: Destination,
    tempo: Option<SonicStream>,
    rate: u32,
    seconds: f64,
    last_update: Option<Instant>,
}

impl Output {
    fn new(req: &Request, rate: u32) -> Result<Self> {
        let destination = match &req.output {
            Some(path) => Destination::File(Export::new(path, rate).context("Cannot create WAV")?),
            None => {
                Destination::Device(Player::open(&req.control).context("Cannot open audio output")?)
            }
        };
        let tempo = if req.speed == 100 {
            None
        } else {
            let mut stream = SonicStream::new(rate, 1)?;
            stream.set_speed(req.speed as f32 / 100.);
            Some(stream)
        };
        Ok(Self {
            destination,
            tempo,
            rate,
            seconds: 0.,
            last_update: None,
        })
    }

    fn push(&mut self, samples: &[f32], control: &Control, emit: &impl Fn(Event)) -> Result<()> {
        let converted;
        let data = if let Some(tempo) = &mut self.tempo {
            if samples.is_empty() {
                tempo.flush()
            } else {
                tempo.write_f32(samples)
            }
            converted = tempo.read_f32(tempo.available_frames());
            &converted[..]
        } else {
            samples
        };
        if data.is_empty() {
            return Ok(());
        }
        match &mut self.destination {
            Destination::File(file) => file.write(data)?,
            Destination::Device(p) => {
                // Bound lookahead so a paused reader cannot synthesize a whole book into RAM.
                p.wait(control, 6, emit)?;
                p.append(self.rate, self.seconds, data);
                if self.seconds == 0. {
                    emit(Event::Audio {
                        seconds: 0.,
                        level: 0.,
                    });
                }
            }
        }
        self.seconds += data.len() as f64 / self.rate as f64;
        if matches!(self.destination, Destination::File(_))
            && self
                .last_update
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(75))
        {
            self.last_update = Some(Instant::now());
            let level = data.iter().map(|v| v.abs()).fold(0.0, f32::max);
            emit(Event::Audio {
                seconds: self.seconds,
                level,
            });
        }
        Ok(())
    }
}

pub fn run(engine: &mut Engine, req: &Request, emit: impl Fn(Event)) -> Result<f64> {
    ensure!(!req.text.trim().is_empty(), "Enter some text first");
    ensure!(
        req.text.len() <= MAX_BYTES,
        "Text exceeds 128 KiB. Read a shorter section"
    );
    ensure!(
        (50..=250).contains(&req.speed),
        "Speed must be 50 to 250 percent"
    );
    if let Some(path) = &req.output {
        ensure!(
            !path.try_exists()?,
            "File already exists. Choose a new filename"
        );
    }
    let mut out = None;
    engine.speak(
        req.model,
        req.voice,
        req.text.trim(),
        |s| emit(Event::Status(s.into())),
        |rate, samples| {
            if samples.is_empty() {
                return Ok(());
            }
            if out.is_none() {
                out = Some(Output::new(req, rate)?)
            }
            let output = out.as_mut().unwrap();
            ensure!(rate == output.rate, "Sample rate changed during speech");
            output.push(samples, &req.control, &emit)
        },
        || req.control.stopped(),
    )?;
    let mut out = out.context("No speech generated")?;
    out.push(&[], &req.control, &emit)?;
    ensure!(!req.control.stopped(), "Stopped");
    ensure!(out.seconds > 0., "Empty audio");
    match out.destination {
        Destination::File(file) => file.finish()?,
        Destination::Device(mut p) => {
            p.wait(&req.control, 1, &emit)?;
            // Let the audio device consume its last submitted hardware buffer.
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(out.seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_is_atomic_and_does_not_overwrite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("reading.wav");
        let mut export = Export::new(&path, 24000)?;
        export.write(&[-2., 0., 2.])?;
        assert!(!path.exists());
        export.finish()?;
        let mut wav = hound::WavReader::open(&path)?;
        assert_eq!(wav.spec().sample_rate, 24000);
        assert_eq!(
            wav.samples::<i16>().collect::<Result<Vec<_>, _>>()?,
            [-32767, 0, 32767]
        );
        assert!(Export::new(&path, 24000).is_err());
        Ok(())
    }

    #[test]
    fn pause_resume_stop_control_the_live_sink() {
        let control = Control::default();
        let (sink, _source) = Sink::new();
        assert!(control.sink.set(Arc::new(sink)).is_ok());
        assert_eq!(control.toggle(), Some(true));
        assert_eq!(control.toggle(), Some(false));
        control.stop();
        assert!(control.stopped());
    }
}
