use super::*;
use rune::{Shape, canvas_with};
use std::f32::consts::{PI, TAU};

macro_rules! glyphs {
    ($($name:ident : $path:literal),+ $(,)?) => {$(
        pub(super) static $name: Icon = Icon {
            name: concat!("voxly-", stringify!($name)), view: 24.,
            body: concat!(r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#, $path, r#""/>"#),
        };
    )+};
}

glyphs! {
    BOOKMARK: "M6 21V4q0-1 1-1h10q1 0 1 1v17l-6-4z",
    DRAFT: "M14 6l4 4M4 20l5-1L21 7l-4-4L5 15z",
    FOLLOW: "M12 2v4m0 12v4M2 12h4m12 0h4M4 12a8 8 0 1 1 16 0a8 8 0 1 1-16 0M10 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
    PREVIOUS: "M5 5v14M19 5L9 12l10 7z",
    NEXT: "M19 5v14M5 5l10 7-10 7z",
    REWIND: "M3 4v6h6M3.5 10a9 9 0 1 1 2.5 9",
    READER: "M5 4h14v16H5zM9 4v16M12.5 8H16M12.5 12H16",
    SOUND: "M3 10v4M7.5 6v12M12 3v18M16.5 8v8M21 10v4",
    SLIDERS: "M3 7h4m6 0h8M3 17h9m6 0h3M7 7a3 3 0 1 0 6 0a3 3 0 1 0-6 0M12 17a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
    FOLDER: "M3 18V6q0-2 2-2h4l2.5 3H19q2 0 2 2v1M3 18l2-7h17l-2 8H4z",
    PASTE: "M9 5H6q-2 0-2 2v12q0 2 2 2h12q2 0 2-2V7q0-2-2-2h-3M9 3h6v4H9zM8.5 12h7M8.5 16H13",
    DOWNLOAD: "M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5",
    CHEVRON: "M6 9l6 6 6-6",
    CHECK: "M4 12l5 5L20 6",
    CROSS: "M6 6l12 12M6 18L18 6",
    LOCK: "M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 15v2",
    SAMPLE_ICON: "M3 5q5-2 9 1q4-3 9-1v14q-5-2-9 1q-4-3-9-1zM12 6v14",
    OVERLAY: "M3 5h18v14H3zM12 12h6v4h-6z",
    UNDO: "M4 10h10a6 6 0 0 1 0 12M9 5l-5 5 5 5",
    PLUS: "M5 12h14M12 5v14",
    MINUS: "M5 12h14",
}

pub(super) static PLAY: Icon = Icon {
    name: "voxly-play",
    view: 24.,
    body: r#"<path fill="currentColor" d="M6 4Q6 2 8 3L21 11Q22 12 21 13L8 21Q6 22 6 20Z"/>"#,
};
pub(super) static PAUSE: Icon = Icon {
    name: "voxly-pause",
    view: 24.,
    body: r#"<path fill="currentColor" d="M5 4H10V20H5Z M14 4H19V20H14Z"/>"#,
};
pub(super) static STOP: Icon = Icon {
    name: "voxly-stop",
    view: 24.,
    body: r#"<rect x="5" y="5" width="14" height="14" rx="2" fill="currentColor"/>"#,
};
pub(super) static LOGO: Icon = Icon {
    name: "voxly-logo",
    view: 128.,
    body: r#"<path d="M26 48v12m19-23v42m19-18v35m19-54v31m19-43v20" fill="none" stroke="currentColor" stroke-width="12" stroke-linecap="round"/>"#,
};

// A family of phase-shifted traces, drawn at the current display scale.
pub(super) fn ribbon(dark: bool) -> El {
    canvas_with(move |[w, h], _| {
        let mut shape = Shape::new();
        for n in 0..31 {
            let u = n as f32 / 30.;
            let points = (0..=180)
                .map(|i| {
                    let x = i as f32 / 180.;
                    let env = (x * PI).sin().powi(3);
                    let angle = TAU * (x * 2.65 - 0.43 * u + 0.05);
                    let y = (angle.sin() * 0.72
                        + (angle * 1.85 + 3.2 * u).sin() * 0.22
                        + (u - 0.5) * 0.35)
                        * env;
                    [w * x, h * (0.5 + y * 0.46)]
                })
                .collect::<Vec<_>>();
            let color = if dark {
                Color::srgb(0xff765d)
            } else {
                Color::srgb(0xeb5136)
            };
            shape = shape.stroke(points, 0.95, color.alpha(0.22 + (u - 0.5).abs() * 0.96));
        }
        shape
    })
}

pub(super) fn stamp(p: Palette, index: usize, size: f32) -> El {
    let (ink, background) = if index == 0 {
        (p.signal, p.tint)
    } else {
        let hues = [
            (0x935082, 0xe69bcf),
            (0x246c82, 0x82cde2),
            (0x846222, 0xe5c07a),
            (0x5d58a3, 0xb4aff9),
            (0x27735f, 0x81cfb3),
            (0xa04e48, 0xffa590),
            (0x50699c, 0x96bbf8),
            (0x697224, 0xc4d586),
            (0x925995, 0xce9fe7),
        ];
        let (day, night) = hues[(index - 1) % hues.len()];
        let color = Color::srgb(if p.dark { night } else { day });
        (color, color.alpha(0.14))
    };
    let mut seal = row()
        .size(size, size)
        .radius(size / 2.)
        .fill(background)
        .center()
        .gap(size * 0.05);
    for j in 0..7 {
        let phase = (j as f32 * 1.7 + index as f32 * 2.4).cos();
        let k = (PI * (j as f32 + 0.5) / 7.).sin();
        seal = seal.child(
            el().w(size * 0.054)
                .h(size * (0.08 + k * (0.34 - phase * 0.2)))
                .radius(2.)
                .fill(ink),
        );
    }
    seal
}

pub(super) fn trace(p: Palette, levels: &[f32], paused: bool, reduce: bool) -> El {
    let mut strip = row().h(32.).center_y().gap(3.);
    for (i, level) in levels.iter().enumerate() {
        let level = if reduce {
            (i as f32 * 1.8).sin().abs() * 0.54
        } else {
            *level
        };
        let alpha = if paused {
            0.54
        } else {
            0.24 + 0.76 * (i + 1) as f32 / levels.len() as f32
        };
        strip = strip.child(
            el().w(3.)
                .h(3. + level.clamp(0., 1.) * 28.)
                .radius(1.5)
                .fill(p.signal.alpha(alpha)),
        );
    }
    strip
}
