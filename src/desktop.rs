mod preferences;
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
use preferences::Preferences;
use rune::{
    App, AppHandle, AppSpec, FileDialogOptions, Key, KeyEvent, OverlayHandle, OverlaySpec,
    ScreenEdge, TextEdit, Tx,
};
use std::{
    io::Read,
    path::PathBuf,
    sync::{Arc, mpsc::Sender},
};

const APP_ID: &str = "dev.jmariasanchez.vox";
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
    app: AppHandle<State>,
    phase: Phase,
    seconds: f64,
    level: f32,
}

#[derive(Default)]
pub struct State {
    editor: TextEdit,
    window_focused: bool,
    prefs: Preferences,
    voices: bool,
    phase: Phase,
    status: String,
    error: bool,
    shortcuts_unavailable: bool,
    elapsed: f64,
    level: f32,
    handle: Option<AppHandle<Self>>,
    hud: Option<OverlayHandle<Hud>>,
    sender: Option<Sender<worker::Job>>,
    active: Option<Arc<Control>>,
    export: bool,
}

impl State {
    fn save(&mut self) {
        if let Err(err) = self.prefs.save() {
            self.problem(format!("Cannot save preferences: {err}"))
        }
    }
    fn problem(&mut self, message: String) {
        self.error = true;
        self.status = message;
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
        let (phase, seconds, level) = (self.phase, self.elapsed, self.level);
        hud.update(move |h, _| {
            h.phase = phase;
            h.seconds = seconds;
            h.level = level;
        });
    }
    fn start(&mut self, mut capture: Option<Action>, output: Option<PathBuf>) {
        if self.active.is_some() {
            self.stop();
        }
        let text = match capture {
            Some(Action::Selection)
                if self.window_focused
                    && !self.voices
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
        self.elapsed = 0.;
        self.level = 0.;
        self.error = false;
        self.status = "Preparing speech".into();
        self.phase = Phase::Preparing;
        self.export = output.is_some();
        let control = Arc::new(Control::default());
        self.active = Some(control.clone());
        let request = Request {
            text,
            output,
            control,
            model: self.prefs.model,
            voice: self.prefs.voice,
            speed: self.prefs.speed,
        };
        let job = worker::Job {
            request,
            capture,
            local: self.prefs.local.clone(),
        };
        if self
            .sender
            .as_ref()
            .is_none_or(|sender| sender.send(job).is_err())
        {
            return self.finish(Err(anyhow::anyhow!(
                "Speech worker unavailable. Restart Vox."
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
            Event::Status(message) => self.status = message,
            Event::Audio { seconds, level } => {
                self.elapsed = seconds;
                self.level = level;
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
        self.phase = Phase::Idle;
        self.update_hud();
        match result {
            Ok(seconds) => {
                self.elapsed = seconds;
                self.status = if self.export { "WAV saved" } else { "Finished" }.into();
            }
            Err(e) => self.problem(format!("{e:#}")),
        }
    }
    fn stop(&mut self) {
        if let Some(control) = self.active.take() {
            control.stop();
            self.phase = Phase::Idle;
            self.status = "Stopped".into();
            self.update_hud();
        }
    }
    pub fn action(&mut self, action: Action) {
        match action {
            Action::Selection | Action::Clipboard => self.start(Some(action), None),
            Action::Stop => self.stop(),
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
        let options = FileDialogOptions {
            title: "Export speech".into(),
            file_name: Some("Vox.wav".into()),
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
            title: "Open text".into(),
            ..Default::default()
        }
        .filter("Text files", &["txt", "md"]);
        tx.open_file(options, |s: &mut Self, result, _| match result {
            Ok(Some(path)) => {
                let mut value = String::new();
                match std::fs::File::open(path).and_then(|f| {
                    f.take(crate::audio::MAX_BYTES as u64 + 1)
                        .read_to_string(&mut value)
                }) {
                    Ok(n) if n <= crate::audio::MAX_BYTES => {
                        s.editor = TextEdit::new(value);
                        s.error = false;
                        s.status.clear();
                    }
                    Ok(_) => s.problem("Choose a text file smaller than 128 KiB".into()),
                    Err(e) => s.problem(format!("Cannot open UTF-8 file: {e}")),
                }
            }
            Ok(None) => (),
            Err(e) => s.problem(e.to_string()),
        });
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
        self.prefs.model = model;
        self.prefs.voice = voice;
        self.voices = false;
        self.error = false;
        self.status.clear();
        self.save();
    }
    fn change_speed(&mut self, delta: i16) {
        self.prefs.speed = (self.prefs.speed as i16 + delta).clamp(50, 250) as u16;
        self.save();
    }
    fn voice(&self) -> &'static str {
        MODELS[self.prefs.model].voices[self.prefs.voice]
    }
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Command('q') => tx.quit(),
        Key::Command('w') => tx.close_window(),
        Key::Command('o') if !s.voices => s.import(tx),
        Key::Command('s') if !s.voices && s.phase == Phase::Idle => s.export(tx),
        Key::Enter if ev.mods.cmd && !s.voices => s.play(),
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
            false
        }),
        ..AppSpec::new("Vox", (700., 600.), State::default, view::reader)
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
        OverlaySpec::new("Vox player", (274., 54.), view::hud)
            .edge(ScreenEdge::Bottom)
            .margin(48.)
            .interactive(true),
        Hud {
            app: handle.clone(),
            phase: Phase::Idle,
            seconds: 0.,
            level: 0.,
        },
    );
    let mut state = State {
        handle: Some(handle.clone()),
        hud: Some(hud),
        sender: Some(worker::spawn(handle.clone())),
        ..State::default()
    };
    match Preferences::load() {
        Ok(prefs) => state.prefs = prefs,
        Err(e) => state.problem(format!("Using defaults: {e}")),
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
