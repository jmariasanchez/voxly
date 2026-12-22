#[cfg(test)]
mod interaction_tests;
mod preferences;
mod reading;
mod shelf;
mod tray;
mod view;
mod worker;

use crate::{
    audio::{Control, Event, Request},
    engine::MODELS,
    instance,
    platform::{self, Action},
};
use anyhow::Result;
use preferences::{Appearance, Preferences};
use reading::{Book, Move};
use rune::{
    App, AppHandle, AppSpec, FileDialogOptions, Key, KeyEvent, OverlayHandle, OverlaySpec,
    ScreenEdge, TextEdit, Tx,
};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc::Sender},
};

const DOCUMENTS: &[&str] = &["txt", "md", "html", "htm", "pdf", "epub"];
const APP_ID: &str = "dev.jmariasanchez.voxly";
const SAMPLE: &str = "Some words sound different when you hear them aloud.\n\nTry a paragraph from a book, a draft you’re working on, or a message you want to listen to while you make coffee.";

#[derive(Default, Clone, Copy, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Preparing,
    Playing,
    Paused,
    Exporting,
}

struct Hud {
    navigable: bool,
    app: AppHandle<State>,
    phase: Phase,
    seconds: f64,
    levels: [f32; 32],
    status: String,
    appearance: Appearance,
}

#[derive(Default)]
pub struct State {
    book: Option<Book>,
    shelf: shelf::Shelf,
    show_shelf: bool,
    importing: bool,
    editor: TextEdit,
    window_focused: bool,
    prefs: Preferences,
    updates: crate::updates::Status,
    voices: bool,
    settings: bool,
    dropping: bool,
    cached: bool,
    playing_model: usize,
    preview: Option<(usize, usize)>,
    source: &'static str,
    cleared: bool,
    phase: Phase,
    status: String,
    error: bool,
    error_message: String,
    language: String,
    shortcuts_unavailable: bool,
    elapsed: f64,
    levels: [f32; 32],
    handle: Option<AppHandle<Self>>,
    hud: Option<OverlayHandle<Hud>>,
    sender: Option<Sender<worker::Job>>,
    active: Option<Arc<Control>>,
    export: bool,
}

impl State {
    fn check_updates(&mut self) {
        use crate::updates::Status;
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if matches!(self.updates, Status::Checking) {
            return;
        }
        self.updates = Status::Checking;
        std::thread::spawn(move || {
            let status = match crate::updates::check() {
                Ok(Some(version)) => Status::Available(version),
                Ok(None) => Status::Current,
                Err(_) => Status::Unavailable,
            };
            handle.update(move |s, _| s.updates = status);
        });
    }

