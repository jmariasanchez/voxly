use super::State;
use crate::audio::MAX_BYTES;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufWriter, ErrorKind, Read, Write},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

const ITEMS: usize = 32;
const TOTAL: usize = MAX_BYTES * 4;
const MARKS: usize = 16;
// JSON can escape one input byte as six bytes, plus bounded metadata.
const FILE_LIMIT: usize = TOTAL * 6 + 65536;

#[derive(Serialize, Deserialize)]
pub(super) struct Saved {
    pub text: String,
    pub resume: usize,
    pub marks: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Shelf {
    path: Option<PathBuf>,
    pub saved: Vec<Saved>,
    pub queue: VecDeque<String>,
    pub advancing: bool,
    deadline: Option<Instant>,
    alarm: Option<mpsc::Sender<()>>,
    last_check: Option<Instant>,
}

fn fits<'a>(mut texts: impl ExactSizeIterator<Item = &'a str>, text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= MAX_BYTES
        && texts.len() < ITEMS
        && texts
            .try_fold(text.len(), |n, t| n.checked_add(t.len()))
            .is_some_and(|n| n <= TOTAL)
}

impl Shelf {
    pub(super) fn load() -> Result<Self> {
        Self::open(
            dirs::data_local_dir()
                .context("No local data directory")?
                .join("voxly/shelf.json"),
        )
    }

