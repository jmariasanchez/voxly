use super::*;
use rune::{Color, Cursor, Cx, El, Icon, TextStyle, col, el, icon, row, text, text_input};

const INK: u32 = 0xf7f5f1;
const MUTED: u32 = 0xadaeb8;
const BG: u32 = 0x19191d;
const PANEL: u32 = 0x222227;
const LINE: u32 = 0x39393f;
const ACCENT: u32 = 0xff7256;

fn c(rgb: u32) -> Color {
    Color::srgb(rgb)
}
fn label(value: impl Into<String>, size: f32, color: u32) -> El {
    text(value.into())
        .font(TextStyle::new(size, 500.))
        .color(c(color))
}
fn spacer() -> El {
    el().grow(1.)
}
fn rule() -> El {
    el().h(1.).w_full().fill(c(LINE))
}

static PLAY: Icon = Icon {
    name: "vox-play",
    view: 24.,
    body: r#"<path fill="currentColor" d="M6 4Q6 2 8 3L21 11Q22 12 21 13L8 21Q6 22 6 20Z"/>"#,
};
static PAUSE: Icon = Icon {
    name: "vox-pause",
    view: 24.,
    body: r#"<path fill="currentColor" d="M5 4H10V20H5Z M14 4H19V20H14Z"/>"#,
};
static STOP: Icon = Icon {
    name: "vox-stop",
    view: 24.,
    body: r#"<rect x="5" y="5" width="14" height="14" rx="2" fill="currentColor"/>"#,
};
static LOGO: Icon = Icon {
    name: "vox-logo",
    view: 128.,
    body: r#"<path d="M28 43V57 M46 51V77 M64 62V94 M82 34V74 M100 44V54" fill="none" stroke="currentColor" stroke-width="11" stroke-linecap="round"/>"#,
};
static DOWNLOAD: Icon = Icon {
    name: "vox-save",
    view: 24.,
    body: r#"<path d="M12 3V15M7 10L12 15L17 10M4 15V20H20V15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn target(key: &str, name: &str) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .center()
        .gap(7.)
        .h(34.)
        .px(11.)
        .radius(9.)
        .hover(c(LINE))
        .focus_ring(2., 2., c(ACCENT))
}
fn button(key: &str, name: &str, action: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    target(key, name)
        .child(label(name, 13., INK))
        .on_press(action)
}
fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
fn meter(level: f32) -> El {
    let mut bars = row().center_y().gap(3.).h(26.).w(46.);
    for (i, weight) in [0.26, 0.72, 0.42, 1., 0.55, 0.82, 0.36, 0.17]
        .into_iter()
        .enumerate()
    {
        bars = bars.child(
            el().key(format!("bar-{i}"))
                .w(3.)
                .h(3. + 20. * weight * (level * 2.4).min(1.))
                .radius(1.5)
                .fill(c(ACCENT)),
        );
    }
    bars
}

pub(super) fn hud(h: &Hud, _: &mut Cx<Hud>) -> El {
    let paused = h.phase == Phase::Paused;
    let title = match h.phase {
        Phase::Preparing => "Preparing".into(),
        Phase::Exporting => "Saving".into(),
        Phase::Paused => "Paused".into(),
        _ => clock(h.seconds),
    };
    let mut pill = row()
        .key("hud")
        .w_full()
        .h_full()
        .center_y()
        .px(10.)
        .gap(4.)
        .radius(27.)
        .fill(c(BG))
        .border(1., c(0x4b4b50))
        .child(
            target("open", "Open Vox")
                .child(meter(if paused { 0. } else { h.level }))
                .child(label(title, 13., INK))
                .on_press(|h: &mut Hud| h.app.open()),
        )
        .child(spacer());
    if matches!(h.phase, Phase::Playing | Phase::Paused) {
        pill = pill.child(
            target("toggle", if paused { "Resume" } else { "Pause" })
                .size(34., 34.)
                .px(0.)
                .radius(17.)
                .fill(c(ACCENT))
                .hover(c(0xff9274))
                .child(icon(if paused { &PLAY } else { &PAUSE }, 16.).color(c(BG)))
                .on_press(|h: &mut Hud| h.app.update(|s, _| s.action(Action::Toggle))),
        );
    }
    pill.child(
        target("stop", "Stop")
            .size(34., 34.)
            .px(0.)
            .radius(17.)
            .child(icon(&STOP, 18.).color(c(INK)))
            .on_press(|h: &mut Hud| h.app.update(|s, _| s.stop())),
    )
}

