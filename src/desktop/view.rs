mod art;
mod panels;
mod shelf;
mod transcript;
mod updates;

use super::*;
use art::*;
use rune::{
    Color, Cursor, Curve, Cx, Easing, El, Icon, TextStyle, col, el, icon, row, text, text_input,
};

#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    base: Color,
    paper: Color,
    ink: Color,
    muted: Color,
    line: Color,
    wash: Color,
    raised: Color,
    signal: Color,
    action: Color,
    tint: Color,
    alert: Color,
}

impl Palette {
    fn new(dark: bool, contrast: bool) -> Self {
        let tone = |light, night| Color::srgb(if dark { night } else { light });
        let ink = tone(0x242326, 0xf6f4f1);
        Self {
            dark,
            ink,
            base: tone(0xf5f4f2, 0x19191c),
            paper: tone(0xffffff, 0x232327),
            muted: if contrast {
                ink
            } else {
                tone(0x65646b, 0xb4b3bd)
            },
            line: if contrast {
                tone(0x87858a, 0x888891)
            } else {
                tone(0xe0dedb, 0x3a393e)
            },
            wash: tone(0xeae9e6, 0x2e2e33),
            raised: tone(0xffffff, 0x46464e),
            signal: tone(0xce4229, 0xff826b),
            action: tone(0xff7458, 0xff795e),
            tint: tone(0xffe5dc, 0x492e2b),
            alert: tone(0xab3024, 0xffaa97),
        }
    }

    fn target(self, key: &str, name: &str) -> El {
        let ease = Curve::tween(0.13, Easing::EASE_OUT);
        row()
            .key(key.to_owned())
            .role("button")
            .label(name.to_owned())
            .focusable(true)
            .cursor(Cursor::Pointer)
            .center()
            .gap(7.)
            .h(34.)
            .px(10.)
            .radius(9.)
            .hover(self.ink.alpha(0.067))
            .press(self.ink.alpha(0.11))
            .press_scale(0.966)
            .hover_motion(ease, ease)
            .press_motion(ease, ease)
            .focus_ring(2., 2., self.signal)
    }

    fn command(
        self,
        key: &str,
        name: &str,
        symbol: &'static Icon,
        action: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        self.target(key, name)
            .child(icon(symbol, 16.).color(self.muted))
            .child(label(name, 13., self.ink))
            .on_press(action)
    }

    fn segment(self, key: &str, name: &str, symbol: Option<&'static Icon>, active: bool) -> El {
        let color = if active { self.ink } else { self.muted };
        let mut pill = self
            .target(key, name)
            .px(13.)
            .h(32.)
            .radius(8.)
            .checked(active);
        if active {
            pill = pill
                .fill(self.raised)
                .shadow(1., 3., Color::BLACK.alpha(0.09));
        }
        if let Some(glyph) = symbol {
            pill = pill.child(icon(glyph, 16.).color(color));
        }
        pill.child(label(name, 13., color))
    }

    fn stepper(self, key: &str, title: &str, value: String, change: fn(&mut State, i16)) -> El {
        let speed = key == "speed";
        let step = |delta: i16, symbol: &'static Icon| {
            let (key, name) = match (speed, delta > 0) {
                (true, false) => ("slower", "Slower"),
                (true, true) => ("faster", "Faster"),
                (false, false) => ("smaller", "Smaller text"),
                (false, true) => ("larger", "Larger text"),
            };
            self.target(key, name)
                .help(name)
                .size(32., 34.)
                .px(0.)
                .child(icon(symbol, 15.).color(self.ink))
                .on_press(move |s: &mut State| change(s, delta))
        };
        row()
            .key(key.to_owned())
            .center_y()
            .radius(11.)
            .padding(2.)
            .fill(self.wash)
            .child(step(-1, &MINUS))
            .child(
                self.target(&format!("reset-{key}"), &format!("Reset {title}: {value}"))
                    .w(47.)
                    .px(0.)
                    .help(format!("Reset {title}"))
                    .child(label(value, 13., self.ink))
                    .on_press(move |s: &mut State| {
                        if speed {
                            return s.change_speed(100 - s.prefs.speed as i16);
                        } else {
                            s.prefs.font_size = Preferences::default().font_size;
                        }
                        s.save();
                    }),
            )
            .child(step(1, &PLUS))
    }
}

