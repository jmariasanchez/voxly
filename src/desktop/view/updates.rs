use super::*;
use crate::updates::Status;

pub(super) fn controls(s: &State, p: Palette) -> El {
    let auto = s.prefs.auto_updates;
    let title = match &s.updates {
        Status::Idle => "Check now".into(),
        Status::Checking => "Checking…".into(),
        Status::Current => "Up to date".into(),
        Status::Available(version) => format!("Get {version} ↗"),
        Status::Unavailable => "Retry check".into(),
    };
    row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(label("Updates", 15., p.ink))
        .child(spacer())
        .child(
            p.target("auto-updates", "Check GitHub when Voxly starts")
                .role("switch")
                .checked(auto)
                .fill(if auto { p.tint } else { p.wash })
                .help("Ask GitHub about new releases at launch. No automatic installations.")
                .child(label(
                    if auto {
                        "At launch: on"
                    } else {
                        "At launch: off"
                    },
                    13.,
                    p.ink,
                ))
                .on_press(|s: &mut State| {
                    s.prefs.auto_updates = !s.prefs.auto_updates;
                    s.save();
                }),
        )
        .child(
            p.target("check-update", &title)
                .fill(p.wash)
                .help("Check public GitHub releases. Open available updates in your browser.")
                .disabled(matches!(s.updates, Status::Checking))
                .child(label(title, 13., p.ink))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    if let Status::Available(version) = &s.updates {
                        if let Err(e) = tx.open_url(&format!(
                            "https://github.com/jmariasanchez/voxly/releases/tag/v{version}"
                        )) {
                            s.problem(format!("Cannot open release: {e}"));
                        }
                    } else {
                        s.check_updates();
                    }
                }),
        )
}
