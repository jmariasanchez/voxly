use super::{Control, Phase, Request, State, worker};
use crate::{
    audio::Seek,
    engine::{self, Cursor},
    prepare::Dictionary,
};
use std::{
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
    text: String,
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
}

#[derive(Clone, Copy)]
pub(super) enum Move {
    Previous,
    Next,
    Back,
    Resume,
}

impl Book {
    pub fn new(req: &Request, local: Option<PathBuf>, dictionary: Arc<Dictionary>) -> Self {
        let text = req.text.trim().replace("\r\n", "\n");
        Self {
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
        self.markers[self.index(time)].cursor.paragraph
    }

    fn seek(&mut self, action: Move, time: f64, speed: u16) -> Option<(Seek, u16)> {
        let mut seek = Seek::default();
        match action {
            Move::Previous | Move::Next => {
                let paragraph = self.paragraph(time);
                let target = if matches!(action, Move::Next) {
                    if paragraph + 1 >= self.paragraphs {
                        return None;
                    }
                    paragraph + 1
                } else {
                    paragraph.saturating_sub(1)
                };
                seek.cursor = Cursor::at_paragraph(target);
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
