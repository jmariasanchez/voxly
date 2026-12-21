use super::{Palette, State, label, rule, spacer, typeface};
use rune::{El, col, row};

fn title(text: &str) -> String {
    let mut chars = text.chars();
    let mut title: String = chars
        .by_ref()
        .take(64)
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        title.push('…');
    }
    title
}

pub(super) fn panel(s: &State, p: Palette, compact: bool) -> El {
    let shelf = &s.shelf;
    let exporting = s.active.is_some() && s.export;
    let empty = s.editor.text.trim().is_empty();
    let button = |key: &str, name: &str| {
        p.target(key, name)
            .fill(p.wash)
            .child(label(name, 13., p.ink))
    };
    let section = |name: &str| typeface(name, 16., 600., p.ink);
    let hint = |value: &str| label(value, 13., p.muted).w_full().wrap();
    let remaining = shelf.remaining();
    let mut timer = row()
        .w_full()
        .center_y()
        .gap(5.)
        .child(section(&remaining.map_or_else(
            || "Sleep timer".into(),
            |n| format!("Sleep · {n} min"),
        )))
        .child(spacer());
    for minutes in [15, 30, 60, 0] {
        let name = if minutes == 0 {
            "Off".into()
        } else {
            format!("{minutes}m")
        };
        timer = timer.child(
            button(&format!("sleep-{minutes}"), &name)
                .disabled(minutes == 0 && remaining.is_none())
                .on_press(move |s: &mut State| s.sleep_minutes(minutes)),
        );
    }
    let mut panel = col()
        .key("shelf-panel")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(p.paper)
        .border(1., p.line)
        .radius(19.)
        .padding(if compact { 14. } else { 20. })
        .gap(12.)
        .scroll(Default::default())
        .child(timer)
        .child(rule(p))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .child(section(&format!("Queue · {}", shelf.queue.len())))
                .child(spacer())
                .child(
                    button("queue-draft", "+ Draft")
                        .disabled(empty)
                        .on_press(State::queue_editor),
                )
                .child(
                    button(
                        "play-queue",
                        if shelf.advancing {
                            "Play next"
                        } else {
                            "Play queue"
                        },
                    )
                    .fill(p.tint)
                    .disabled(exporting || shelf.queue.is_empty())
                    .on_press(State::play_queue),
                ),
        )
        .child(hint(
            "This session only. Add drafts or imported text, then play in order.",
        ));
    for (i, text) in shelf.queue.iter().enumerate() {
        panel = panel.child(
            row()
                .w_full()
                .center_y()
                .gap(10.)
                .child(label(format!("{:02}", i + 1), 12., p.signal))
                .child(label(title(text), 14., p.ink).min_w(0.).grow(1.).wrap())
                .child(
                    button(&format!("unqueue-{i}"), "Remove").on_press(move |s: &mut State| {
                        s.shelf.queue.remove(i);
                    }),
                ),
        );
    }
    panel = panel.child(rule(p))
        .child(row().w_full().center_y().gap(7.).child(section("Saved")).child(spacer())
            .child(button("save-draft", "Save draft").disabled(empty).on_press(|s: &mut State| s.save_book(false)))
            .child(button("save-bookmark", "Bookmark").fill(p.tint).disabled(!s.can_bookmark()).on_press(|s: &mut State| s.save_book(true))))
        .child(hint("Save draft stores the full draft on this device. Bookmark saves the current reading and sentence. Saved books remember your place."));
    for (i, b) in shelf.saved.iter().enumerate() {
        let mut card = col()
            .w_full()
            .gap(8.)
            .padding(12.)
            .radius(13.)
            .fill(p.base)
            .child(typeface(title(&b.text), 14., 600., p.ink).w_full().wrap())
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.)
                    .child(
                        button(
                            &format!("resume-{i}"),
                            &format!("Resume · {}", b.resume + 1),
                        )
                        .fill(p.tint)
                        .disabled(exporting)
                        .on_press(move |s: &mut State| s.play_saved(i, None)),
                    )
                    .child(
                        button(&format!("restart-{i}"), "Restart")
                            .disabled(exporting || b.resume == 0)
                            .on_press(move |s: &mut State| s.play_saved(i, Some(0))),
                    )
                    .child(spacer())
                    .child(
                        button(&format!("forget-book-{i}"), "Forget")
                            .on_press(move |s: &mut State| s.forget_saved(i, None)),
                    ),
            );
        for &line in &b.marks {
            card = card.child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        button(
                            &format!("bookmark-{i}-{line}"),
                            &format!("Sentence {}", line + 1),
                        )
                        .disabled(exporting)
                        .on_press(move |s: &mut State| s.play_saved(i, Some(line))),
                    )
                    .child(spacer())
                    .child(
                        button(&format!("forget-mark-{i}-{line}"), "Remove")
                            .on_press(move |s: &mut State| s.forget_saved(i, Some(line))),
                    ),
            );
        }
        panel = panel.child(card);
    }
    panel
}