fn typeface(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight))
        .color(color)
}
fn label(value: impl Into<String>, size: f32, color: Color) -> El {
    typeface(value, size, 500., color)
}
fn spacer() -> El {
    el().grow(1.)
}
fn rule(p: Palette) -> El {
    el().h(1.).w_full().fill(p.line)
}
fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    if seconds < 3600 {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    } else {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    }
}
fn keycap(p: Palette, key: &str) -> El {
    row()
        .center()
        .h(23.)
        .px(6.)
        .radius(5.)
        .fill(p.paper)
        .border(1., p.line)
        .child(label(key, 11.5, p.muted))
}
fn shortcut(p: Palette, key: &str) -> El {
    let modifier = if cfg!(target_os = "macos") {
        "⌃ ⌥"
    } else {
        "Ctrl Alt"
    };
    row().center_y().gap(3.).children(
        modifier
            .split_whitespace()
            .chain([key])
            .map(|k| keycap(p, k)),
    )
}

fn header(s: &State, p: Palette) -> El {
    let tabs = row()
        .gap(2.)
        .padding(3.)
        .radius(11.)
        .fill(p.wash)
        .child(
            p.segment(
                "reader",
                "Reader",
                Some(&READER),
                !s.voices && !s.settings && !s.show_shelf,
            )
            .on_press(|s: &mut State| {
                s.show_shelf = false;
                s.voices = false;
                s.settings = false;
            }),
        )
        .child(
            p.segment(
                "library",
                "Library",
                Some(&SAMPLE_ICON),
                s.show_shelf && !s.settings,
            )
            .help("Saved readings, bookmarks, queue and sleep timer")
            .on_press(|s: &mut State| {
                s.show_shelf = true;
                s.voices = false;
                s.settings = false;
            }),
        )
        .child(
            p.segment("voices", "Voices", Some(&SOUND), s.voices && !s.settings)
                .on_press(|s: &mut State| {
                    s.show_shelf = false;
                    s.voices = true;
                    s.settings = false;
                }),
        );
    row()
        .w_full()
        .center_y()
        .window_drag()
        .child(
            row()
                .w(106.)
                .center_y()
                .gap(3.)
                .child(icon(&LOGO, 38.).color(p.action))
                .child(typeface("Voxly", 24., 700., p.ink)),
        )
        .child(spacer())
        .child(tabs)
        .child(spacer())
        .child(
            row()
                .w(106.)
                .center_y()
                .gap(4.)
                .child(spacer())
                .child(
                    p.target("hud", "Floating player")
                        .checked(s.prefs.hud)
                        .size(36., 36.)
                        .px(0.)
                        .help(if s.prefs.hud {
                            "Hide floating player"
                        } else {
                            "Show floating player"
                        })
                        .child(icon(&OVERLAY, 20.).color(if s.prefs.hud {
                            p.signal
                        } else {
                            p.muted
                        }))
                        .on_press(|s: &mut State| s.toggle_hud()),
                )
                .child(
                    p.target("settings", "Settings")
                        .checked(s.settings)
                        .help(
                            if matches!(s.updates, crate::updates::Status::Available(_)) {
                                "Update available in Settings"
                            } else {
                                "Settings and shortcuts"
                            },
                        )
                        .size(36., 36.)
                        .px(0.)
                        .fill(
                            if matches!(s.updates, crate::updates::Status::Available(_)) {
                                p.tint
                            } else if s.settings {
                                p.wash
                            } else {
                                p.base
                            },
                        )
                        .child(icon(if s.settings { &CROSS } else { &SLIDERS }, 19.).color(p.ink))
                        .on_press(|s: &mut State| s.settings = !s.settings),
                ),
        )
}

