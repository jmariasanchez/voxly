use super::*;

fn surface(p: Palette) -> El {
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(p.paper)
        .border(1., p.line)
        .radius(19.)
        .padding(20.)
        .gap(15.)
        .scroll(Default::default())
}

fn listen(s: &State, p: Palette, model: usize, index: usize) -> El {
    let active = s.preview == Some((model, index));
    let name = if model == 0 {
        "Phonon 31M"
    } else {
        MODELS[model].voices[index]
    };
    let exporting = s.active.is_some() && s.export;
    let title = if exporting {
        "Preview available after export".into()
    } else if active {
        "Stop preview".into()
    } else {
        format!("Preview {name}")
    };
    p.target(&format!("preview-{model}-{index}"), &title)
        .help(title)
        .disabled(exporting)
        .size(32., 32.)
        .px(0.)
        .radius(16.)
        .fill(if active { p.tint } else { p.wash })
        .child(icon(if active { &STOP } else { &PLAY }, 15.).color(p.ink))
        .on_press(move |s: &mut State| s.preview_voice(model, index))
}

pub(super) fn voices(s: &State, p: Palette, compact: bool) -> El {
    let local = s.prefs.local.is_some()
        || crate::storage::env("MODEL_DIR").is_some_and(|path| !path.is_empty());
    let default = s.prefs.model == 0;
    let asset = if s.cached {
        "On device"
    } else {
        "65 MB on first use"
    };
    let default_row = row()
        .w_full()
        .center_y()
        .gap(12.)
        .child(stamp(p, 0, 44.))
        .child(
            col()
                .gap(5.)
                .child(typeface("Phonon 31M", 16., 600., p.ink))
                .child(label(format!("{asset}  ·  Apache 2.0"), 12., p.muted)),
        )
        .child(spacer())
        .child(listen(s, p, 0, 0))
        .child(
            p.command(
                "use-default",
                if default { "Selected" } else { "Use voice" },
                &CHECK,
                |s, _| s.select(0, 0),
            )
            .fill(if default { p.tint } else { p.wash })
            .checked(default),
        );
    let folder = p
        .command(
            "folder",
            if local {
                "Change folder"
            } else {
                "Choose folder"
            },
            &FOLDER,
            |s, tx| s.choose_folder(tx, s.prefs.voice),
        )
        .fill(p.wash);
    let mut list = surface(p)
        .gap(if compact { 12. } else { 17. })
        .child(typeface("English voices", 21., 650., p.ink))
        .child(default_row)
        .child(rule(p))
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    col()
                        .gap(5.)
                        .child(typeface("Phonon 4.5M", 16., 600., p.ink))
                        .child(label(
                            "11.8 MB  ·  CC BY-NC 4.0  ·  Noncommercial only",
                            12.,
                            p.muted,
                        )),
                )
                .child(spacer())
                .child(folder),
        );
    if !local {
        list = list.child(
            row()
                .w_full()
                .center_y()
                .gap(12.)
                .child(
                    label(
                        "Accept Gradium’s terms, then download the voice files.",
                        13.,
                        p.muted,
                    )
                    .wrap()
                    .grow(1.),
                )
                .child(
                    p.target("get-model", "Get model on Hugging Face")
                        .help("Open Gradium’s model page in your browser")
                        .child(label("Hugging Face ↗", 13., p.signal))
                        .on_press(|s: &mut State, tx: &mut Tx| {
                            if let Err(e) =
                                tx.open_url("https://huggingface.co/gradium/phonon-4.5m-en-9voices")
                            {
                                s.problem(format!("Cannot open model page: {e}"));
                            }
                        }),
                ),
        );
    }
    for group in 0..3 {
        let mut line = row().w_full().center_y().gap(10.);
        for index in group * 3..group * 3 + 3 {
            let name = MODELS[1].voices[index];
            let selected = !default && index == s.prefs.voice;
            let mut button = p
                .target(&format!("voice-{index}"), name)
                .grow(1.)
                .w(0.)
                .h(44.)
                .checked(selected)
                .child(stamp(p, index + 1, 28.))
                .child(label(name, 13., p.ink))
                .child(spacer())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if local {
                        s.select(1, index)
                    } else {
                        s.choose_folder(tx, index)
                    }
                });
            if !local {
                button = button
                    .help("Choose the downloaded voice folder")
                    .child(icon(&LOCK, 14.).color(p.muted));
            } else if selected {
                button = button.child(icon(&CHECK, 16.).color(p.signal));
            }
            let mut item = row()
                .center_y()
                .grow(1.)
                .w(0.)
                .radius(11.)
                .border(1., if selected { p.signal } else { p.line })
                .child(button);
            if local {
                item = item.child(listen(s, p, 1, index)).child(el().w(5.));
            }
            line = line.child(item);
        }
        list = list.child(line);
    }
    list
}