    fn reset_message(&mut self) {
        self.cleared = false;
        self.error = false;
        if self.phase == Phase::Idle && self.book.is_none() {
            self.status.clear();
            self.language.clear();
            self.elapsed = 0.;
        }
    }
    fn clear_text(&mut self) {
        if self.source == "Reader" {
            self.forget();
        }
        self.editor.set_selection(0, self.editor.text.len());
        self.editor.insert("");
        self.reset_message();
        self.cleared = true;
    }
    fn paste(&mut self, tx: &mut Tx) {
        tx.read_clipboard(|s: &mut State, content, tx| {
            s.insert_paste(content.text(), tx);
        });
    }
    fn insert_paste(&mut self, value: &str, tx: &mut Tx) {
        if value.trim().is_empty() {
            return self.problem("Copy some text first, then try Paste again.".into());
        }
        if value.len() + self.editor.text.len() - self.editor.selected().len()
            > crate::audio::MAX_BYTES
        {
            return self.problem(crate::audio::TOO_LONG.into());
        }
        self.editor.insert(value);
        self.reset_message();
        tx.focus("text", false);
    }
    fn toggle_hud(&mut self) {
        self.prefs.hud = !self.prefs.hud;
        self.update_hud();
        if self.prefs.hud
            && self.active.is_some()
            && let Some(hud) = &self.hud
        {
            hud.show();
        }
        self.save();
    }
    fn save(&mut self) {
        if let Err(err) = self.prefs.save() {
            self.problem(format!("Cannot save preferences: {err}"))
        }
    }
    fn problem(&mut self, message: String) {
        self.error = true;
        self.error_message = message;
        if let Some(handle) = &self.handle {
            handle.open();
        }
    }
    fn current(&self, token: &Arc<Control>) -> bool {
        self.active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, token))
    }
    fn update_hud(&self) {
        let Some(hud) = &self.hud else { return };
        if !self.prefs.hud || self.phase == Phase::Idle {
            hud.hide();
            return;
        }
        let (phase, seconds, levels) = (self.phase, self.elapsed, self.levels);
        let appearance = self.prefs.appearance;
        let status = self.status.clone();
        let navigable = self.book.is_some();
        hud.update(move |h, _| {
            h.navigable = navigable;
            h.phase = phase;
            h.seconds = seconds;
            h.levels = levels;
            h.status = status;
            h.appearance = appearance;
        });
    }
    fn start(&mut self, mut capture: Option<Action>, output: Option<PathBuf>) {
        let source = match capture {
            Some(Action::Selection) => "Selection",
            Some(Action::Clipboard) => "Clipboard",
            _ if output.is_some() => "WAV export",
            _ => "Reader",
        };
        let text = match capture {
            Some(Action::Selection)
                if self.window_focused
                    && !self.read_along()
                    && !self.show_shelf
                    && !self.voices
                    && !self.settings
                    && self.editor.focused
                    && !self.editor.selected().is_empty() =>
            {
                capture = None;
                self.editor.selected().to_owned()
            }
            Some(_) => String::new(),
            None => self.editor.text.clone(),
        };
        if capture.is_none() && text.trim().is_empty() {
            return self.problem("Type something or paste text into the reader first.".into());
        }
        self.shelf_interrupt();
        self.dispatch(source, text, capture, output, None, 0);
    }
    fn start_saved(&mut self, text: String, sentence: usize) {
        self.show_shelf = false;
        self.settings = false;
        self.voices = false;
        self.dispatch("Library", text, None, None, None, sentence);
    }
    fn preview_voice(&mut self, model: usize, voice: usize) {
        if self.export && self.active.is_some() {
            return;
        }
        if self.preview == Some((model, voice)) {
            return self.stop();
        }
        self.shelf_interrupt();
        self.dispatch(
            "Voice preview",
            "Some words sound different when you hear them aloud.".into(),
            None,
            None,
            Some((model, voice)),
            0,
        );
    }
    fn dispatch(
        &mut self,
        source: &'static str,
        text: String,
        capture: Option<Action>,
        output: Option<PathBuf>,
        preview: Option<(usize, usize)>,
        sentence: usize,
    ) {
        self.stop();
        self.source = source;
        self.book = None;
        self.preview = preview;
        let (model, voice) = preview.unwrap_or((self.prefs.model, self.prefs.voice));
        self.playing_model = model;
        self.elapsed = 0.;
        let control = Arc::new(Control::default());
        let request = Request {
            text,
            output,
            control,
            model,
            voice,
            speed: self.prefs.speed,
        };
        let job = worker::Job {
            sentence,
            clean: self.prefs.clean && preview.is_none() && source != "Library",
            track: preview.is_none() && request.output.is_none(),
            replay: None,
            request,
            capture,
            local: self.prefs.local.clone(),
        };
        self.enqueue(job);
    }
    fn enqueue(&mut self, job: worker::Job) {
        self.levels.fill(0.);
        self.error = false;
        self.language.clear();
        self.status = "Preparing speech".into();
        self.phase = Phase::Preparing;
        self.export = job.request.output.is_some();
        self.active = Some(job.request.control.clone());
        if self
            .sender
            .as_ref()
            .is_none_or(|sender| sender.send(job).is_err())
        {
            return self.finish(Err(anyhow::anyhow!(
                "Speech worker unavailable. Restart Voxly."
            )));
        }
        self.update_hud();
        if self.prefs.hud
            && let Some(hud) = &self.hud
        {
            hud.show()
        }
    }
    fn progress(&mut self, event: Event) {
        match event {
            Event::Highlight(cursor, range) => {
                if let Some(book) = &mut self.book {
                    book.highlights.insert(cursor, range);
                }
                return;
            }
            Event::Phrase {
                seconds,
                cursor,
                speed,
            } => {
                if let Some(book) = &mut self.book {
                    book.mark(cursor, seconds, speed);
                }
                return;
            }
            Event::Status(message) => self.status = message,
            Event::Language(message) => self.language = message,
            Event::Audio { seconds, level } => {
                self.elapsed = seconds + self.book.as_ref().map_or(0., |b| b.base);
                if self.phase == Phase::Preparing
                    && self.active.as_ref().is_some_and(|c| c.seek.paused)
                {
                    self.phase = Phase::Paused;
                    self.status = "Paused".into();
                }
                if self.playing_model == 0 {
                    self.cached = true;
                }
                self.levels.rotate_left(1);
                self.levels[31] = level;
                if self.phase != Phase::Paused {
                    self.phase = if self.export {
                        Phase::Exporting
                    } else {
                        Phase::Playing
                    };
                    self.status = if self.export {
                        "Exporting WAV"
                    } else {
                        "Reading aloud"
                    }
                    .into();
                }
            }
        }
        self.update_hud();
    }
    fn finish(&mut self, result: Result<f64>) {
        self.active = None;
        self.preview = None;
        self.phase = Phase::Idle;
        self.update_hud();
        match result {
            Ok(seconds) => {
                if self.book.is_some() {
                    self.shelf_finished();
                    if self.active.is_some() {
                        return;
                    }
                }
                self.elapsed = seconds + self.book.take().map_or(0., |b| b.base);
                self.status = if self.export { "WAV saved" } else { "Finished" }.into();
            }
            Err(e) => {
                self.shelf_checkpoint();
                self.status = "Interrupted".into();
                self.problem(format!("{e:#}"));
            }
        }
    }
    fn stop(&mut self) {
        if let Some(control) = self.active.take() {
            control.stop();
            self.shelf_checkpoint();
            self.preview = None;
            self.phase = Phase::Idle;
            self.status = "Stopped".into();
            self.update_hud();
        }
    }
    pub fn action(&mut self, action: Action) {
        match action {
            Action::Selection | Action::Clipboard => self.start(Some(action), None),
            Action::Stop => self.stop(),
            Action::Toggle if self.active.is_none() && self.book.is_some() => {
                self.navigate(Move::Resume)
            }
            Action::Toggle => {
                if let Some(paused) = self.active.as_ref().and_then(|c| c.toggle()) {
                    self.phase = if paused {
                        Phase::Paused
                    } else {
                        Phase::Playing
                    };
                    self.status = if paused { "Paused" } else { "Reading aloud" }.into();
                    self.update_hud();
                }
            }
        }
    }
    fn play(&mut self) {
        match self.phase {
            Phase::Idle => self.start(None, None),
            Phase::Paused | Phase::Playing => self.action(Action::Toggle),
            _ => self.stop(),
        }
    }
    fn export(&mut self, tx: &mut Tx) {
        if self.editor.text.trim().is_empty() {
            return self.problem("Add text before exporting audio.".into());
        }
        let options = FileDialogOptions {
            title: "Export speech".into(),
            file_name: Some("Voxly.wav".into()),
            ..Default::default()
        }
        .filter("WAV audio", &["wav"]);
        tx.save_file(options, |s: &mut Self, result, _| match result {
            Ok(Some(mut path)) => {
                if path.extension().is_none() {
                    path.set_extension("wav");
                }
                s.start(None, Some(path));
            }
            Ok(None) => (),
            Err(e) => s.problem(e.to_string()),
        });
    }
    fn import(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Open document".into(),
            ..Default::default()
        }
        .filter("Documents", DOCUMENTS);
        tx.open_file(options, |s: &mut Self, result, _| match result {
            Ok(Some(path)) => s.open_text(&path),
            Ok(None) => (),
            Err(e) => s.problem(e.to_string()),
        });
    }
    fn open_text(&mut self, path: &std::path::Path) {
        let path = path.to_owned();
        self.load_document(move || crate::documents::open(&path));
    }
    fn paste_article(&mut self, tx: &mut Tx) {
        tx.read_clipboard(|s: &mut State, content, _| {
            if !s.editor.text.is_empty() {
                return;
            }
            let plain = content.text().to_owned();
            let html = content.html().map(str::to_owned);
            s.load_document(move || {
                let text = html
                    .as_deref()
                    .and_then(|v| crate::documents::article(v).ok())
                    .unwrap_or(plain);
                crate::documents::for_reading(text, true)
            });
        });
    }
    fn load_document(&mut self, read: impl FnOnce() -> Result<String> + Send + 'static) {
        if self.importing {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return self.apply_document(read());
        };
        self.importing = true;
        let before = self.editor.text.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Cannot decode this document")));
            handle.update(move |s, _| {
                s.importing = false;
                if before == s.editor.text {
                    s.apply_document(result);
                } else {
                    s.problem(
                        "Draft changed during import. Open the document again to replace it."
                            .into(),
                    );
                }
            });
        });
    }
    fn apply_document(&mut self, result: Result<String>) {
        match result {
            Ok(value) => {
                self.editor.set_selection(0, self.editor.text.len());
                self.editor.insert(&value);
                self.reset_message();
            }
            Err(e) => self.problem(format!("Cannot open document: {e}")),
        }
    }
    fn choose_folder(&mut self, tx: &mut Tx, voice: usize) {
        tx.open_folder(
            FileDialogOptions {
                title: "Choose Phonon 4.5M folder".into(),
                ..Default::default()
            },
            move |s: &mut Self, result, _| match result {
                Ok(Some(path))
                    if ["model.q8.gguf", "tokenizer.json", "config.json"]
                        .iter()
                        .all(|f| path.join(f).is_file()) =>
                {
                    s.prefs.local = Some(path);
                    s.select(1, voice);
                }
                Ok(Some(_)) => s.problem(
                    "Expected config.json, tokenizer.json and model.q8.gguf in the same folder."
                        .into(),
                ),
                Ok(None) => (),
                Err(e) => s.problem(e.to_string()),
            },
        );
    }
    fn select(&mut self, model: usize, voice: usize) {
        if self.preview.is_some() {
            self.stop();
        }
        self.prefs.model = model;
        self.prefs.voice = voice;
        self.voices = false;
        self.reset_message();
        self.save();
    }
    fn change_speed(&mut self, delta: i16) {
        self.prefs.speed = (self.prefs.speed as i16 + delta).clamp(50, 250) as u16;
        if let Some(control) = &self.active
            && self.book.is_some()
        {
            control
                .speed
                .store(self.prefs.speed, std::sync::atomic::Ordering::Relaxed);
        }
        self.save();
    }
    fn voice(&self) -> &'static str {
        MODELS[self.prefs.model].voices[self.prefs.voice]
    }
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let reader = !s.voices && !s.settings && !s.show_shelf;
    match ev.key {
        Key::Command('q') => tx.quit(),
        Key::Command('w') => tx.close_window(),
        Key::Command(',') => s.settings = !s.settings,
        Key::Command('u') => {
            s.settings = false;
            s.voices = false;
            s.show_shelf = !s.show_shelf;
        }
        Key::Command('b') if reader && s.read_along() && s.can_bookmark() => s.save_book(true),
        Key::Text(ref text)
            if reader
                && !s.read_along()
                && s.editor.text.is_empty()
                && !s.editor.focused
                && !ev.is_command_chord()
                && !text.trim().is_empty() =>
        {
            s.editor.insert(text);
            s.reset_message();
            tx.focus("text", false);
        }
        Key::Command('l') if reader && s.reading().is_some() => s.toggle_read_along(),
        Key::Command('o') if reader && !s.read_along() => s.import(tx),
        Key::Command('s') if reader && s.phase == Phase::Idle => s.export(tx),
        Key::Command('j') if s.book.is_some() => s.navigate(Move::Back),
        Key::Command('[') if s.book.is_some() => s.navigate(Move::Previous),
        Key::Command(']') if s.book.is_some() => s.navigate(Move::Next),
        Key::Enter if ev.mods.cmd && reader => s.play(),
        Key::Escape if s.settings => s.settings = false,
        Key::Escape if s.show_shelf => s.show_shelf = false,
        Key::Escape if s.preview.is_some() => s.stop(),
        Key::Escape if s.voices => s.voices = false,
        Key::Escape if s.active.is_some() => s.stop(),
        _ => return false,
    }
    true
}

fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((600., 530.)),
        on_key: Some(on_key),
        poll: Some(|s, _, _| {
            if let Some(app) = &s.handle
                && !app.take_shortcut_errors().is_empty()
            {
                s.shortcuts_unavailable = true;
                return true;
            }
            s.shelf_tick()
        }),
        ..AppSpec::new("Voxly", (780., 650.), State::default, view::reader)
    }
}

pub fn run() -> Result<()> {
    let mut app = platform::bind(
        App::new(spec())
            .app_id(APP_ID)
            .keep_running()
            .on_focus(|s, focused, _| s.window_focused = focused)
            .on_close(|s, _| s.window_focused = false)
            .on_quit(|s, _| s.stop()),
    );
    let handle = app.handle();
    let ipc = handle.clone();
    let _lock = instance::listen(move |event| match event {
        instance::Event::Open => ipc.open(),
        instance::Event::Quit => ipc.quit(),
        instance::Event::Action(action) => ipc.update(move |s, _| s.action(action)),
    })?;
    let hud = app.overlay(
        OverlaySpec::new("Voxly player", (292., 58.), view::hud)
            .edge(ScreenEdge::Bottom)
            .margin(48.)
            .interactive(true),
        Hud {
            navigable: false,
            app: handle.clone(),
            phase: Phase::Idle,
            seconds: 0.,
            levels: [0.; 32],
            status: String::new(),
            appearance: Appearance::System,
        },
    );
    let mut state = State {
        handle: Some(handle.clone()),
        hud: Some(hud),
        sender: Some(worker::spawn(handle.clone())),
        cached: crate::engine::default_cached(),
        ..State::default()
    };
    match Preferences::load() {
        Ok(prefs) => state.prefs = prefs,
        Err(e) => state.problem(format!("Using defaults: {e}")),
    }
    match shelf::Shelf::load() {
        Ok(library) => state.shelf = library,
        Err(e) => state.problem(format!("Cannot open saved readings: {e}")),
    }
    if state.prefs.auto_updates {
        state.check_updates();
    }
    let _tray = tray::create(handle).map_err(|err| eprintln!("Tray unavailable: {err}"));
    app.with_state(state).try_run().map_err(anyhow::Error::msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::sync::mpsc;

    #[test]
    fn only_use_editor_selection_while_focused() {
        let (sender, jobs) = mpsc::channel();
        let mut state = State {
            sender: Some(sender),
            window_focused: true,
            editor: TextEdit::new("A café today"),
            ..State::default()
        };
        state.editor.focused = true;
        state.editor.set_selection(2, 7);
        state.action(Action::Selection);
        let local = jobs.try_recv().unwrap();
        assert!(local.capture.is_none());
        assert_eq!(local.request.text, "café");
        state.window_focused = false;
        state.action(Action::Selection);
        assert!(matches!(
            jobs.try_recv().unwrap().capture,
            Some(Action::Selection)
        ));
    }

    #[test]
    fn reader_edits_and_dispatches_without_overwriting_the_draft() {
        let (sender, jobs) = mpsc::channel();
        let state = State {
            sender: Some(sender),
            ..State::default()
        };
        let mut ui = Runtime::new(
            state,
            view::reader,
            (600., 530.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        ui.frame(0.);
        ui.click("text");
        ui.paste("Test words\nSecond paragraph.");
        ui.frame(0.016);
        ui.click("read");
        let first = jobs.try_recv().unwrap();
        assert_eq!(first.request.text, "Test words\nSecond paragraph.");
        assert!(ui.state.current(&first.request.control));
        ui.state.action(Action::Selection);
        let next = jobs.try_recv().unwrap();
        assert!(first.request.control.stopped());
        assert!(!ui.state.current(&first.request.control));
        assert_eq!(ui.state.editor.text, first.request.text);
        assert!(matches!(next.capture, Some(Action::Selection)));
        ui.state.progress(Event::Audio {
            seconds: 1.5,
            level: 0.7,
        });
        ui.frame(0.016);
        ui.click("stop");
        assert!(next.request.control.stopped());
        assert!(ui.state.phase == Phase::Idle);
    }

    #[test]
    fn empty_input_feedback_and_page_navigation() {
        let mut ui = Runtime::new(
            State::default(),
            view::reader,
            (700., 600.),
            Env {
                system_dark: true,
                scale: 2.,
            },
        );
        ui.frame(0.);
        ui.click("read");
        assert!(ui.state.error);
        ui.click("dismiss");
        ui.click("sample");
        ui.click("voices");
        assert!(ui.state.voices);
        assert!(ui.find("voice-8").is_some());
        ui.click("reader");
        assert_eq!(ui.state.editor.text, SAMPLE);
        ui.click("clear");
        assert!(ui.state.editor.text.is_empty());
    }
}

#[cfg(test)]
mod properties {
    use super::*;
    use hegel::{TestCase, generators as gs};
    use std::sync::mpsc;

    #[derive(Clone, Debug)]
    enum Step {
        Read,
        Selection,
        Clipboard,
        Cancel,
        CompleteOld,
        CompleteNewest,
        Preview,
        Export,
    }

    #[hegel::test]
    fn only_the_current_request_can_update_the_reader(tc: TestCase) {
        use Step::*;
        let steps = tc.draw(
            gs::vecs(gs::sampled_from(vec![
                Read,
                Selection,
                Clipboard,
                Cancel,
                CompleteOld,
                CompleteNewest,
                Preview,
                Export,
            ]))
            .min_size(4)
            .max_size(48),
        );
        let draft = format!("Draft: {}", tc.draw(gs::text().max_size(50)));
        let (sender, jobs) = mpsc::channel();
        let mut reader = State {
            editor: TextEdit::new(&draft),
            sender: Some(sender),
            ..State::default()
        };
        let mut history: Vec<Arc<Control>> = Vec::new();
        let mut active: Option<usize> = None;
        let mut exporting = false;
        let mut preview = false;
        for step in steps {
            let mut dispatch = false;
            match step {
                Read | Selection | Clipboard | Export => {
                    match step {
                        Read => reader.start(None, None),
                        Export => reader.start(None, Some("draft.wav".into())),
                        Selection => reader.action(Action::Selection),
                        _ => reader.action(Action::Clipboard),
                    }
                    exporting = matches!(step, Export);
                    preview = false;
                    dispatch = true;
                }
                Preview => {
                    reader.preview_voice(1, 2);
                    if active.is_none() || !exporting {
                        dispatch = active.is_none() || !preview;
                        preview = dispatch;
                        exporting = false;
                    }
                }
                Cancel => reader.action(Action::Stop),
                CompleteOld | CompleteNewest => {
                    if !history.is_empty() {
                        let i = if matches!(step, CompleteOld) {
                            0
                        } else {
                            history.len() - 1
                        };
                        // This predicate guards both progress and completion in worker.rs.
                        assert_eq!(reader.current(&history[i]), active == Some(i));
                        if reader.current(&history[i]) {
                            reader.finish(Ok(1.));
                            active = None;
                        }
                    }
                }
            }
            let replaces =
                dispatch || matches!(step, Cancel) || (matches!(step, Preview) && !exporting);
            if replaces && let Some(i) = active.take() {
                assert!(history[i].stopped());
            }
            if dispatch {
                let job = jobs.try_recv().unwrap();
                assert_eq!(job.request.output.is_some(), exporting);
                assert!(!job.request.control.stopped());
                active = Some(history.len());
                history.push(job.request.control);
            }
            assert!(jobs.try_recv().is_err());
            assert_eq!(reader.phase == Phase::Idle, active.is_none());
            assert_eq!(reader.editor.text, draft);
            for (i, token) in history.iter().enumerate() {
                assert_eq!(reader.current(token), active == Some(i));
            }
        }
    }
}