fn guide(p: Palette) -> El {
    let permission = if cfg!(target_os = "macos") {
        "Only reading selections in other apps needs Accessibility access."
    } else {
        "Selection access is optional. You can always paste instead."
    };
    row()
        .key("guide")
        .center_y()
        .gap(10.)
        .px(12.)
        .h(76.)
        .radius(12.)
        .fill(p.tint)
        .child(
            col()
                .gap(3.)
                .child(typeface(
                    "Try sample, then choose Read aloud",
                    14.,
                    600.,
                    p.ink,
                ))
                .child(label(
                    "Default voice: one 65 MB download. Your text stays on this device.",
                    13.,
                    p.ink,
                ))
                .child(label(permission, 13., p.ink)),
        )
        .child(
            p.target("dismiss-guide", "Dismiss getting started tips")
                .px(7.)
                .child(icon(&CROSS, 16.).color(p.ink))
                .on_press(|s: &mut State| {
                    s.prefs.guide_dismissed = true;
                    s.save();
                }),
        )
}

fn editor(s: &State, p: Palette, compact: bool) -> El {
    let empty = s.editor.text.is_empty();
    let count = s.editor.text.split_whitespace().count();
    let mut top = row().w_full().center_y().gap(3.).child(
        p.command(
            "file",
            if s.importing {
                "Opening…"
            } else {
                "Open file"
            },
            &FOLDER,
            State::import,
        )
        .disabled(s.importing)
        .help("Open or drop a PDF, EPUB, HTML, TXT or Markdown file"),
    );
    if empty {
        top = top.child(p.command("sample", "Try sample", &SAMPLE_ICON, |s, _| {
            s.editor.insert(SAMPLE);
            s.reset_message();
        }));
        if s.cleared {
            top = top.child(p.command("undo-clear", "Undo clear", &UNDO, |s, tx| {
                s.editor.undo();
                s.reset_message();
                tx.focus("text", false);
            }));
        }
    } else {
        top = top.child(p.command("clear", "Clear", &CROSS, |s, _| s.clear_text()));
    }
    if s.reading().is_some() {
        top = top.child(transcript::toggle(p, false));
    } else {
        top = top.child(p.target("clean", "Article cleanup")
            .checked(s.prefs.clean)
            .role("switch")
            .help("Skip menus, URLs, numeric citations and repeated page headers on future readings and exports. Your draft stays unchanged.")
            .fill(if s.prefs.clean { p.tint } else { p.wash })
            .child(label(if s.prefs.clean { "Cleanup on" } else { "Cleanup off" }, 13., p.ink))
            .on_press(|s: &mut State| { s.prefs.clean = !s.prefs.clean; s.save(); }));
    }
    top = top.child(spacer());
    if count > 0 && !compact {
        let estimate = (count as f64 * 60. / (185. * s.prefs.speed as f64 / 100.)).ceil();
        top = top
            .child(
                label(format!("≈ {}", clock(estimate)), 12., p.muted)
                    .help("Estimated listening time"),
            )
            .child(el().w(1.).h(13.).fill(p.line))
            .gap(9.);
    }
    top = top.child(label(
        format!("{count} {}", if count == 1 { "word" } else { "words" }),
        12.,
        p.muted,
    ));
    let size = s.prefs.font_size as f32;
    let input = text_input(&s.editor, TextStyle::new(size, 400.).lh(size * 1.58))
        .key("text")
        .label("Text to read aloud")
        .color(p.ink)
        .placeholder(
            if s.editor.focused {
                "Start typing…"
            } else {
                ""
            },
            p.muted,
        )
        .w_full()
        .grow(1.)
        .padding(if compact { 14. } else { 22. })
        .return_inserts_newline(true)
        .on_edit(|s: &mut State| &mut s.editor)
        .on_submit(|s: &mut State, _| s.play());
    let viewport = col()
        .key("draft-viewport")
        .grow(1.)
        .min_h(0.)
        .w_full()
        .scroll(Default::default())
        .child(input);
    let mut body = col().grow(1.).min_h(0.).w_full().child(viewport);
    if s.dropping {
        let mut hint = col()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .center()
            .gap(12.)
            .fill(p.paper)
            .child(icon(&FOLDER, 40.).color(p.signal))
            .child(typeface("Drop to open document", 20., 600., p.ink));
        if !empty {
            hint = hint.child(label("Undo to restore the current draft.", 13., p.muted));
        }
        body = body.child(hint);
    } else if empty && !s.editor.focused {
        let mut welcome = col()
            .key("welcome")
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .center()
            .gap(if compact { 9. } else { 15. });
        if !s.prefs.guide_dismissed && !s.error {
            welcome = welcome.child(guide(p));
        } else if !(compact && s.error) {
            welcome = welcome.child(ribbon(p.dark).w_full().max_w(550.).h(if compact {
                74.
            } else {
                108.
            }));
        }
        welcome = welcome
            .child(typeface(
                "Type or paste text here",
                if compact { 20. } else { 23. },
                600.,
                p.ink,
            ))
            .child(
                p.command("paste", "Paste text", &PASTE, State::paste)
                    .h(38.)
                    .px(14.)
                    .radius(10.)
                    .fill(p.paper)
                    .border(1., p.line)
                    .shadow(1., 2., Color::BLACK.alpha(0.05))
                    .child(label(
                        if cfg!(target_os = "macos") {
                            "⌘V"
                        } else {
                            "Ctrl V"
                        },
                        12.,
                        p.muted,
                    )),
            );
        body = body.child(
            welcome.child(
                p.target("paste-article", "Paste article")
                    .help("Extract the article from copied browser content and remove web clutter")
                    .child(label("Paste article", 13., p.signal))
                    .on_press(State::paste_article),
            ),
        );
    }
    col()
        .key("sheet")
        .accepts_drag(|_: &State, paths| paths.len() == 1)
        .accepts_extensions(DOCUMENTS)
        .on_drop_hover(|s: &mut State, over, _| s.dropping = over)
        .on_drop_files(|s: &mut State, paths, tx| {
            if let [path] = paths {
                s.open_text(path);
                if !s.error {
                    tx.focus("text", false);
                }
            }
        })
        .on_drop_rejected(|s: &mut State, _, _| {
            s.problem("Drop one PDF, EPUB, HTML, TXT or Markdown file.".into())
        })
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(p.paper)
        .radius(19.)
        .border(
            1.,
            if s.editor.focused || s.dropping {
                p.signal.alpha(0.65)
            } else {
                p.line
            },
        )
        .shadow(
            3.,
            10.,
            Color::BLACK.alpha(if p.dark { 0.11 } else { 0.035 }),
        )
        .padding(14.)
        .gap(9.)
        .child(top)
        .child(rule(p))
        .child(body)
}