pub(super) fn settings(s: &State, p: Palette, compact: bool) -> El {
    let mut choices = row().gap(2.).padding(3.).radius(11.).fill(p.wash);
    for (key, title, theme) in [
        ("system", "System", Appearance::System),
        ("light", "Light", Appearance::Light),
        ("dark", "Dark", Appearance::Dark),
    ] {
        choices = choices.child(
            p.segment(key, title, None, s.prefs.appearance == theme)
                .on_press(move |s: &mut State| {
                    s.prefs.appearance = theme;
                    s.update_hud();
                    s.save();
                }),
        );
    }
    let size = p.stepper(
        "size",
        "reader text size",
        format!("{} pt", s.prefs.font_size),
        |s, delta| {
            s.prefs.font_size = (s.prefs.font_size as i16 + 2 * delta).clamp(15, 31) as u8;
            s.save();
        },
    );
    let switch = p
        .target("show-player", "Show floating player")
        .role("switch")
        .checked(s.prefs.hud)
        .size(46., 27.)
        .radius(14.)
        .px(3.)
        .gap(0.)
        .fill(if s.prefs.hud { p.action } else { p.muted })
        .child(if s.prefs.hud { spacer() } else { el() })
        .child(el().size(21., 21.).radius(11.).fill(Color::WHITE))
        .child(if s.prefs.hud { el() } else { spacer() })
        .on_press(|s: &mut State| s.toggle_hud());
    let setting = |name: &str, control: El| {
        row()
            .w_full()
            .min_h(32.)
            .center_y()
            .child(label(name, 14., p.ink))
            .child(spacer())
            .child(control)
    };
    let mut panel = surface(p)
        .gap(if compact { 8. } else { 14. })
        .child(typeface("Settings", 21., 650., p.ink))
        .child(setting("Appearance", choices))
        .child(setting("Reader text size", size))
        .child(setting("Floating player", switch))
        .child(setting(
            "Getting started tips",
            p.target("toggle-guide", "Show tips in the empty reader")
                .role("switch")
                .checked(!s.prefs.guide_dismissed)
                .fill(if s.prefs.guide_dismissed {
                    p.wash
                } else {
                    p.tint
                })
                .child(label(
                    if s.prefs.guide_dismissed {
                        "Show tips"
                    } else {
                        "Hide tips"
                    },
                    13.,
                    p.ink,
                ))
                .on_press(|s: &mut State| {
                    s.prefs.guide_dismissed = !s.prefs.guide_dismissed;
                    s.save();
                }),
        ))
        .child(super::updates::controls(s, p))
        .child(rule(p))
        .child(typeface("Keyboard shortcuts", 16., 600., p.ink));
    let binding = |name: &str, keys: El| {
        row()
            .w_full()
            .h(if compact { 24. } else { 26. })
            .center_y()
            .child(label(name, 13., p.ink))
            .child(spacer())
            .child(keys)
    };
    let cmd = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    let command = |title: &str, key: &str| {
        binding(
            title,
            row().gap(4.).child(keycap(p, cmd)).child(keycap(p, key)),
        )
    };
    let column = || col().grow(1.).w(0.).gap(if compact { 2. } else { 5. });
    let mut playback = column();
    if s.shortcuts_unavailable {
        panel = panel.child(label("Global shortcuts unavailable. Use the tray or bind voxly selection and voxly toggle in your desktop settings.",13.,p.muted).w_full().wrap());
    } else {
        playback = playback
            .child(binding("Read selection", shortcut(p, "V")))
            .child(binding("Pause or resume", shortcut(p, "Space")));
    }
    playback = playback
        .child(command("Read aloud", "Enter"))
        .child(command("Bookmark sentence", "B"))
        .child(command("Rewind 15 seconds", "J"))
        .child(command("Previous / next paragraph", "[ / ]"))
        .child(binding("Stop playback", keycap(p, "Esc")));
    let files = column()
        .child(command("Read along / draft", "L"))
        .child(command("Library", "U"))
        .child(command("Open file", "O"))
        .child(command("Export WAV", "S"))
        .child(command("Settings", ","))
        .child(command("Close window", "W"))
        .child(command("Quit Voxly", "Q"));
    panel.child(row().w_full().gap(32.).child(playback).child(files))
}
