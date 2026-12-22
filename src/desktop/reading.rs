use super::{Control, Phase, Request, State, worker};
use crate::{
    audio::Seek,
    engine::{self, Cursor},
    prepare::Dictionary,
};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::Ordering},
};

#[derive(Clone, Copy)]
struct Marker {
    cursor: Cursor,
    seconds: f64,
    speed: u16,
}

pub(super) struct Book {
    pub script: engine::Transcript,
    pub visible: bool,
    pub follow: bool,
    pub highlights: BTreeMap<Cursor, engine::Highlight>,
    pub(super) text: String,
    model: usize,
    voice: usize,
    local: Option<PathBuf>,
    dictionary: Arc<Dictionary>,
    pub replay: Arc<Mutex<engine::Replay>>,
    pub paragraphs: usize,
    // The worker generates ahead. Only markers at or before the sink clock
    // can be used to resume. No audio or selected text is persisted.
    markers: Vec<Marker>,
    pub base: f64,
    sync: Option<SyncStats>,
}

#[derive(Default)]
struct SyncStats {
    updates: u64,
    lag_ms: u64,
    max_lag_ms: u64,
    max_step_ms: u64,
}

impl Drop for SyncStats {
    fn drop(&mut self) {
        if self.updates > 0 {
            eprintln!(
                "VOXLY_SYNC updates={} mean_lag_ms={:.1} max_lag_ms={} max_step_ms={}",
                self.updates,
                self.lag_ms as f64 / self.updates as f64,
                self.max_lag_ms,
                self.max_step_ms
            );
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Move {
    Sentence(usize),
    Previous,
    Next,
    Back,
    Resume,
}

impl Book {
    pub fn new(req: &Request, local: Option<PathBuf>, dictionary: Arc<Dictionary>) -> Self {
        let text = req.text.trim().replace("\r\n", "\n");
        Self {
            script: engine::Transcript::new(&text, &dictionary, || req.control.stopped()),
            visible: false,
            follow: true,
            highlights: BTreeMap::new(),
            paragraphs: engine::paragraphs(&text).count(),
            text,
            model: req.model,
            voice: req.voice,
            local,
            dictionary,
            replay: Arc::default(),
            markers: vec![Marker {
                cursor: Cursor::default(),
                seconds: 0.,
                speed: req.speed,
            }],
            base: 0.,
            sync: std::env::var_os("VOXLY_SYNC_METRICS")
                .filter(|v| v == "1")
                .map(|_| SyncStats::default()),
        }
    }

    pub fn mark(&mut self, cursor: Cursor, seconds: f64, speed: u16) {
        if self.markers.last().is_some_and(|m| m.cursor == cursor) {
            return;
        }
        self.markers.push(Marker {
            cursor,
            seconds: self.base + seconds,
            speed,
        });
    }

    fn index(&self, time: f64) -> usize {
        self.markers
            .partition_point(|m| m.seconds <= time)
            .saturating_sub(1)
    }

    pub fn paragraph(&self, time: f64) -> usize {
        self.cursor(time).paragraph
    }

    pub fn cursor(&self, time: f64) -> Cursor {
        self.markers[self.index(time)].cursor
    }

    pub fn current_line(&self, time: f64) -> usize {
        self.script
            .index(self.cursor(time))
            .min(self.script.len().saturating_sub(1))
    }

    pub fn word(&self, time: f64) -> Option<(&str, std::ops::Range<usize>)> {
        let marker = self.markers[self.index(time)];
        let highlight = self.highlights.get(&marker.cursor)?;
        let seconds = (time - marker.seconds) * f64::from(marker.speed) / 100.;
        Some((&highlight.text, highlight.word(seconds)))
    }

    // Played and decoded spans use their real clocks. Estimate only the skipped
    // prefix and unsynthesized tail, not a fixed duration per sentence.
    pub fn progress(&self, time: f64, speed: u16) -> (f32, f64) {
        let first = self.markers[0];
        let skipped = self.script.words_before(self.script.index(first.cursor));
        let elapsed = time + skipped as f64 * 6000. / (185. * f64::from(first.speed));
        let last = *self.markers.last().unwrap();
        let row = self.script.index(last.cursor);
        let total = self.script.words_before(self.script.len());
        let (end, words_left) = match self.highlights.get(&last.cursor) {
            Some(h) => (
                last.seconds + h.duration * 100. / f64::from(last.speed),
                total - self.script.words_before((row + 1).min(self.script.len()))
                    + h.trailing_words,
            ),
            None => (last.seconds, total - self.script.words_before(row)),
        };
        let remaining =
            (end - time).max(0.) + words_left as f64 * 6000. / (185. * f64::from(speed));
        (
            (elapsed / (elapsed + remaining).max(0.001)) as f32,
            remaining,
        )
    }

    pub(super) fn start_at(&mut self, line: usize) -> Option<Cursor> {
        let (cursor, _) = self.script.row(line)?;
        self.markers[0].cursor = cursor;
        Some(cursor)
    }

    fn seek(&mut self, action: Move, time: f64, speed: u16) -> Option<(Seek, u16)> {
        let mut seek = Seek::default();
        match action {
            Move::Previous | Move::Next | Move::Sentence(_) => {
                let paragraph = self.paragraph(time);
                seek.cursor = match action {
                    Move::Sentence(i) => self.script.row(i)?.0,
                    Move::Previous => Cursor::at_paragraph(paragraph.saturating_sub(1)),
                    Move::Next if paragraph + 1 < self.paragraphs => {
                        Cursor::at_paragraph(paragraph + 1)
                    }
                    _ => return None,
                };
                // Unheard paragraphs have no measured duration. Start a new
                // clock instead of inventing a timestamp for skipped audio.
                self.base = 0.;
                self.markers.clear();
                self.markers.push(Marker {
                    cursor: seek.cursor,
                    seconds: 0.,
                    speed,
                });
                Some((seek, speed))
            }
            Move::Back | Move::Resume => {
                let at = if matches!(action, Move::Back) {
                    (time - 15.).max(0.)
                } else {
                    time
                };
                let index = self.index(at);
                self.markers.truncate(index + 1);
                let marker = self.markers[index];
                self.base = at;
                seek.cursor = marker.cursor;
                seek.offset = (at - marker.seconds).max(0.);
                Some((seek, marker.speed))
            }
        }
    }
}

impl State {
    pub(super) fn reading(&self) -> Option<&Book> {
        self.book
            .as_ref()
            .filter(|book| self.active.is_some() && book.script.len() > 0)
    }

    pub(super) fn read_along(&self) -> bool {
        self.reading().is_some_and(|book| book.visible)
    }

    pub(super) fn toggle_read_along(&mut self) {
        if let Some(book) = self.book.as_mut() {
            book.visible = !book.visible;
            book.follow = true;
        }
    }

    pub(super) fn reveal_phrase(&self, tx: &mut rune::Tx) {
        if let Some(book) = self.reading()
            && book.visible
            && book.follow
            && !self.voices
            && !self.settings
            && !self.show_shelf
        {
            let row = format!("sentence-{}", book.current_line(self.elapsed));
            tx.scroll_center_highlight_in("transcript", row, "spoken");
        }
    }

    pub(super) fn advance(&mut self, event: super::Event, tx: &mut rune::Tx) {
        let before = self.elapsed;
        let starting = self.phase == Phase::Preparing;
        let audio = matches!(event, super::Event::Audio { .. });
        self.progress(event);
        if audio && let Some(book) = &mut self.book {
            if let (Some(stats), Some(control)) = (&mut book.sync, &self.active) {
                let lag = control
                    .rendered_ms()
                    .saturating_sub(((self.elapsed - book.base) * 1000.).round() as u64);
                stats.updates += 1;
                stats.lag_ms += lag;
                stats.max_lag_ms = stats.max_lag_ms.max(lag);
                stats.max_step_ms = stats
                    .max_step_ms
                    .max(((self.elapsed - before) * 1000.).round() as u64);
            }
            let current = book.cursor(self.elapsed);
            if starting || current != book.cursor(before) {
                // Keep only current and queued ranges, never an entire normalized book.
                book.highlights.retain(|cursor, _| *cursor >= current);
                self.reveal_phrase(tx);
            } else if book.follow
                && book.visible
                && !self.voices
                && !self.settings
                && !self.show_shelf
                && book.word(before) != book.word(self.elapsed)
            {
                tx.scroll_center_highlight_unless_visible_in(
                    "transcript",
                    format!("sentence-{}", book.current_line(self.elapsed)),
                    "spoken",
                );
            }
        }
    }

    pub(super) fn navigate(&mut self, action: Move) {
        let paused = self.phase == Phase::Paused
            || (self.phase == Phase::Preparing
                && self.active.as_ref().is_some_and(|c| c.seek.paused));
        let Some(book) = self.book.as_mut() else {
            return;
        };
        let Some((mut seek, speed)) = book.seek(action, self.elapsed, self.prefs.speed) else {
            return;
        };
        book.follow = true;
        book.highlights.clear();
        seek.paused = paused;
        let mut control = Control::default();
        control.seek = seek;
        let _ = control.dictionary.set(book.dictionary.clone());
        control.speed.store(self.prefs.speed, Ordering::Relaxed);
        let job = worker::Job {
            request: Request {
                text: book.text.clone(),
                model: book.model,
                voice: book.voice,
                speed,
                output: None,
                control: Arc::new(control),
            },
            local: book.local.clone(),
            capture: None,
            track: false,
            clean: false,
            sentence: 0,
            replay: Some(book.replay.clone()),
        };
        self.elapsed = book.base;
        self.stop();
        self.enqueue(job);
    }

    pub(super) fn forget(&mut self) {
        if self.active.is_none() {
            self.book = None;
            self.reset_message();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{audio::Event, desktop::view, platform::Action};
    use hegel::{TestCase, generators as gs};
    use std::sync::mpsc;

    fn reading() -> (State, mpsc::Receiver<worker::Job>) {
        let (sender, jobs) = mpsc::channel();
        let mut s = State {
            sender: Some(sender),
            editor: rune::TextEdit::new("Private draft"),
            ..Default::default()
        };
        s.action(Action::Selection);
        let mut req = jobs.try_recv().unwrap().request;
        req.text = "One.\r\n\r\nTwo.\n\n\n\nThree.".into();
        s.book = Some(Book::new(&req, None, Arc::default()));
        s.progress(Event::Audio {
            seconds: 0.,
            level: 0.,
        });
        (s, jobs)
    }

    #[hegel::test]
    fn recovery_follows_rendered_audio_not_prepared_audio(tc: TestCase) {
        let (mut s, jobs) = reading();
        let now = tc.draw(gs::integers::<u32>().max_value(39_999)) as f64 / 1000.;
        let backwards = tc.draw(gs::booleans());
        let book = s.book.as_mut().unwrap();
        book.mark(Cursor::at_paragraph(1), 10., 130);
        book.mark(Cursor::at_paragraph(2), 30., 150);
        s.progress(Event::Audio {
            seconds: now,
            level: 0.5,
        });
        let old = s.active.clone().unwrap();
        s.finish(Err(anyhow::anyhow!("device lost")));
        assert!(s.error && jobs.try_recv().is_err());
        if backwards {
            s.navigate(Move::Back)
        } else {
            s.action(Action::Toggle)
        }
        let expected = if backwards { (now - 15.).max(0.) } else { now };
        let index = usize::from(expected >= 10.) + usize::from(expected >= 30.);
        let job = jobs.try_recv().unwrap();
        assert!(!s.current(&old) && s.current(&job.request.control));
        assert_eq!(job.request.control.seek.cursor, Cursor::at_paragraph(index));
        assert_eq!(
            job.request.control.seek.offset,
            expected - [0., 10., 30.][index]
        );
        assert_eq!(job.request.speed, [100, 130, 150][index]);
        assert!(job.capture.is_none() && job.request.output.is_none());
        assert!(job.request.text.starts_with("One.\n\nTwo."));
        assert_eq!(s.editor.text, "Private draft");
        assert_eq!(s.elapsed, expected);
        assert!(!s.error);
    }

    #[test]
    fn repeated_seek_stays_paused_and_never_runs_past_the_end() {
        let (mut s, jobs) = reading();
        s.phase = Phase::Paused;
        for target in [1, 2] {
            s.navigate(Move::Next);
            let control = jobs.try_recv().unwrap().request.control;
            assert!(control.seek.paused);
            assert_eq!(control.seek.cursor.paragraph, target);
        }
        s.navigate(Move::Next);
        assert!(jobs.try_recv().is_err());
        s.progress(Event::Audio {
            seconds: 0.,
            level: 0.,
        });
        assert!(s.phase == Phase::Paused);
        s.navigate(Move::Previous);
        assert_eq!(
            jobs.try_recv()
                .unwrap()
                .request
                .control
                .seek
                .cursor
                .paragraph,
            1
        );
        s.finish(Ok(5.));
        assert!(s.book.is_none());
    }

    #[test]
    fn time_remaining_tracks_speed_and_skipped_text() {
        let (mut s, _jobs) = reading();
        let b = s.book.as_mut().unwrap();
        let (start, seconds) = b.progress(0., 100);
        assert_eq!(start, 0.);
        assert_eq!(b.progress(0., 200).1, seconds / 2.);
        assert_eq!(b.start_at(1), Some(Cursor::at_paragraph(1)));
        let (fraction, left) = b.progress(0., 100);
        assert!((fraction - 1. / 3.).abs() < 0.001 && left < seconds);
        assert!(b.start_at(99).is_none());
    }

    #[test]
    fn read_along_seeks_within_a_paragraph_without_replacing_the_draft() {
        let (mut s, jobs) = reading();
        let book = s.book.as_mut().unwrap();
        book.text = "One. Two. Three. ".repeat(100);
        book.script = engine::Transcript::new(&book.text, &book.dictionary, || false);
        let target = book.script.row(1).unwrap().0;
        let last = book.script.row(299).unwrap().0;
        s.phase = Phase::Paused;
        let mut ui = rune::Runtime::new(s, view::reader, (600., 530.), rune::Env::new(false, 2.));
        ui.frame(0.);
        assert!(ui.find("transcript").is_none());
        ui.click("read-along");
        assert!(ui.find("text").is_none());
        ui.click("sentence-1");
        let job = jobs.try_recv().unwrap();
        assert_eq!(job.request.control.seek.cursor, target);
        assert!(job.request.control.seek.paused && job.capture.is_none());
        ui.click("follow");
        ui.update(move |s, tx| {
            s.advance(
                Event::Phrase {
                    seconds: 5.,
                    cursor: last,
                    speed: 100,
                },
                tx,
            );
            assert_eq!(s.reading().unwrap().current_line(4.99), 1);
            s.advance(
                Event::Audio {
                    seconds: 5.,
                    level: 0.,
                },
                tx,
            );
        });
        ui.frame(0.016);
        assert_eq!(
            ui.state.reading().unwrap().current_line(ui.state.elapsed),
            299
        );
        assert!(ui.find("sentence-299").is_none());
        ui.click("follow");
        ui.settle_all();
        ui.frame(0.016);
        assert!(ui.find("sentence-299").is_some());
        ui.click("read-along");
        assert_eq!(ui.state.editor.text, "Private draft");
        assert!(ui.find("text").is_some());
    }

    #[test]
    fn compact_player_can_seek_resume_and_forget_without_recapture() {
        let (s, jobs) = reading();
        let mut ui = rune::Runtime::new(
            s,
            view::reader,
            (600., 530.),
            rune::Env {
                system_dark: true,
                scale: 1.,
            },
        );
        ui.frame(0.);
        ui.click("next");
        assert_eq!(
            jobs.try_recv()
                .unwrap()
                .request
                .control
                .seek
                .cursor
                .paragraph,
            1
        );
        ui.state.progress(Event::Audio {
            seconds: 1.5,
            level: 0.1,
        });
        ui.frame(0.016);
        ui.click("stop");
        ui.frame(0.032);
        ui.click("continue");
        let job = jobs.try_recv().unwrap();
        assert_eq!(job.request.control.seek.offset, 1.5);
        assert!(job.capture.is_none());
        ui.state.stop();
        ui.frame(0.048);
        ui.click("forget");
        ui.state.action(Action::Toggle);
        assert!(ui.state.book.is_none() && jobs.try_recv().is_err());
    }
}
