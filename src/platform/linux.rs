use anyhow::{Context, Result};
use std::{env, process::Command};

pub(super) fn wayland() -> bool {
    env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty())
        || env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
}

fn read(primary: bool) -> Result<String> {
    // An unresponsive selection owner can otherwise block the capture worker forever.
    let run = |tool: &str, args: &[&str]| {
        Command::new("timeout")
            .args(["-k", "1", "5", tool])
            .args(args)
            .output()
            .context("Cannot launch timeout (install coreutils)")
    };
    if wayland() {
        let mut args = vec!["--no-newline", "--type", "text"];
        if primary {
            args.push("--primary");
        }
        return super::decode(run("wl-paste", &args)?, "wl-paste").context(
            "Install wl-clipboard and check compositor support for the requested selection",
        );
    }
    let name = if primary { "primary" } else { "clipboard" };
    let output = run(
        "xclip",
        &["-out", "-selection", name, "-target", "UTF8_STRING"],
    )?;
    if output.status.code() == Some(127) {
        let flag = if primary { "--primary" } else { "--clipboard" };
        return super::decode(run("xsel", &["--output", flag])?, "xsel")
            .context("Install xclip or xsel and check DISPLAY");
    }
    super::decode(output, "xclip")
}

pub(super) fn selection() -> Result<String> {
    read(true)
}
pub(super) fn clipboard() -> Result<String> {
    read(false)
}