    fn open(path: PathBuf) -> Result<Self> {
        let saved: Vec<Saved> = match File::open(crate::storage::readable(&path)?) {
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            file => {
                let mut bytes = Vec::new();
                file?.take(FILE_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
                ensure!(bytes.len() <= FILE_LIMIT, "Shelf file too large");
                serde_json::from_slice(&bytes)?
            }
        };
        for (i, b) in saved.iter().enumerate() {
            ensure!(
                fits(saved[..i].iter().map(|x| x.text.as_str()), &b.text)
                    && b.marks.len() <= MARKS
                    && b.resume < b.text.len()
                    && b.marks.iter().all(|&n| n < b.text.len()),
                "Invalid shelf entry"
            );
        }
        Ok(Self {
            path: Some(path),
            saved,
            ..Self::default()
        })
    }

    fn write(&self) -> Result<()> {
        let path = self.path.as_ref().context("Shelf unavailable")?;
        let dir = path.parent().context("Missing shelf directory")?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        {
            let mut buf = BufWriter::new(&mut file);
            serde_json::to_writer(&mut buf, &self.saved)?;
            buf.flush()?;
        }
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    fn save(&mut self, text: String, mark: Option<usize>) -> Result<()> {
        if let Some(i) = self.saved.iter().position(|b| b.text == text) {
            let Some(line) = mark else { return Ok(()) };
            let b = &mut self.saved[i];
            if b.marks.contains(&line) {
                return Ok(());
            }
            ensure!(b.marks.len() < MARKS, "Remove a bookmark first");
            b.marks.push(line);
            if let Err(e) = self.write() {
                self.saved[i].marks.pop();
                return Err(e);
            }
        } else {
            ensure!(
                fits(self.saved.iter().map(|b| b.text.as_str()), &text),
                "Shelf full or invalid text (32 books, 8 MB total)"
            );
            self.saved.push(Saved {
                text,
                resume: mark.unwrap_or(0),
                marks: mark.into_iter().collect(),
            });
            if let Err(e) = self.write() {
                self.saved.pop();
                return Err(e);
            }
        }
        Ok(())
    }

    fn progress(&mut self, text: &str, line: usize) -> Result<()> {
        if let Some(i) = self
            .saved
            .iter()
            .position(|b| b.text == text && b.resume != line)
        {
            let old = std::mem::replace(&mut self.saved[i].resume, line);
            if let Err(e) = self.write() {
                self.saved[i].resume = old;
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn remaining(&self) -> Option<u64> {
        self.deadline.map(|d| {
            d.saturating_duration_since(Instant::now())
                .as_secs()
                .div_ceil(60)
        })
    }
}

impl State {
    fn draft_for_shelf(&mut self) -> Option<String> {
        let text = self.editor.text.trim().replace("\r\n", "\n");
        if text.is_empty() {
            return None;
        }
        match crate::documents::for_reading(text, self.prefs.clean) {
            Ok(text) => Some(text),
            Err(e) => {
                self.problem(e.to_string());
                None
            }
        }
    }

    pub(super) fn queue_editor(&mut self) {
        let Some(text) = self.draft_for_shelf() else {
            return;
        };
        if fits(self.shelf.queue.iter().map(String::as_str), &text) {
            self.shelf.queue.push_back(text);
        } else {
            self.problem("Queue full or invalid text (32 items, 8 MB total).".into());
        }
    }

    pub(super) fn play_queue(&mut self) {
        if self.export && self.active.is_some() {
            return;
        }
        if let Some(text) = self.shelf.queue.pop_front() {
            let line = self
                .shelf
                .saved
                .iter()
                .find(|b| b.text == text)
                .map_or(0, |b| b.resume);
            self.start_saved(text, line);
            self.shelf.advancing = self.active.is_some();
        }
    }

    pub(super) fn play_saved(&mut self, i: usize, line: Option<usize>) {
        if self.export && self.active.is_some() {
            return;
        }
        if let Some(b) = self.shelf.saved.get(i) {
            self.shelf.advancing = false;
            self.start_saved(b.text.clone(), line.unwrap_or(b.resume));
        }
    }

    pub(super) fn can_bookmark(&self) -> bool {
        matches!(self.source, "Reader" | "Library")
            && self.book.as_ref().is_some_and(|b| b.script.len() > 0)
    }

    pub(super) fn save_book(&mut self, bookmark: bool) {
        let (text, line) = if bookmark {
            if !self.can_bookmark() {
                return;
            }
            let b = self.book.as_ref().unwrap();
            (b.text.clone(), Some(b.current_line(self.elapsed)))
        } else {
            let Some(text) = self.draft_for_shelf() else {
                return;
            };
            (text, None)
        };
        if let Err(e) = self.shelf.save(text, line) {
            self.problem(format!("Cannot save book: {e}"));
        }
    }

    pub(super) fn forget_saved(&mut self, i: usize, mark: Option<usize>) {
        let Some(b) = self.shelf.saved.get_mut(i) else {
            return;
        };
        let result = if let Some(line) = mark {
            let Some(j) = b.marks.iter().position(|&m| m == line) else {
                return;
            };
            b.marks.remove(j);
            self.shelf
                .write()
                .inspect_err(|_| self.shelf.saved[i].marks.insert(j, line))
        } else {
            let old = self.shelf.saved.remove(i);
            self.shelf
                .write()
                .inspect_err(|_| self.shelf.saved.insert(i, old))
        };
        if let Err(e) = result {
            self.problem(format!("Cannot update shelf: {e}"));
        }
    }

    fn record_position(&mut self, finished: bool) {
        if self.can_bookmark()
            && let Some(b) = &self.book
        {
            let line = if finished {
                0
            } else {
                b.current_line(self.elapsed)
            };
            if let Err(e) = self.shelf.progress(&b.text, line) {
                self.problem(format!("Cannot save reading position: {e}"));
            }
        }
    }

    pub(super) fn shelf_checkpoint(&mut self) {
        self.record_position(false);
    }

    pub(super) fn shelf_interrupt(&mut self) {
        self.shelf_checkpoint();
        self.shelf.advancing = false;
    }

    pub(super) fn shelf_finished(&mut self) {
        self.record_position(true);
        if std::mem::take(&mut self.shelf.advancing)
            && self.source == "Library"
            && !self.expire_sleep()
            && !self.shelf.queue.is_empty()
        {
            // The next dispatch stops its predecessor. Never checkpoint a finished book again.
            self.book = None;
            self.play_queue();
        }
    }

    pub(super) fn sleep_minutes(&mut self, minutes: u64) {
        // Dropping the sender cancels the previous sleeper without waiting for its deadline.
        self.shelf.alarm = None;
        self.shelf.deadline = None;
        if minutes == 0 {
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(minutes * 60);
        self.shelf.deadline = Some(deadline);
        if let Some(app) = self.handle.clone() {
            let (tx, rx) = mpsc::channel();
            self.shelf.alarm = Some(tx);
            std::thread::spawn(move || {
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if !matches!(
                        rx.recv_timeout(left.min(Duration::from_secs(60))),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                    let done = Instant::now() >= deadline;
                    app.update(|s, _| {
                        s.shelf_tick();
                    });
                    if done {
                        break;
                    }
                }
            });
        }
    }

    fn expire_sleep(&mut self) -> bool {
        if self.shelf.deadline.is_none_or(|d| d > Instant::now()) {
            return false;
        }
        self.sleep_minutes(0);
        self.shelf.advancing = false;
        if !self.export && self.active.is_some() {
            self.stop();
        }
        true
    }

    pub(super) fn shelf_tick(&mut self) -> bool {
        if self.expire_sleep() {
            return true;
        }
        if self.active.is_some()
            && !self.shelf.saved.is_empty()
            && self
                .shelf
                .last_check
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            self.shelf.last_check = Some(Instant::now());
            self.shelf_checkpoint();
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{ITEMS, MAX_BYTES, Shelf, State};
    use crate::desktop::{Book, Control};
    use std::{
        fs,
        sync::{Arc, mpsc},
        time::Instant,
    };

    #[test]
    fn empty_draft_actions_do_not_report_a_full_library() {
        let mut s = State {
            editor: rune::TextEdit::new("  \n"),
            ..Default::default()
        };
        s.queue_editor();
        s.save_book(false);
        assert!(s.shelf.queue.is_empty() && s.shelf.saved.is_empty());
        assert!(!s.error);
    }

    #[test]
    fn compact_library_plays_clean_snapshots_and_advances_without_editing_the_draft() {
        let (sender, jobs) = mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let mut s = State {
            shelf: Shelf::open(dir.path().join("shelf.json")).unwrap(),
            sender: Some(sender),
            editor: rune::TextEdit::new("Skip to content\nMy article."),
            ..Default::default()
        };
        s.prefs.clean = true;
        let mut ui = rune::Runtime::new(
            s,
            super::super::view::reader,
            (600., 530.),
            rune::Env::new(false, 1.),
        );
        ui.click("library");
        ui.click("sleep-15");
        assert_eq!(ui.state.shelf.remaining(), Some(15));
        ui.click("queue-draft");
        ui.click("queue-draft");
        ui.click("play-queue");
        let first = jobs.try_recv().unwrap();
        assert_eq!(first.request.text, "My article.");
        assert!(!first.clean && first.capture.is_none());
        ui.state.book = Some(Book::new(&first.request, None, Arc::default()));
        ui.state.finish(Ok(2.));
        let second = jobs.try_recv().unwrap();
        assert!(ui.state.current(&second.request.control));
        assert_eq!(ui.state.editor.text, "Skip to content\nMy article.");
        assert!(ui.state.shelf.saved.is_empty());
    }

    #[test]
    fn restart_retains_only_opted_in_books_and_forget_is_durable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shelf.json");
        let mut s = State {
            shelf: Shelf::open(path.clone()).unwrap(),
            editor: rune::TextEdit::new("Private draft"),
            ..Default::default()
        };
        s.queue_editor();
        s.shelf.progress("Private draft", 1).unwrap();
        assert!(!path.exists());
        s.shelf.save("One. Two.".into(), Some(1)).unwrap();
        s.shelf.save("Other book".into(), None).unwrap();
        s.shelf.progress("Other book", 3).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("Private draft"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        s.shelf = Shelf::open(path.clone()).unwrap();
        assert!(s.shelf.queue.is_empty() && !s.shelf.advancing && s.active.is_none());
        assert_eq!(s.shelf.saved[0].marks, [1]);
        assert_eq!(s.shelf.saved[0].resume, 1);
        assert_eq!(s.shelf.saved[1].resume, 3);
        s.forget_saved(0, Some(1));
        assert!(Shelf::open(path.clone()).unwrap().saved[0].marks.is_empty());
        s.forget_saved(0, None);
        assert!(!fs::read_to_string(path).unwrap().contains("One."));
    }

    #[test]
    fn captured_text_never_updates_the_shelf() {
        let (sender, jobs) = mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let mut s = State {
            shelf: Shelf::open(dir.path().join("shelf.json")).unwrap(),
            sender: Some(sender),
            editor: rune::TextEdit::new("One.\n\nTwo."),
            ..Default::default()
        };
        s.start(None, None);
        s.book = Some(Book::new(
            &jobs.try_recv().unwrap().request,
            None,
            Arc::default(),
        ));
        for source in ["Selection", "Clipboard"] {
            s.source = source;
            s.save_book(true);
            s.shelf_checkpoint();
            assert!(s.shelf.saved.is_empty());
        }
        s.source = "Reader";
        s.save_book(true);
        assert_eq!(s.shelf.saved[0].marks, [0]);
        s.book
            .as_mut()
            .unwrap()
            .mark(crate::engine::Cursor::at_paragraph(1), 10., 100);
        s.shelf_checkpoint();
        assert_eq!(s.shelf.saved[0].resume, 0);
        s.elapsed = 11.;
        s.shelf_checkpoint();
        assert_eq!(s.shelf.saved[0].resume, 1);
        s.active = None;
        s.shelf_finished();
        assert_eq!(s.shelf.saved[0].resume, 0);
        assert_eq!(s.shelf.saved[0].marks, [0]);
    }

    #[test]
    fn only_queue_completion_advances_and_sleep_preempts_next() {
        let (sender, jobs) = mpsc::channel();
        let mut s = State {
            sender: Some(sender),
            ..Default::default()
        };
        s.shelf.queue = ["First.".into(), "Second.".into(), "Third.".into()].into();
        s.shelf_finished();
        assert!(jobs.try_recv().is_err());
        s.play_queue();
        assert_eq!(jobs.try_recv().unwrap().request.text, "First.");
        s.active = None;
        s.shelf_finished();
        assert_eq!(jobs.try_recv().unwrap().request.text, "Second.");
        s.shelf.deadline = Some(Instant::now());
        assert!(s.shelf_tick());
        assert!(s.active.is_none());
        s.shelf_finished();
        assert_eq!(s.shelf.queue.len(), 1);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn limits_failed_write_and_export_protection() {
        let mut s = State {
            editor: rune::TextEdit::new("Draft"),
            ..Default::default()
        };
        for _ in 0..=ITEMS {
            s.queue_editor();
        }
        assert_eq!(s.shelf.queue.len(), ITEMS);
        assert!(s.shelf.save("a".repeat(MAX_BYTES + 1), None).is_err());
        assert!(s.shelf.save("Draft".into(), None).is_err());
        assert!(s.shelf.saved.is_empty());
        s.active = Some(Arc::new(Control::default()));
        s.export = true;
        s.shelf.deadline = Some(Instant::now());
        s.shelf_tick();
        assert!(s.active.is_some());
    }
}