fn transport(s: &State, p: Palette, compact: bool, reduce: bool) -> El {
    let (caption, glyph) = match s.phase {
        Phase::Preparing | Phase::Exporting => ("Cancel", &STOP),
        Phase::Playing => ("Pause", &PAUSE),
        Phase::Paused => ("Resume", &PLAY),
        Phase::Idle => ("Read aloud", &PLAY),
    };
    let mut bar = row()
        .w_full()
        .center_y()
        .gap(if compact { 8. } else { 14. });
    if s.phase == Phase::Idle {
        let default = s.prefs.model == 0;
        let name = if default { "Phonon 31M" } else { s.voice() };
        let voice = p
            .target("voice", name)
            .h(50.)
            .px(5.)
            .gap(10.)
            .help("Choose a voice")
            .child(stamp(p, if default { 0 } else { 1 + s.prefs.voice }, 38.))
            .child(
                col()
                    .gap(3.)
                    .child(typeface(name, 14., 600., p.ink))
                    .child(label("English", 12., p.muted)),
            )
            .child(icon(&CHEVRON, 15.).color(p.muted))
            .on_press(|s: &mut State| s.voices = true);
        bar = bar
            .child(voice)
            .child(p.stepper(
                "speed",
                "playback speed",
                format!("{:.1}×", s.prefs.speed as f32 / 100.),
                |s, delta| s.change_speed(delta * 10),
            ))
            .child(spacer())
            .child(
                p.command(
                    "export",
                    if compact { "WAV" } else { "Export WAV" },
                    &DOWNLOAD,
                    State::export,
                )
                .label("Export WAV")
                .help("Save audio to a new WAV file")
                .h(40.),
            );
    } else {
        let paused = s.phase == Phase::Paused;
        let navigating = s.book.is_some() && matches!(s.phase, Phase::Playing | Phase::Paused);
        let start = match (navigating, compact) {
            (true, true) => 32,
            (true, false) => 18,
            (false, true) => 12,
            _ => 0,
        };
        if start < 32 {
            bar = bar.child(trace(p, &s.levels[start..], paused, reduce));
        }
        bar = bar
            .child(
                col()
                    .gap(3.)
                    .child(typeface(clock(s.elapsed), 17., 600., p.ink))
                    .child(label(s.source, 12., p.muted)),
            )
            .child(spacer());
        if navigating {
            let jump = |id: &str, title: &str, glyph: &'static Icon, action: Move| {
                p.target(id, title)
                    .size(34., 36.)
                    .px(0.)
                    .help(title.to_owned())
                    .child(icon(glyph, 17.).color(p.ink))
                    .on_press(move |s: &mut State| s.navigate(action))
            };
            let mut group = row()
                .center_y()
                .padding(2.)
                .radius(11.)
                .fill(p.wash)
                .child(jump(
                    "previous",
                    "Previous paragraph",
                    &PREVIOUS,
                    Move::Previous,
                ))
                .child(
                    p.target("rewind", "Rewind 15 seconds")
                        .help("Rewind 15 seconds")
                        .px(6.)
                        .gap(3.)
                        .child(icon(&REWIND, 16.).color(p.ink))
                        .child(label("15s", 12., p.ink))
                        .on_press(|s: &mut State| s.navigate(Move::Back)),
                );
            if s.book
                .as_ref()
                .is_some_and(|b| b.paragraph(s.elapsed) + 1 < b.paragraphs)
            {
                group = group.child(jump("next", "Next paragraph", &NEXT, Move::Next));
            } else {
                group = group.child(
                    row()
                        .size(34., 36.)
                        .center()
                        .child(icon(&NEXT, 17.).color(p.muted.alpha(0.35))),
                );
            }
            bar = bar.child(group).child(
                p.stepper(
                    "speed",
                    "playback speed",
                    format!("{:.1}×", s.prefs.speed as f32 / 100.),
                    |s, delta| s.change_speed(delta * 10),
                )
                .help("Applies to newly generated phrases"),
            );
        }
        if matches!(s.phase, Phase::Paused | Phase::Playing) {
            bar = bar.child(
                p.command("stop", "Stop", &STOP, |s, _| s.stop())
                    .h(42.)
                    .fill(p.wash),
            );
        }
    }
    let ink = Color::srgb(0x251811);
    bar.child(
        p.target("read", caption)
            .h(48.)
            .w(if compact { 133. } else { 152. })
            .radius(14.)
            .fill(p.action)
            .hover(Color::WHITE.alpha(0.13))
            .press(Color::BLACK.alpha(0.07))
            .child(icon(glyph, 19.).color(ink))
            .child(typeface(caption, 15., 650., ink))
            .on_press(|s: &mut State| s.play()),
    )
}

