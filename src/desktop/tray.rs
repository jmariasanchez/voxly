use super::{Action, State};
use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

fn icon() -> TrayIcon {
    let mut data = vec![0_u8; 32 * 32 * 4];
    for (i, (top, end)) in [(11, 15), (8, 21), (15, 26), (9, 19), (6, 12)]
        .into_iter()
        .enumerate()
    {
        for y in top..=end {
            for x in 2 + i * 6..6 + i * 6 {
                let p = (y * 32 + x) * 4;
                data[p..p + 4].copy_from_slice(if cfg!(target_os = "macos") {
                    &[0, 0, 0, 255]
                } else {
                    &[255, 114, 86, 255]
                });
            }
        }
    }
    TrayIcon::rgba(32, 32, data).template(true)
}

pub(super) fn create(app: AppHandle<State>) -> Result<Tray, rune::TrayError> {
    let spec = TraySpec::new(super::APP_ID, "Voxly", icon())
        .tooltip("Voxly")
        .menu_on_primary_click(true)
        .menu(vec![
            TrayItem::action("open", "Open Voxly"),
            TrayItem::Separator,
            TrayItem::action("selection", "Read selection"),
            TrayItem::action("clipboard", "Read clipboard"),
            TrayItem::action("toggle", "Pause or resume"),
            TrayItem::action("stop", "Stop"),
            TrayItem::Separator,
            TrayItem::action("quit", "Quit Voxly"),
        ]);
    Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token } => match token {
            Some(token) => app.activate(token),
            None => app.open(),
        },
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => app.open(),
            "quit" => app.quit(),
            "selection" => app.update(|s, _| s.action(Action::Selection)),
            "clipboard" => app.update(|s, _| s.action(Action::Clipboard)),
            "toggle" => app.update(|s, _| s.action(Action::Toggle)),
            "stop" => app.update(|s, _| s.action(Action::Stop)),
            _ => (),
        },
        _ => (),
    })
}
