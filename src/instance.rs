//! Desktop IPC carries only a fixed command, never arbitrary paths or reader text.
use crate::platform::Action;
use anyhow::{Context, Result};
use std::{
    fs::{self, File},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, PermissionsExt},
        net::UnixDatagram,
    },
    path::PathBuf,
};

pub enum Event {
    Open,
    Quit,
    Action(Action),
}
impl Event {
    fn byte(&self) -> u8 {
        match self {
            Self::Open => b'o',
            Self::Quit => b'q',
            Self::Action(Action::Selection) => b's',
            Self::Action(Action::Clipboard) => b'c',
            Self::Action(Action::Toggle) => b't',
            Self::Action(Action::Stop) => b'x',
        }
    }
    fn decode(b: u8) -> Option<Self> {
        Some(match b {
            b'o' => Self::Open,
            b'q' => Self::Quit,
            b's' => Self::Action(Action::Selection),
            b'c' => Self::Action(Action::Clipboard),
            b't' => Self::Action(Action::Toggle),
            b'x' => Self::Action(Action::Stop),
            _ => return None,
        })
    }
}

fn dir() -> Result<PathBuf> {
    Ok(dirs::runtime_dir()
        .or_else(dirs::cache_dir)
        .context("No runtime directory")?
        .join("voxly-ipc"))
}

pub fn send(event: Event) -> Result<()> {
    let socket = UnixDatagram::unbound()?;
    socket.set_nonblocking(true)?;
    socket.send_to(&[event.byte()], dir()?.join("control"))?;
    Ok(())
}

pub fn listen(receive: impl Fn(Event) + Send + 'static) -> Result<File> {
    let dir = dir()?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let meta = dir.symlink_metadata()?;
    anyhow::ensure!(
        meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
        "Voxly IPC requires a private directory"
    );
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("lock"))?;
    lock.try_lock()
        .context("Another instance of Voxly is starting")?;
    let path = dir.join("control");
    if path.try_exists()? {
        anyhow::ensure!(
            path.symlink_metadata()?.file_type().is_socket(),
            "Voxly control path is not a socket"
        );
        fs::remove_file(&path)?;
    }
    let socket = UnixDatagram::bind(path)?;
    std::thread::spawn(move || {
        let mut data = [0; 2];
        while let Ok(size) = socket.recv(&mut data) {
            if size == 1
                && let Some(event) = Event::decode(data[0])
            {
                receive(event)
            }
        }
    });
    Ok(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_single_byte_commands_are_decoded() {
        let events: Vec<_> = (0..=255)
            .filter_map(Event::decode)
            .map(|e| e.byte())
            .collect();
        assert_eq!(events, b"coqstx");
    }
}
