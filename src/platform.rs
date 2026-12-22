use anyhow::{Context, Result, ensure};
use std::process::Output;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as native;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as native;

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Selection,
    Clipboard,
    Toggle,
    Stop,
}

fn decode(output: Output, tool: &str) -> Result<String> {
    ensure!(
        output.status.success(),
        "{tool} failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    String::from_utf8(output.stdout).context("Expected UTF-8 text")
}

fn nonempty(text: String, source: &str) -> Result<String> {
    ensure!(!text.trim().is_empty(), "No text in {source}");
    Ok(text)
}

pub fn selection() -> Result<String> {
    nonempty(native::selection()?, "selection")
}

pub fn clipboard() -> Result<String> {
    nonempty(native::clipboard()?, "clipboard")
}

const SELECTION: &str = "ctrl+alt+v";
const TOGGLE: &str = "ctrl+alt+space";

/// Rune owns both registrations for the app lifetime and batches Wayland consent.
pub fn bind(app: rune::App<crate::desktop::State>) -> rune::App<crate::desktop::State> {
    app.global_shortcut_named(
        SELECTION,
        "voxly-selection",
        "Read selected text",
        |s, _| {
            s.action(Action::Selection);
        },
    )
    .global_shortcut_named(TOGGLE, "voxly-toggle", "Pause or resume speech", |s, _| {
        s.action(Action::Toggle);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn capture_preserves_unicode_and_spacing_but_rejects_empty_text() {
        let text = "  café 🎧\n";
        assert_eq!(nonempty(text.into(), "selection").unwrap(), text);
        assert!(nonempty(" \t\n".into(), "clipboard").is_err());
    }

    #[test]
    fn failed_or_binary_capture_is_not_read_aloud() {
        let output = |status, stdout| Output {
            status: std::process::ExitStatus::from_raw(status),
            stdout,
            stderr: vec![],
        };
        assert!(decode(output(1 << 8, b"partial".to_vec()), "reader").is_err());
        assert!(decode(output(0, vec![0xff]), "reader").is_err());
    }

    #[test]
    fn rune_accepts_both_global_accelerators() {
        let selection = SELECTION.parse::<rune::Shortcut>().unwrap();
        let toggle = TOGGLE.parse::<rune::Shortcut>().unwrap();
        assert_eq!(selection.to_string(), "ctrl+alt+v");
        assert_eq!(toggle.to_string(), "ctrl+alt+space");
    }

    #[test]
    fn binding_is_scoped_to_each_app_before_startup() {
        // Building and dropping a bound app must not touch native shortcuts or
        // require a running desktop, even on a second launch on the same thread.
        for _ in 0..2 {
            let app = bind(rune::App::new(rune::AppSpec::new(
                "Shortcut test",
                (100.0, 100.0),
                || unreachable!("binding must not initialize desktop state"),
                |_, _| rune::text("test"),
            )));
            let handle = app.handle();
            assert!(handle.take_shortcut_errors().is_empty());
            drop(app);
            assert_eq!(
                handle.register_shortcut(SELECTION.parse().unwrap(), |_, _| {}),
                Err(rune::ShortcutError::NotRunning)
            );
        }
    }
}
