//! One streaming path for the CLI, desktop player, and atomic WAV exports.
use crate::{
    engine::{Cursor, Engine, Reading},
    prepare::Dictionary,
};
use anyhow::{Context, Result, ensure};
use libsonic::SonicStream;
use rodio::{OutputStream, OutputStreamBuilder, Sink, Source, buffer::SamplesBuffer};
use std::{
    cell::Cell,
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const TOO_LONG: &str = "Text exceeds 2 MiB. Read a shorter section.";

#[derive(Default)]
pub struct Control {
    stopped: AtomicBool,
    sink: OnceLock<Arc<Sink>>,
    pub seek: Seek,
    pub dictionary: OnceLock<Arc<Dictionary>>,
    pub initial: OnceLock<Cursor>,
    position: Arc<AtomicU64>,
    pub speed: AtomicU16,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Seek {
    pub cursor: Cursor,
    pub offset: f64,
    pub paused: bool,
}

impl Control {
    pub fn rendered_ms(&self) -> u64 {
        self.position.load(Ordering::Relaxed) >> 32
    }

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
    Highlight(Cursor, crate::engine::Highlight),
    Status(String),
    Language(String),
    Audio {
        seconds: f64,
        level: f32,
    },
    Phrase {
        seconds: f64,
        cursor: Cursor,
        speed: u16,
    },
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
        // The RIFF size field includes 36 bytes of headers plus mono PCM16.
        ensure!(
            self.wav.len() as usize + data.len() <= (u32::MAX as usize - 36) / 2,
            "WAV exceeds 4 GiB. Export shorter sections separately."
        );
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
    lookahead: f64,
}

fn next_lookahead(target: f64, buffered: f64) -> f64 {
    if buffered < 0.10 {
        (target + 0.15).min(1.5)
    } else if buffered >= target {
        (target - 0.005).max(0.45)
    } else {
        target
    }
}

fn metered_source(
    rate: u32,
    start: f64,
    data: &[f32],
    position: Arc<AtomicU64>,
) -> impl Source<Item = f32> + Send + 'static + use<> {
    const PERIOD_MS: u32 = 60;
    // Match rodio's mono periodic_access stride, including rounding at odd rates.
    let stride = (rate * PERIOD_MS / 1000).max(1) as usize;
    let mut levels = data
        .chunks(stride)
        .map(|window| {
            let peak = window.iter().map(|x| x.abs()).fold(0.0, f32::max);
            peak.min(1.).sqrt().to_bits()
        })
        .collect::<Vec<_>>()
        .into_iter();

    // The callback runs before the first sample of each window, possibly also at EOF.
    let source = SamplesBuffer::new(1, rate, data.to_vec()).track_position();
    source.periodic_access(Duration::from_millis(PERIOD_MS.into()), move |source| {
        if let Some(level) = levels.next() {
            let millis = ((start + source.get_pos().as_secs_f64()) * 1000.) as u64;
            position.store((millis << 32) | u64::from(level), Ordering::Relaxed);
        }
    })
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
        if control.seek.paused {
            sink.pause();
        }
        control
            .sink
            .set(sink.clone())
            .ok()
            .context("Playback already started")?;
        Ok(Self {
            sink,
            _stream: stream,
            failed,
            position: control.position.clone(),
            reported: 0,
            lookahead: 0.45,
        })
    }

    fn append(&self, rate: u32, start: f64, data: &[f32]) {
        self.sink
            .append(metered_source(rate, start, data, self.position.clone()));
    }

    fn report(&mut self, emit: &impl Fn(Event)) -> Result<()> {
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
        Ok(())
    }

    // None drains the sink. Otherwise throttle by seconds rather than block count:
    // the model's PCM blocks can vary in size, especially after a tempo change.
    fn wait(
        &mut self,
        control: &Control,
        queued: Option<f64>,
        emit: &impl Fn(Event),
    ) -> Result<()> {
        let mut last_progress = Instant::now();
        let mut adjust = true;
        loop {
            ensure!(!control.stopped(), "Stopped");
            let previous = self.reported;
            self.report(emit)?;
            let paused = self.sink.is_paused();
            let seconds = (self.reported >> 32) as f64 / 1000.;
            if paused || previous != self.reported {
                last_progress = Instant::now();
            }
            if !paused {
                if let Some(end) = queued {
                    let buffered = if self.sink.empty() { 0. } else { end - seconds };
                    if adjust && end > 0.45 {
                        self.lookahead = next_lookahead(self.lookahead, buffered);
                        adjust = false;
                    }
                    if buffered < self.lookahead && self.sink.len() < 24 {
                        return Ok(());
                    }
                } else if self.sink.empty() {
                    return Ok(());
                }
                ensure!(
                    last_progress.elapsed() < Duration::from_secs(5),
                    "Audio device stalled. Check your output and retry"
                );
            }
            thread::sleep(Duration::from_millis(12));
        }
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
    skip: usize,
    started: bool,
    speed: u16,
}

impl Output {
    fn tempo(rate: u32, speed: u16) -> Result<Option<SonicStream>> {
        if speed == 100 {
            return Ok(None);
        }
        let mut stream = SonicStream::new(rate, 1)?;
        stream.set_speed(speed as f32 / 100.);
        Ok(Some(stream))
    }

    fn new(req: &Request, rate: u32) -> Result<Self> {
        let destination = match &req.output {
            Some(path) => Destination::File(Export::new(path, rate).context("Cannot create WAV")?),
            None => {
                Destination::Device(Player::open(&req.control).context("Cannot open audio output")?)
            }
        };
        Ok(Self {
            destination,
            tempo: Self::tempo(rate, req.speed)?,
            rate,
            seconds: 0.,
            last_update: None,
            skip: (req.control.seek.offset * f64::from(rate)).floor() as usize,
            started: false,
            speed: req.speed,
        })
    }

    fn phrase(&mut self, cursor: Cursor, control: &Control, emit: &impl Fn(Event)) -> Result<()> {
        // A fresh tempo stream per phrase makes its output reconstructible on seek.
        if self.started {
            if self.tempo.is_some() {
                self.push(&[], control, emit)?;
            }
            self.speed = control.speed.load(Ordering::Relaxed);
            self.skip = 0;
            self.tempo = Self::tempo(self.rate, self.speed)?;
        }
        self.started = true;
        emit(Event::Phrase {
            seconds: self.seconds,
            cursor,
            speed: self.speed,
        });
        Ok(())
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
        let skipped = self.skip.min(data.len());
        self.skip -= skipped;
        let data = &data[skipped..];
        if data.is_empty() {
            return Ok(());
        }
        match &mut self.destination {
            Destination::File(file) => file.write(data)?,
            Destination::Device(p) => {
                // Bound lookahead so a paused reader cannot synthesize a whole book into RAM.
                if self.seconds == 0. && control.seek.paused {
                    emit(Event::Audio {
                        seconds: 0.,
                        level: 0.,
                    });
                }
                p.wait(control, Some(self.seconds), emit)?;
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
    ensure!(req.text.len() <= MAX_BYTES, TOO_LONG);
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
    let mut out: Option<Output> = None;
    let marker = Cell::new(None);
    let _ = req
        .control
        .speed
        .compare_exchange(0, req.speed, Ordering::Relaxed, Ordering::Relaxed);
    engine.speak(
        req.model,
        req.voice,
        Reading {
            text: req.text.trim(),
            start: req
                .control
                .initial
                .get()
                .copied()
                .unwrap_or(req.control.seek.cursor),
            dictionary: req.control.dictionary.get().map(Arc::as_ref),
        },
        |message| match message {
            crate::engine::Message::Status(s) => emit(Event::Status(s.into())),
            crate::engine::Message::Language(s) => emit(Event::Language(s.into())),
            crate::engine::Message::Highlight(cursor, range) => {
                emit(Event::Highlight(cursor, range))
            }
            crate::engine::Message::Phrase(cursor) => marker.set(Some(cursor)),
        },
        |rate, samples| {
            if samples.is_empty() {
                if let Some(output) = &mut out
                    && let Destination::Device(player) = &mut output.destination
                {
                    // Nothing to enqueue yet. Throttling here delays the next phrase.
                    player.report(&emit)?;
                }
                return Ok(());
            }
            if out.is_none() {
                out = Some(Output::new(req, rate)?)
            }
            let output = out.as_mut().unwrap();
            ensure!(rate == output.rate, "Sample rate changed during speech");
            if let Some(cursor) = marker.take() {
                output.phrase(cursor, &req.control, &emit)?;
            }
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
            p.wait(&req.control, None, &emit)?;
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
    fn tracked_and_exported_speech_share_the_same_phrase_plan() -> Result<()> {
        let text = "First sentence. A second one!\n\nAnd a third.";
        let script = crate::engine::Transcript::new(text, &Dictionary::default(), || false);
        assert_eq!(script.len(), 3);
        if std::env::var_os("VOXLY_TEST_PHONON").is_none() {
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let mut engine = Engine::default();
        for tracked in [false, true] {
            let control = Control::default();
            if tracked {
                let _ = control.dictionary.set(Arc::default());
            }
            let request = Request {
                text: text.to_owned(),
                model: 0,
                voice: 0,
                speed: 140,
                output: Some(dir.path().join(format!("{tracked}.wav"))),
                control: Arc::new(control),
            };
            let index = Cell::new(0);
            let cues = Cell::new(0);
            run(&mut engine, &request, |event| match event {
                Event::Phrase { cursor, speed, .. } => {
                    assert_eq!(cursor, script.row(index.get()).unwrap().0);
                    assert_eq!(speed, 140);
                    index.set(index.get() + 1);
                }
                Event::Highlight(_, mark) => {
                    assert_ne!(mark.word(0.), mark.word(mark.duration));
                    cues.set(cues.get() + 1);
                }
                _ => (),
            })?;
            assert_eq!(index.get(), script.len());
            assert_eq!(cues.get(), if tracked { 3 } else { 0 });
        }
        Ok(())
    }

    #[test]
    fn seek_preserves_the_audio_suffix_across_speed_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let real = std::env::var_os("VOXLY_TEST_PHONON").is_some();
        let mut engine = Engine::default();
        let mut render = |name: &str, seek: Seek, speed: u16| -> Result<_> {
            let path = dir.path().join(name);
            let control = Control {
                seek,
                ..Default::default()
            };
            let _ = control.dictionary.set(Arc::default());
            control.speed.store(140, Ordering::Relaxed);
            let req = Request {
                model:0, voice:0, output:Some(path.clone()), speed, control:Arc::new(control),
                text:"We begin with a short introduction.\n\nThe train is leaving in five minutes. Please collect your belongings and proceed to the nearest exit.\n\nThis is the final paragraph.".into(),
            };
            let marks = std::cell::RefCell::new(Vec::new());
            let emit = |event| {
                if let Event::Phrase {
                    seconds,
                    cursor,
                    speed,
                } = event
                {
                    marks.borrow_mut().push((cursor, seconds, speed));
                }
            };
            if real {
                run(&mut engine, &req, emit)?;
            } else {
                let mut out = Output::new(&req, 24000)?;
                for i in seek.cursor.paragraph..3 {
                    out.phrase(Cursor::at_paragraph(i), &req.control, &emit)?;
                    for k in 0..50 {
                        let pcm = (0..960)
                            .map(|j| ((j + 960 * k + i) as f32 * 0.043).sin() * 0.5)
                            .collect::<Vec<_>>();
                        out.push(&pcm, &req.control, &emit)?;
                    }
                }
                out.push(&[], &req.control, &emit)?;
                let Destination::File(file) = out.destination else {
                    unreachable!()
                };
                file.finish()?;
            }
            let pcm = hound::WavReader::open(path)?
                .into_samples::<i16>()
                .collect::<Result<Vec<_>, _>>()?;
            Ok((marks.into_inner(), pcm))
        };
        let (marks, whole) = render("all.wav", Seek::default(), 100)?;
        assert!(marks.len() >= 3);
        let (cursor, start, speed) = marks[1];
        assert_eq!(speed, 140);
        assert_eq!(cursor.paragraph, 1);
        let seek = Seek {
            cursor,
            offset: 0.5,
            paused: false,
        };
        let (remaining, tail) = render("tail.wav", seek, speed)?;
        assert_eq!(remaining.len() + 1, marks.len());
        let expected = &whole[(start * 24000.).round() as usize + 12000..];
        assert!(!expected.is_empty());
        assert_eq!(tail.len(), expected.len());
        assert!(tail == expected, "PCM differs from uninterrupted rendering");
        Ok(())
    }

    #[test]
    fn lookahead_recovers_from_starvation_and_stays_bounded() {
        let mut target = 0.45;
        for _ in 0..20 {
            target = next_lookahead(target, 0.02);
        }
        assert_eq!(target, 1.5);
        assert_eq!(next_lookahead(target, 0.4), target);
        for _ in 0..300 {
            target = next_lookahead(target, 1.6);
        }
        assert_eq!(target, 0.45);
    }

    #[test]
    fn meter_tracks_window_peaks_at_playback_time() {
        let mut data = vec![0.; 2881];
        data[1439] = -0.25;
        data[2880] = 1.5;
        let position = Arc::new(AtomicU64::new(0));
        let mut source = metered_source(24000, 2., &data, position.clone());
        for (i, sample) in data.into_iter().enumerate() {
            assert_eq!(source.next(), Some(sample));
            let packed = position.load(Ordering::Relaxed);
            let window = i / 1440;
            assert_eq!(packed >> 32, 2000 + 60 * window as u64);
            assert_eq!(f32::from_bits(packed as u32), [0.5, 0., 1.][window]);
        }
        assert_eq!(source.next(), None);
    }

    #[test]
    fn meter_does_not_publish_an_empty_window_at_eof() {
        let position = Arc::new(AtomicU64::new(0));
        let source = metered_source(1000, 1., &[0.25; 60], position.clone());
        assert_eq!(source.count(), 60);
        assert_eq!(position.load(Ordering::Relaxed) >> 32, 1000);
    }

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

#[cfg(test)]
mod properties {
    use super::*;
    use hegel::{TestCase, generators as gs};

    #[hegel::test]
    fn adaptive_buffer_stays_bounded_across_underruns(tc: TestCase) {
        let observations = tc.draw(
            gs::vecs(gs::integers::<u16>().max_value(3000))
                .min_size(1)
                .max_size(100),
        );
        let mut target = 0.45;
        for ms in observations {
            let buffered = f64::from(ms) / 1000.;
            let next = next_lookahead(target, buffered);
            assert!((0.45..=1.5).contains(&next));
            if buffered < 0.1 {
                assert!(next >= target);
            }
            if buffered >= target {
                assert!(next <= target);
            }
            target = next;
        }
    }

    #[hegel::test]
    fn meter_does_not_alter_samples_or_move_backwards(tc: TestCase) {
        let data: Vec<_> = tc
            .draw(gs::vecs(gs::integers::<i16>()).min_size(1).max_size(64))
            .into_iter()
            .map(|sample| f32::from(sample) / 32768.)
            .collect();
        let data = data.repeat(tc.draw(gs::integers::<usize>().min_value(1).max_value(128)));
        let rate = tc.draw(gs::sampled_from(vec![
            8000, 16000, 22050, 24000, 44100, 48000,
        ]));
        let position = Arc::new(AtomicU64::new(0));
        let mut source = metered_source(rate, 0., &data, position.clone());
        let mut last = 0;
        for (i, expected) in data.iter().enumerate() {
            assert_eq!(source.next(), Some(*expected));
            let packed = position.load(Ordering::Relaxed);
            let ms = packed >> 32;
            let time = i as u64 * 1000 / u64::from(rate);
            assert!((last..=time + 1).contains(&ms) && time <= ms + 61);
            assert!((0.0..=1.0).contains(&f32::from_bits(packed as u32)));
            last = ms;
        }
        assert_eq!(source.next(), None);
    }
}
