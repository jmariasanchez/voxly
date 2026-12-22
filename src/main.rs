mod audio;
mod cleanup;
mod desktop;
mod documents;
mod engine;
mod instance;
mod platform;
mod prepare;
mod quality;
mod storage;
mod updates;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use platform::Action;
use std::{
    cell::OnceCell,
    io::{self, Read},
    path::PathBuf,
    time::Instant,
};

#[derive(Parser)]
#[command(
    version,
    about = "Voxly: local speech for your desktop. Run without a command to open the reader."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Speak text, or read UTF-8 from stdin. Does not require the desktop app.
    Say {
        text: Option<String>,
        /// Read a local PDF, EPUB, HTML, Markdown or text document instead of stdin.
        #[arg(long, conflicts_with = "text")]
        file: Option<PathBuf>,
        /// Skip web boilerplate, addresses, citations and repeated page headers.
        #[arg(long)]
        clean: bool,
        /// Save a new WAV instead of playing it.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Playback speed as a percentage (50-250).
        #[arg(short, long, default_value_t = 100)]
        speed: u16,
        /// Model ID from `voxly models`.
        #[arg(short, long, default_value = engine::MODELS[0].id)]
        model: String,
        /// Voice name from `voxly models`.
        #[arg(short, long)]
        voice: Option<String>,
        /// Report time to first audio and total time as JSON on stderr.
        #[arg(long, requires = "output")]
        metrics: bool,
    },
    /// Preview local document extraction on stdout without speaking or downloading a model.
    Extract {
        path: PathBuf,
        #[arg(long)]
        clean: bool,
    },
    /// Show model IDs, licenses, and voices.
    Models,
    /// Read the active selection with the running desktop app.
    Selection,
    /// Speak the clipboard with the running desktop app.
    Clipboard,
    /// Pause or resume the desktop player.
    Toggle,
    /// Stop the desktop player.
    Stop,
    /// Quit the desktop app, including the tray icon.
    Quit,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Command::Say {
            text,
            file,
            clean,
            output,
            speed,
            model,
            voice,
            metrics,
        }) => {
            let model = engine::MODELS
                .iter()
                .position(|m| m.id == model)
                .context("Unknown model. See voxly models")?;
            let voice = match voice {
                None => 0,
                Some(name) => engine::MODELS[model]
                    .voices
                    .iter()
                    .position(|v| v.eq_ignore_ascii_case(&name))
                    .context("Unknown voice. See voxly models")?,
            };
            let text = match (file, text) {
                (Some(path), _) => documents::open(&path)?,
                (_, Some(text)) => text,
                _ => {
                    let mut text = String::new();
                    io::stdin()
                        .take(audio::MAX_BYTES as u64 + 1)
                        .read_to_string(&mut text)?;
                    text
                }
            };
            let request = audio::Request {
                text: documents::for_reading(text, clean)?,
                model,
                voice,
                speed,
                output,
                control: Default::default(),
            };
            let start = Instant::now();
            let first = OnceCell::new();
            let seconds = audio::run(
                &mut engine::Engine::default(),
                &request,
                |event| match event {
                    audio::Event::Phrase { .. } | audio::Event::Highlight(..) => (),
                    audio::Event::Status(message) | audio::Event::Language(message) => {
                        if !message.is_empty() {
                            eprintln!("{message}");
                        }
                    }
                    audio::Event::Audio { .. } => {
                        first.get_or_init(|| start.elapsed().as_secs_f64() * 1000.);
                    }
                },
            )?;
            if metrics {
                let timing = serde_json::json!({
                    "first_audio_ms": first.get(),
                    "synthesis_ms": start.elapsed().as_secs_f64() * 1000.,
                });
                eprintln!("VOXLY_METRICS {timing}");
            }
            eprintln!("{seconds:.2} s of audio");
        }
        Some(Command::Extract { path, clean }) => {
            let text = documents::for_reading(documents::open(&path)?, clean)?;
            io::Write::write_all(&mut io::stdout().lock(), text.as_bytes())?;
        }
        Some(Command::Models) => {
            for model in engine::MODELS {
                println!(
                    "{}\n  {} · {}\n  {}",
                    model.id,
                    model.label,
                    model.size,
                    model.voices.join(", ")
                );
            }
        }
        Some(command) => {
            let event = match command {
                Command::Selection => instance::Event::Action(Action::Selection),
                Command::Clipboard => instance::Event::Action(Action::Clipboard),
                Command::Toggle => instance::Event::Action(Action::Toggle),
                Command::Stop => instance::Event::Action(Action::Stop),
                Command::Quit => instance::Event::Quit,
                _ => unreachable!(),
            };
            instance::send(event).context("Start the Voxly desktop app first")?;
        }
        None => {
            if instance::send(instance::Event::Open).is_ok() {
                return Ok(());
            }
            #[cfg(target_os = "linux")]
            anyhow::ensure!(
                std::env::var_os("DISPLAY").is_some()
                    || std::env::var_os("WAYLAND_DISPLAY").is_some(),
                "No desktop session. Use voxly say -o speech.wav"
            );
            desktop::run()?;
        }
    }
    Ok(())
}