fn header(s: &State) -> El {
    let mut bar = row()
        .w_full()
        .center_y()
        .gap(5.)
        .child(icon(&LOGO, 38.).color(c(ACCENT)))
        .child(text("Vox").font(TextStyle::new(23., 650.)).color(c(INK)))
        .child(spacer());
    for (key, title, page) in [("reader", "Reader", false), ("voices", "Voices", true)] {
        let mut tab = button(key, title, move |s, _| s.voices = page);
        if s.voices == page {
            tab = tab.fill(c(LINE));
        }
        bar = bar.child(tab);
    }
    bar
}

fn voices(s: &State) -> El {
    let tiny = &MODELS[1];
    let selected = s.prefs.model == 1;
    let available = s.prefs.local.is_some() || std::env::var_os("VOX_MODEL_DIR").is_some();
    let mut list = col().grow(1.).gap(14.)
        .child(label("English voices", 19., INK))
        .child(row().w_full().center_y().padding(14.).radius(12.).fill(c(PANEL)).gap(10.)
            .child(col().gap(6.).child(label("Phonon 31M", 16., INK))
                .child(label("65 MB on first use   ·   Apache 2.0", 13., MUTED)))
            .child(spacer())
            .child(button("use-default", if selected {"Use default"} else {"Selected"}, |s,_| s.select(0,0)).fill(c(LINE))))
        .child(row().w_full().center_y().child(label("Phonon 4.5M",16., INK)).child(spacer())
            .child(button("folder", if available {"Change folder"} else {"Choose folder"}, |s, tx| s.choose_folder(tx, s.prefs.voice)).fill(c(LINE))))
        .child(label("11.8 MB   ·   CC BY-NC 4.0   ·   Noncommercial use only", 13., MUTED))
        .child(label("Accept Gradium’s terms on Hugging Face, then choose the downloaded phonon-4.5m-en-9voices folder.", 13., MUTED).w_full().wrap());
    for group in 0..3 {
        let mut line = row().gap(8.).w_full();
        for index in group * 3..group * 3 + 3 {
            let name = tiny.voices[index];
            let option = button(&format!("voice-{index}"), name, move |s, tx| {
                if available {
                    s.select(1, index)
                } else {
                    s.choose_folder(tx, index)
                }
            })
            .grow(1.)
            .w(0.)
            .fill(c(if selected && s.prefs.voice == index {
                0x8a3a2c
            } else {
                PANEL
            }));
            line = line.child(option);
        }
        list = list.child(line);
    }
    list.min_h(0.).scroll(Default::default())
}

fn editor(s: &State) -> El {
    let count = s.editor.text.split_whitespace().count();
    let mut top =
        row()
            .center_y()
            .gap(4.)
            .w_full()
            .child(button("file", "Open text", State::import));
    if s.editor.text.is_empty() {
        top = top.child(button("sample", "Try sample", |s, _| {
            s.editor = TextEdit::new(SAMPLE);
            s.error = false;
            s.status.clear()
        }));
    } else {
        top = top.child(button("clear", "Clear", |s, _| {
            s.editor = TextEdit::default()
        }));
    }
    top = top.child(spacer()).child(label(
        format!("{count} {}", if count == 1 { "word" } else { "words" }),
        12.,
        MUTED,
    ));
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(c(PANEL))
        .radius(16.)
        .border(1., c(LINE))
        .padding(13.)
        .gap(10.)
        .child(top)
        .child(rule())
        .child(
            text_input(&s.editor, TextStyle::new(18., 400.).lh(29.))
                .key("text")
                .label("Text to read aloud")
                .placeholder("Type or paste something to read aloud…", c(0x9898a3))
                .color(c(INK))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .padding(10.)
                .return_inserts_newline(true)
                .on_edit(|s: &mut State| &mut s.editor)
                .on_submit(|s: &mut State, _| s.play()),
        )
}