fn footer(s: &State, p: Palette, compact: bool) -> El {
    let bar = row().w_full().center_y().gap(7.).min_h(32.);
    if let Some(book) = &s.book
        && s.phase == Phase::Idle
        && (!s.settings || s.error)
    {
        let note = if s.error {
            s.error_message.clone()
        } else {
            format!(
                "{}  ·  {}  ·  Paragraph {} of {}",
                s.source,
                clock(s.elapsed),
                book.paragraph(s.elapsed) + 1,
                book.paragraphs
            )
        };
        return bar
            .child(
                label(&note, 13., if s.error { p.alert } else { p.muted })
                    .help(note)
                    .grow(1.)
                    .min_w(0.)
                    .wrap()
                    .max_lines(2),
            )
            .child(
                p.command("continue", "Resume", &PLAY, |s, _| s.navigate(Move::Resume))
                    .fill(p.tint)
                    .help("Continue the last reading on the current output"),
            )
            .child(
                p.target("forget", "Forget reading")
                    .px(6.)
                    .help("Forget reading")
                    .child(icon(&CROSS, 16.).color(p.muted))
                    .on_press(|s: &mut State| s.forget()),
            );
    }
    if s.error {
        return bar
            .child(
                label(&s.error_message, 13., p.alert)
                    .grow(1.)
                    .min_w(0.)
                    .wrap()
                    .max_lines(3)
                    .help(&s.error_message),
            )
            .child(
                p.target("dismiss", "Dismiss")
                    .child(label("Dismiss", 13., p.ink))
                    .on_press(|s: &mut State| s.reset_message()),
            );
    }
    if s.settings {
        return bar
            .child(label(
                format!("Voxly {}", env!("CARGO_PKG_VERSION")),
                12.,
                p.muted,
            ))
            .child(spacer())
            .child(
                p.target("quit", "Quit Voxly")
                    .child(label("Quit Voxly", 13., p.ink))
                    .on_press(|_: &mut State, tx: &mut Tx| tx.quit()),
            );
    }
    let message = if s.phase != Phase::Idle && !s.language.is_empty() {
        s.language.clone()
    } else if let Some(book) = &s.book
        && matches!(s.phase, Phase::Paused | Phase::Playing)
    {
        format!(
            "{}  ·  Paragraph {} of {}",
            s.status,
            book.paragraph(s.elapsed) + 1,
            book.paragraphs
        )
    } else if s.status.is_empty() {
        match (s.prefs.model, s.cached) {
            (0, true) => "On device".to_string(),
            (0, false) => "65 MB download on first use".to_string(),
            _ => "On device · Noncommercial".to_string(),
        }
    } else if s.phase == Phase::Idle && s.elapsed > 0. {
        format!("{}  ·  {}", s.status, clock(s.elapsed))
    } else {
        s.status.clone()
    };
    let mut bar = bar
        .child(
            icon(
                if s.status.is_empty() {
                    &LOCK
                } else if s.phase == Phase::Idle {
                    &CHECK
                } else {
                    &SOUND
                },
                15.,
            )
            .color(p.muted),
        )
        .child(label(message, 12., p.muted).max_lines(1))
        .child(spacer());
    if let Some(minutes) = s.shelf.remaining() {
        bar = bar.child(
            p.target("cancel-sleep", "Cancel sleep timer")
                .child(label(format!("Sleep in {minutes} min  ×"), 13., p.signal))
                .on_press(|s: &mut State| s.sleep_minutes(0)),
        );
    } else if s.shortcuts_unavailable {
        bar = bar.child(
            p.target("shortcut-help", "Shortcut help")
                .child(label("Shortcut setup", 12., p.muted))
                .on_press(|s: &mut State| s.settings = true),
        );
    } else {
        let playing = matches!(s.phase, Phase::Playing | Phase::Paused);
        let hint = if playing {
            "Pause / resume"
        } else if compact {
            "Selection"
        } else {
            "Read selection"
        };
        bar = bar
            .child(label(hint, 12., p.muted))
            .child(shortcut(p, if playing { "Space" } else { "V" }));
    }
    bar
}

