# Vox

Select text in another app and press **Ctrl + Option + V** on macOS or **Ctrl + Alt + V** on Linux. Vox reads the selection aloud without replacing your clipboard or switching your draft. The floating player lets you pause, resume and stop without returning to the reader.

Vox is a native Rust and [Rune](https://github.com/anomalyco/rune) app inspired by [Hex](https://anoma.ly/hex/), with the flow reversed: text goes in, speech comes out. It uses Gradium's [Phonon](https://github.com/gradium-ai/xn-ptts) on your CPU. Both supported models are under 60 million parameters. No microphone, account or API key is needed for the default voice.

![Vox on Linux reading the sample, with its floating player below the reader](docs/reader.png)

## First run

1. [Build for your desktop](#build). Launch Vox and choose **Try sample → Read aloud**. The first request downloads about 65 MB from Hugging Face. After that, the default voice works offline as long as the cache is intact.
2. Set the speed between **0.5× and 2.5×** before starting playback. Speed changes preserve pitch. To save audio instead, choose **WAV** and a **new** filename. Exports are mono, 16-bit PCM at 24 kHz. Vox does not overwrite existing files.
3. Select text in another app and use the global shortcut. If the source app doesn't expose a selection, copy it and choose **Read clipboard** in the tray or menu bar. Vox never sends a synthetic Copy command.

The reader accepts typed or pasted text and UTF-8 `.txt` and `.md` files up to 128 KiB. Markdown is read as plain text. **Read aloud** and **WAV** use the whole draft. The selection shortcut reads only the highlighted portion when the reader has focus. Starting another selection replaces the current playback or export.

Closing the window keeps the player and shortcuts running. Click the floating timer, choose **Open Vox** in the tray, or run `vox` again to reopen the same draft. **Quit** ends the process and discards the draft. Vox does not save a reading history.

## Controls

| Action | macOS | Linux |
| --- | --- | --- |
| Read selection globally | Ctrl + Option + V | Ctrl + Alt + V |
| Pause or resume globally | Ctrl + Option + Space | Ctrl + Alt + Space |
| Read, pause or resume in the reader | Cmd + Enter | Ctrl + Enter |
| Open text | Cmd + O | Ctrl + O |
| Export WAV | Cmd + S | Ctrl + S |
| Stop from the reader | Esc | Esc |
| Close window / quit | Cmd + W / Cmd + Q | Ctrl + W / Ctrl + Q |

Use **HUD on/off** to show or hide the floating player. When a request is preparing or exporting, the primary reader control cancels it instead of pausing.

### Desktop permissions and fallbacks

- **macOS:** For selection in other apps, enable Vox in **System Settings → Privacy & Security → Accessibility**. If running the binary from a terminal, macOS may attribute the request to that terminal. Rebuilding the ad hoc signed app may require granting access again. Some apps do not expose selected text via Accessibility. The reader and clipboard action do not require selection access.
- **X11:** Selection uses PRIMARY, not CLIPBOARD. The last PRIMARY owner may still provide text after you move focus. Global shortcuts must not already be bound to another application.
- **Wayland:** Allow the desktop shortcut portal request if available. Some compositors lack a global shortcut portal, primary selection, or floating overlay support. If the shortcut is unavailable, bind `vox selection` and `vox toggle` in the compositor. Use `vox clipboard` after copying when PRIMARY isn't available. These commands require a running Vox desktop process in the same session.
- **Linux tray and dialogs:** The tray needs a StatusNotifier host. File choosers need a working desktop portal and backend. If there is no tray, run `vox` to reopen the reader or `vox quit` to exit.

## Build

Use the repository root. Cargo builds use the Rust toolchain in `rust-toolchain.toml` and the dependency revisions in `Cargo.lock`. Use release mode for speech performance. Building needs network access for dependencies, not model weights.

### macOS

Install Apple's Command Line Tools, Rust via rustup, Git and CMake. Use Apple's compiler and SDK rather than a Nix compiler wrapper.

```sh
export PATH="$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
cargo build --release --locked
scripts/package-macos.sh
open target/release/Vox.app
```

The script creates and verifies an **ad hoc signed** local app bundle. It is not Developer ID signed or notarized. The CLI is `target/release/vox` or `Vox.app/Contents/MacOS/vox` inside the bundle.

### NixOS

With a recent `<nixpkgs>` providing the required Rust toolchain (tested on x86-64 with Rust 1.99.1):

```sh
nix-build
./result/bin/vox
```

The package wraps the binary with its graphical libraries and selection utilities. Run the wrapper, not the hidden unwrapped executable. The desktop entry and icons are under `result/share`. To work on the source, use `nix-shell` and run the Cargo commands in that shell. A standalone Cargo binary on NixOS may not find the graphics libraries outside the shell.

### Other Linux distributions

Install a C/C++ toolchain, CMake, Git, pkg-config, rustup and ALSA development headers. At runtime provide an ALSA default output (including PipeWire or PulseAudio via ALSA), Vulkan or OpenGL drivers, libxkbcommon, Wayland or X11 client libraries, and GNU coreutils. Install `wl-clipboard` for Wayland or `xclip` / `xsel` for X11.

```sh
cargo build --release --locked
scripts/install-linux.sh --install
~/.local/bin/vox
```

The installer writes the executable, desktop entry and icons under `~/.local` by default. For a different prefix use `scripts/install-linux.sh --install target/release/vox /absolute/user/prefix`. No root installation is required.

## Command line

Use the built executable in place of `vox` if it is not on `PATH`. `say` runs independently of the GUI and its preferences. WAV export needs neither a display nor an audio device.

```sh
vox models
vox say 'A short listening test.'
vox say --speed 125 --output chapter.wav < chapter.txt
printf '%s\n' 'This stays on the computer.' | vox say -o example.wav
```

Speed is a percentage from 50 to 250. Use stdin instead of command-line arguments for sensitive text to avoid shell history and process listings. These commands send actions to the running desktop app, not to standalone `vox say` processes:

```sh
vox selection
vox clipboard
vox toggle
vox stop
vox quit
```

## Voices and local storage

| English checkpoint | Size | Access |
| --- | --- | --- |
| [Phonon 31M](https://huggingface.co/gradium/phonon-31m-en/tree/0a1604157a6c659480e779361a61f809451d0d49) | ~65 MB | Default voice, Apache 2.0 model. Downloaded automatically. |
| [Phonon 4.5M, nine voices](https://huggingface.co/gradium/phonon-4.5m-en-9voices/tree/36894c6cb669fb9ee6cd6c733a019f0263dd7962) | ~11.8 MB | Optional gated checkpoint, CC BY-NC 4.0. Noncommercial only. |

Review Gradium's model and voice terms before use. No weights are bundled. For the optional model, obtain access from Gradium and download `config.json`, `tokenizer.json` and `model.q8.gguf` from the linked revision into one folder. Choose **Voices → Choose folder**, then pick a voice. For the CLI:

```sh
VOX_MODEL_DIR=/path/to/checkpoint vox say \
  --model gradium/phonon-4.5m-en-9voices --voice Tilly 'A short preview.'
```

Vox checks pinned sizes and SHA-256 digests before publishing the default files to its cache. Missing or damaged files are downloaded again on load. The optional folder is read locally and never repaired or downloaded by Vox. The 31M voice has been exercised end to end. The gated checkpoint's audio output has not been verified.

| Data | macOS | Linux defaults |
| --- | --- | --- |
| Model cache | `~/Library/Caches/vox/` | `~/.cache/vox/` |
| Preferences | `~/Library/Application Support/vox/preferences.json` | `~/.config/vox/preferences.json` |

Linux respects `XDG_CACHE_HOME` and `XDG_CONFIG_HOME`. Preferences store model, voice, speed, HUD visibility and the optional checkpoint folder. Desktop control uses a local Unix socket with single-byte commands. No text or audio is sent to the model host.

## Verification

```sh
cargo fmt --check
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
cargo build --release --locked
tests/speech.sh target/release/vox
```

The Rust suite needs no display, audio hardware or model download. The last check uses Python 3's standard library and the actual 31M model. It exercises stdin, WAV structure, signal level, duration at two speeds, invalid input and overwrite protection. It prints the temporary output directory for inspection. On NixOS you can also run `tests/speech.sh ./result/bin/vox` with Python 3 available.

### 0.1.0 validation

| Environment | Checks performed |
| --- | --- |
| Both native builds | Locked release build, 15 Rust tests per platform, strict Clippy, real 31M model download and cached synthesis, WAV and negative CLI checks. The test sentence at 2× was half the normal duration on both platforms. |
| macOS, Apple Silicon | Rustfmt and ShellCheck, plist and code signature checks, library linkage, ZIP extraction and signature verification, Launch Services startup, native UTF-8 import and 9.28-second WAV export, shortcut capture from a separate AppKit text view and the focused draft, HUD controls, background close and reopen. |
| NixOS, x86-64 | Cargo shell and sandboxed `nix-build` with tests, repeated build with identical output path, isolated user-prefix installation and desktop entry validation. The packaged reader ran without the development shell's library path. |
| X11, Xvfb | Read PRIMARY via global shortcut while preserving a different clipboard, pause via shortcut, resume and stop via IPC, HUD visibility, Voices page, D-Bus menu inspection and background reopen through the tray service. |
| Wayland, headless Sway | PRIMARY and clipboard capture, pause and stop via IPC, floating player appearance and dismissal. The test session did not provide a working global shortcut portal, so this covered the fallback, not portal approval. |

The final builds address earlier compiler, linker and packaging failures by pinning Rust, using the Apple SDK, syncing the locked Sonic dependency, building the locked AWS-LC sources and restoring Rune's relative shader and font paths for Nix. Linux GUI tests used a private PulseAudio null sink and software rendering, not physical speakers. Physical Linux playback, other distributions, gated voice output and public macOS distribution remain unverified. Windows is outside the target platforms.