fn controls(s: &State) -> El {
    let (caption, glyph) = match s.phase {
        Phase::Preparing | Phase::Exporting => ("Cancel", &STOP),
        Phase::Playing => ("Pause", &PAUSE),
        Phase::Paused => ("Resume", &PLAY),
        Phase::Idle => ("Read aloud", &PLAY),
    };
    let mut bar = row().w_full().center_y().gap(8.);
    if s.phase == Phase::Idle {
        let name = if s.prefs.model == 0 {
            "Phonon 31M"
        } else {
            s.voice()
        };
        bar = bar
            .child(button("voice", name, |s, _| s.voices = true).fill(c(PANEL)))
            .child(
                row()
                    .center_y()
                    .radius(9.)
                    .fill(c(PANEL))
                    .child(button("slower", "−", |s, _| s.change_speed(-10)).label("Slower"))
                    .child(label(
                        format!("{:.1}×", s.prefs.speed as f32 / 100.),
                        13.,
                        INK,
                    ))
                    .child(button("faster", "+", |s, _| s.change_speed(10)).label("Faster")),
            )
            .child(spacer())
            .child(
                target("export", "Export WAV")
                    .on_press(State::export)
                    .child(icon(&DOWNLOAD, 16.).color(c(INK)))
                    .child(label("WAV", 13., INK)),
            );
    } else {
        bar = bar
            .child(meter(if s.phase == Phase::Paused {
                0.
            } else {
                s.level
            }))
            .child(label(clock(s.elapsed), 15., INK))
            .child(spacer());
        if matches!(s.phase, Phase::Playing | Phase::Paused) {
            bar = bar.child(button("stop", "Stop", |s, _| s.stop()).fill(c(LINE)));
        }
    }
    bar.child(
        target("read", caption)
            .h(44.)
            .px(18.)
            .radius(12.)
            .fill(c(ACCENT))
            .hover(c(0xff9076))
            .child(icon(glyph, 17.).color(c(BG)))
            .child(label(caption, 14., BG))
            .on_press(|s: &mut State| s.play()),
    )
}

pub(super) fn reader(s: &State, _: &mut Cx<State>) -> El {
    let mut root = col()
        .key("window")
        .w_full()
        .h_full()
        .fill(c(BG))
        .padding(24.)
        .gap(16.)
        .child(header(s));
    if s.voices {
        root = root.child(voices(s));
    } else {
        root = root.child(editor(s)).child(controls(s));
    }
    if s.error {
        root = root.child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(
                    label(&s.status, 13., 0xffac98)
                        .grow(1.)
                        .min_w(0.)
                        .wrap()
                        .max_lines(3),
                )
                .child(button("dismiss", "Dismiss", |s, _| {
                    s.status.clear();
                    s.error = false;
                })),
        );
    } else if !s.voices {
        let message = if s.status.is_empty() {
            if s.prefs.model == 0 {
                "Local speech   ·   65 MB model download on first use".to_string()
            } else {
                "Local speech   ·   Noncommercial voice".into()
            }
        } else if s.phase == Phase::Idle && s.elapsed > 0. {
            format!("{}   ·   {}", s.status, clock(s.elapsed))
        } else {
            s.status.clone()
        };
        root = root.child(label(message, 12., MUTED));
    }
    let help = if s.shortcuts_unavailable {
        "Shortcuts unavailable. Use the tray or vox selection."
    } else if cfg!(target_os = "macos") {
        "Read selection    ⌃⌥V       Pause    ⌃⌥Space"
    } else {
        "Read selection   Ctrl+Alt+V      Pause   Ctrl+Alt+Space"
    };
    root.child(rule()).child(
        row()
            .w_full()
            .center_y()
            .gap(6.)
            .child(label(help, 12., MUTED))
            .child(spacer())
            .child(
                button(
                    "hud",
                    if s.prefs.hud { "HUD on" } else { "HUD off" },
                    |s, _| {
                        s.prefs.hud = !s.prefs.hud;
                        s.update_hud();
                        if s.prefs.hud
                            && s.active.is_some()
                            && let Some(hud) = &s.hud
                        {
                            hud.show();
                        }
                        s.save();
                    },
                )
                .fill(c(PANEL)),
            )
            .child(button("quit", "Quit", |_, tx| tx.quit())),
    )
}
