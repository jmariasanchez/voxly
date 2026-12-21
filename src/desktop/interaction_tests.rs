use super::*;
use std::sync::mpsc;

fn reader() -> (State, mpsc::Receiver<worker::Job>) {
    let (sender, jobs) = mpsc::channel();
    (
        State {
            editor: TextEdit::new("My draft"),
            sender: Some(sender),
            ..State::default()
        },
        jobs,
    )
}

#[test]
fn preview_queues_a_sample_without_changing_the_reader() {
    let (mut state, jobs) = reader();
    state.editor.set_selection(3, 8);
    state.preview_voice(1, 2);
    let sample = jobs.try_recv().unwrap();
    assert_eq!((sample.request.model, sample.request.voice), (1, 2));
    assert!(sample.capture.is_none() && sample.request.output.is_none());
    assert!(!sample.request.text.trim().is_empty());
    assert_ne!(sample.request.text, "My draft");
    assert_eq!(state.editor.selected(), "draft");
    assert_eq!((state.prefs.model, state.prefs.voice), (0, 0));

    state.start(None, None);
    let reading = jobs.try_recv().unwrap().request;
    assert!(sample.request.control.stopped());
    assert_eq!(reading.text, "My draft");
    assert_eq!((reading.model, reading.voice), (0, 0));
    assert!(state.preview.is_none());
}

#[test]
fn repeating_a_preview_cancels_without_requeueing() {
    let (mut state, jobs) = reader();
    state.preview_voice(1, 2);
    let control = jobs.try_recv().unwrap().request.control;
    state.preview_voice(1, 2);
    assert!(control.stopped());
    assert!(state.active.is_none() && state.preview.is_none());
    assert!(state.phase == Phase::Idle);
    assert!(matches!(jobs.try_recv(), Err(mpsc::TryRecvError::Empty)));
}

#[test]
fn measured_levels_accumulate_until_the_next_request() {
    let (mut state, _jobs) = reader();
    state.start(None, None);
    state.progress(Event::Audio {
        seconds: 0.5,
        level: 0.25,
    });
    state.progress(Event::Audio {
        seconds: 1.,
        level: 0.75,
    });
    assert!(state.phase == Phase::Playing);
    assert_eq!(&state.levels[30..], &[0.25, 0.75]);
    assert_eq!(state.elapsed, 1.);

    state.preview_voice(1, 2);
    assert!(state.phase == Phase::Preparing);
    assert_eq!(state.levels, [0.; 32]);
    assert_eq!(state.elapsed, 0.);
}

#[test]
fn undo_clear_restores_the_entire_unicode_draft() {
    let draft = "Café\n東京 🎧";
    let mut state = State {
        editor: TextEdit::new(draft),
        ..State::default()
    };
    state.editor.set_selection(0, "Café".len());
    state.clear_text();
    assert!(state.cleared && state.editor.text.is_empty());
    state.editor.undo();
    state.reset_message();
    assert_eq!(state.editor.text, draft);
    assert!(!state.cleared);
}

#[test]
fn legacy_preferences_keep_reader_choices_and_default_new_display_settings() {
    let prefs: Preferences =
        serde_json::from_str(r#"{"model":1,"voice":2,"speed":130,"hud":false,"local":"voices"}"#)
            .unwrap();
    assert_eq!(
        (prefs.model, prefs.voice, prefs.speed, prefs.hud),
        (1, 2, 130, false)
    );
    assert_eq!(prefs.local, Some(PathBuf::from("voices")));
    assert_eq!(prefs.appearance, Appearance::System);
    assert_eq!(prefs.font_size, Preferences::default().font_size);
}

#[test]
fn file_drop_highlights_imports_and_undoes_without_losing_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chapter.MD");
    let passage = "Café\nA new chapter.";
    std::fs::write(&path, passage).unwrap();
    let mut ui = rune::Runtime::new(
        reader().0,
        view::reader,
        (600., 530.),
        rune::Env {
            system_dark: false,
            scale: 2.,
        },
    );
    let at = Some((240., 220.));
    ui.frame(0.);
    ui.drag_files(vec![path.clone()], at);
    ui.frame(0.016);
    assert!(ui.state.dropping);
    assert_eq!(ui.state.editor.text, "My draft");
    ui.drop_files(vec![path.clone()], at);
    ui.frame(0.016);
    assert!(!ui.state.dropping);
    assert_eq!(ui.state.editor.text, passage);
    ui.state.editor.undo();
    assert_eq!(ui.state.editor.text, "My draft");
    ui.drop_files(vec![path, dir.path().join("other.pdf")], at);
    ui.frame(0.016);
    assert!(ui.state.error);
    assert_eq!(ui.state.editor.text, "My draft");
}

#[test]
fn invalid_files_leave_the_draft_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("doc.txt");
    let (mut state, _) = reader();
    for invalid in [
        vec![0xff],
        vec![b' '; 3],
        vec![b'a'; crate::audio::MAX_BYTES + 1],
    ] {
        state.reset_message();
        std::fs::write(&path, invalid).unwrap();
        state.open_text(&path);
        assert!(state.error);
        assert_eq!(state.editor.text, "My draft");
    }
}

#[test]
fn previews_do_not_cancel_an_export_or_replace_its_progress() {
    let (mut state, jobs) = reader();
    state.start(None, Some("export.wav".into()));
    let export = jobs.try_recv().unwrap();
    state.preview_voice(1, 0);
    assert!(state.current(&export.request.control));
    assert!(!export.request.control.stopped());
    state.problem("Invalid file".into());
    state.progress(Event::Audio {
        seconds: 2.,
        level: 0.3,
    });
    assert_eq!(state.error_message, "Invalid file");
    state.reset_message();
    assert_eq!(state.status, "Exporting WAV");
    assert!(state.phase == Phase::Exporting);
}

#[test]
fn paste_on_the_welcome_screen_starts_an_editable_draft() {
    let mut ui = rune::Runtime::new(
        State::default(),
        view::reader,
        (780., 650.),
        rune::Env {
            system_dark: false,
            scale: 1.,
        },
    );
    ui.frame(0.);
    ui.paste("A fresh draft");
    ui.frame(0.016);
    assert_eq!(ui.state.editor.text, "A fresh draft");
    assert!(ui.state.editor.focused);
    ui.paste(".");
    ui.frame(0.016);
    assert_eq!(ui.state.editor.text, "A fresh draft.");
}