pub(super) fn reader(s: &State, cx: &mut Cx<State>) -> El {
    let p = Palette::new(
        s.prefs.appearance.dark(cx.system_dark()),
        cx.system_increased_contrast(),
    );
    let (w, h) = cx.window_size();
    let compact = w < 710. || h < 600.;
    let gap = if compact { 12. } else { 20. };
    let width = (w - 2. * if compact { 18. } else { 28. }).min(900.);
    let mut content = col()
        .w(width)
        .h((h - 2. * gap).min(900.))
        .gap(gap)
        .child(header(s, p));
    if s.settings {
        content = content.child(panels::settings(s, p, compact));
    } else if s.voices {
        content = content.child(panels::voices(s, p, compact));
    } else if s.show_shelf {
        content = content.child(shelf::panel(s, p, compact));
    } else if let Some(book) = s.reading().filter(|book| book.visible) {
        content = content.child(transcript::panel(s, book, p));
    } else {
        content = content.child(editor(s, p, compact));
    }
    if (!s.voices && !s.settings && !s.show_shelf) || s.active.is_some() {
        content = content.child(transport(s, p, compact, cx.system_reduced_motion()));
    }
    content = content.child(rule(p)).child(footer(s, p, compact));
    let window = col()
        .key("window")
        .w_full()
        .h_full()
        .center()
        .fill(p.base)
        .child(content);
    if !s.settings && !s.voices && !s.show_shelf && !s.read_along() && s.editor.text.is_empty() {
        window.on_paste(State::insert_paste)
    } else {
        window
    }
}

