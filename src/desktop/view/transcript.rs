use super::*;
use rune::{GrowthSpec, ScrollSource, TextHighlight};

pub(super) fn toggle(p: Palette, visible: bool) -> El {
    let (name, glyph) = if visible {
        ("Back to draft", &DRAFT)
    } else {
        ("Read along", &SAMPLE_ICON)
    };
    let shortcut = if cfg!(target_os = "macos") {
        "⌘L"
    } else {
        "Ctrl+L"
    };
    p.command("read-along", name, glyph, |s, _| s.toggle_read_along())
        .fill(if visible { p.paper } else { p.tint })
        .help(format!("{name} ({shortcut})"))
}

fn sentence(s: &State, index: usize, p: Palette) -> El {
    let Some(book) = s.reading() else { return el() };
    let Some((_, line)) = book.script.row(index) else {
        return el();
    };
    let size = s.prefs.font_size as f32;
    let current = book.current_line(s.elapsed) == index;
    let mut words = line;
    let mut range = 0..line.len();
    if current && let Some(mark) = book.highlights.get(&book.cursor(s.elapsed)) {
        words = &mark.text;
        range = mark.range.clone();
    }
    let mut body = text(words.to_owned())
        .font(TextStyle::new(size, 430.).lh(size * 1.55))
        .color(p.muted)
        .wrap()
        .min_w(0.)
        .grow(1.);
    if current {
        body = body.text_highlight(
            TextHighlight::new(range, p.tint)
                .key("spoken")
                .color(p.ink)
                .pad(3.)
                .radius(5.),
        );
    }
    let marker = if current {
        icon(&SOUND, 19.).color(p.signal)
    } else {
        label((index + 1).to_string(), 12., p.muted)
    };
    row()
        .w_full()
        .gap(9.)
        .px(10.)
        .py(9.)
        .radius(11.)
        .role("button")
        .label(format!("Read from sentence {}: {words}", index + 1))
        .checked(current)
        .focusable(true)
        .focus_ring(2., -2., p.signal)
        .cursor(Cursor::Pointer)
        .hover(p.ink.alpha(0.045))
        .press(p.ink.alpha(0.08))
        .child(
            row()
                .w(if book.script.len() > 999 { 48. } else { 30. })
                .h(size * 1.55)
                .center()
                .child(marker),
        )
        .child(body)
        .on_press(move |s: &mut State| s.navigate(Move::Sentence(index)))
}

pub(super) fn panel(s: &State, book: &Book, p: Palette) -> El {
    let index = book.current_line(s.elapsed);
    let count = book.script.len();
    let title = if book.follow {
        "Following"
    } else {
        "Follow voice"
    };
    let follow = p
        .target("follow", title)
        .checked(book.follow)
        .fill(if book.follow { p.wash } else { p.tint })
        .help(if book.follow {
            "Turn off automatic scrolling"
        } else {
            "Return to the current phrase"
        })
        .child(icon(&FOLLOW, 16.).color(p.signal))
        .child(label(title, 13., p.ink))
        .on_press(|s: &mut State, tx: &mut Tx| {
            if let Some(book) = &mut s.book {
                book.follow = !book.follow;
                s.reveal_phrase(tx);
            }
        });
    let toolbar = row()
        .w_full()
        .center_y()
        .gap(14.)
        .child(toggle(p, true))
        .child(spacer())
        .child(label(
            format!("Sentence {} of {count}", index + 1),
            12.,
            p.muted,
        ))
        .child(follow);
    let rows = col()
        .key("sentences")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            s.prefs.font_size as f32 * 2.5 + 18.,
            |_: &State, i| format!("sentence-{i}").into(),
            move |s: &State, i| sentence(s, i, p),
        )
        // A reading's rows never reorder. Avoid scanning every sentence on audio ticks.
        .virtual_rows_version(count);
    let mut viewport = col()
        .key("transcript")
        .grow(1.)
        .min_h(0.)
        .w_full()
        .scroll(Default::default())
        .on_mount(|s: &mut State, tx: &mut Tx| s.reveal_phrase(tx))
        .child(rows);
    if let (Some(handle), Some(token)) = (s.handle.clone(), s.active.clone()) {
        // Keep observing while browsing so the last wheel gesture isn't replayed on refollow.
        let following = book.follow;
        viewport = viewport.on_scroll_offset(move |pos| {
            if following && pos.source == ScrollSource::Direct {
                let token = token.clone();
                handle.update(move |s, _| {
                    if s.current(&token)
                        && let Some(book) = &mut s.book
                    {
                        book.follow = false;
                    }
                });
            }
        });
    }
    col()
        .key("read-along-sheet")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(p.paper)
        .radius(19.)
        .border(1., p.line)
        .padding(14.)
        .gap(9.)
        .child(toolbar)
        .child(
            row().w_full().h(2.).fill(p.line).child(
                el().h(2.)
                    .w_frac((index + 1) as f32 / count as f32)
                    .fill(p.signal),
            ),
        )
        .child(viewport)
}