#[test]
fn getting_started_is_optional_and_restorable() {
    let prefs: Preferences = serde_json::from_str(r#"{"speed":110}"#).unwrap();
    assert!(!prefs.auto_updates);
    let mut ui = rune::Runtime::new(
        State {
            prefs,
            ..State::default()
        },
        reader,
        (600., 530.),
        rune::Env {
            system_dark: false,
            scale: 1.,
        },
    );
    ui.frame(0.);
    assert!(ui.find("dismiss-guide").is_some());
    for key in ["sample", "file", "paste", "paste-article", "text", "read"] {
        assert!(ui.find(key).is_some(), "missing {key}");
    }
    ui.click("dismiss-guide");
    ui.frame(0.016);
    assert!(ui.find("guide").is_none());
    assert!(Preferences::load().unwrap().guide_dismissed);
    ui.click("settings");
    ui.click("toggle-guide");
    ui.click("settings");
    ui.frame(0.016);
    assert!(ui.find("dismiss-guide").is_some());
    let restored = Preferences::load().unwrap();
    assert!(!restored.guide_dismissed);
    assert_eq!(restored.speed, 110);
    ui.click("text");
    ui.paste("My own words");
    ui.frame(0.016);
    assert_eq!(ui.state.editor.text, "My own words");
    assert!(ui.find("guide").is_none());
}

pub(super) fn hud(h: &Hud, cx: &mut Cx<Hud>) -> El {
    let p = Palette::new(
        h.appearance.dark(cx.system_dark()),
        cx.system_increased_contrast(),
    );
    let paused = h.phase == Phase::Paused;
    let mut open = p.target("open", "Open Voxly").px(5.).h(40.).gap(11.);
    if h.phase == Phase::Preparing {
        open = open
            .child(icon(&LOGO, 29.).color(p.action))
            .child(label(&h.status, 12., p.ink));
    } else {
        open = open
            .child(trace(
                p,
                &h.levels[if h.navigable { 24 } else { 18 }..],
                paused,
                cx.system_reduced_motion(),
            ))
            .child(label(
                if paused {
                    "Paused".into()
                } else {
                    clock(h.seconds)
                },
                14.,
                p.ink,
            ));
    }
    let mut pill = row()
        .key("hud")
        .w_full()
        .h_full()
        .center_y()
        .px(10.)
        .gap(5.)
        .radius(29.)
        .fill(p.paper)
        .border(1., p.line)
        .child(open.on_press(|h: &mut Hud| h.app.open()))
        .child(spacer());
    if matches!(h.phase, Phase::Playing | Phase::Paused) {
        if h.navigable {
            pill = pill.child(
                p.target("rewind", "Rewind 15 seconds")
                    .help("Rewind 15 seconds")
                    .px(2.)
                    .gap(2.)
                    .child(icon(&REWIND, 16.).color(p.ink))
                    .child(label("15", 12., p.ink))
                    .on_press(|h: &mut Hud| h.app.update(|s, _| s.navigate(Move::Back))),
            );
        }
        pill = pill.child(
            p.target("toggle", if paused { "Resume" } else { "Pause" })
                .size(38., 38.)
                .px(0.)
                .radius(19.)
                .fill(p.action)
                .child(icon(if paused { &PLAY } else { &PAUSE }, 17.).color(Color::srgb(0x251811)))
                .on_press(|h: &mut Hud| h.app.update(|s, _| s.action(Action::Toggle))),
        );
    }
    pill.child(
        p.target("stop", "Stop")
            .size(36., 36.)
            .px(0.)
            .radius(18.)
            .child(icon(&STOP, 17.).color(p.ink))
            .on_press(|h: &mut Hud| h.app.update(|s, _| s.stop())),
    )
}
