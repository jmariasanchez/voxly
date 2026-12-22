# Voxly

**Listen to selected text, articles and books on macOS or Linux.** Highlight text in another app and press **Ctrl + Option + V** on macOS or **Ctrl + Alt + V** on Linux. Voxly reads it without switching windows or replacing your clipboard.

Speech runs on your CPU. After the first voice download, you can listen offline. No account, microphone, API key or telemetry.

[Watch the demo](docs/demo.gif) · [Install](#install) · [Shortcuts](#controls) · [Command line](#command-line) · [Privacy](PRIVACY.md) · [Release notes](CHANGELOG.md)

<p align="center">
  <img src="docs/reader.png" width="49%" alt="Voxly in dark mode with the empty reader and paste button">
  <img src="docs/playing.png" width="49%" alt="Light mode with the sample playing and a live audio meter">
</p>

## Install

**v0.1.0-beta.1 is not published yet.** For now, [build from source](#build). When the beta is published, look for these files in [GitHub Releases](https://github.com/jmariasanchez/voxly/releases):

- **macOS (Apple silicon):** `Voxly-0.1.0-beta.1-macos-arm64.zip`. Unzip it, move **Voxly.app** to Applications and open it. If macOS blocks launch, check the release's signing notes. Do not disable Gatekeeper. Local ad hoc builds are not notarized.
- **Standard Linux (x86-64):** `voxly-0.1.0-beta.1-linux-x86_64.tar.gz`. Extract the archive, open a terminal in `voxly-0.1.0-beta.1/` and run `./bin/voxly`. For an app menu entry, run `./scripts/install-linux.sh --install`. Check the [runtime requirements](#other-linux-distributions) if a library is missing or playback is silent.
- **NixOS:** Use [nix-build](#nixos) instead of the Linux archive.

To verify a download, save `SHA256SUMS` alongside it. Run `shasum -a 256 <filename>` on macOS or `sha256sum <filename>` on Linux and compare the full digest with the matching entry. See the [release checklist](docs/RELEASING.md) for signing and packaging details.

Check for updates manually in **Settings**, or turn on background checks there. Both query public GitHub releases. Checks are unavailable while the repository is private. Background checks are off by default. You choose whether to download and install an update. The checker never runs remote code.

## First listen

1. Open Voxly and choose **Try sample → Read aloud**. The default English voice downloads about 65 MB from Hugging Face. If it stalls, check your connection and try again.
2. Type, paste, drop a file or choose **Open file**. **Read aloud** reads the whole draft. Adjust speed from **0.5× to 2.5×** without changing pitch. Changes apply to new phrases. Click the speed to reset it.
3. Try the selection shortcut in another app. On macOS, [allow Accessibility](#desktop-permissions-and-fallbacks) for this feature. If selection fails, copy the text and choose **Read clipboard** in the menu bar or tray.

**Export WAV** saves the draft to a new file (24 kHz, mono, 16-bit PCM). Existing files are never overwritten. Split very long exports before 4 GiB, about 24 hours. Starting another selection replaces playback or export.

Closing the window keeps shortcuts and the floating player active. Click the floating timer, choose **Open Voxly** or run `voxly` again. **Quit Voxly** discards unsaved drafts and the queue.

### Documents and articles

- Open UTF-8 text, Markdown or HTML. **Paste article** uses copied HTML or plain text and removes common web clutter. Voxly never runs page scripts or fetches links. HTML input is limited to 8 MiB.
- Open a PDF with selectable text or an unencrypted EPUB (up to 64 MiB). Voxly follows EPUB reading order. It cannot scan images for text, and PDF columns may read out of order.
- Each request accepts up to 2 MiB of UTF-8 text, including extracted text, selections and stdin. File imports are undoable. **Undo clear** restores a cleared draft.
- Optional **Cleanup** skips common English web clutter, URLs, numeric citations and repeated headers in readings and exports without changing the draft. Leave it off when those details matter.

### Read along

Follow the highlighted word or click a sentence to jump there. If paused, press **Resume** afterward. Scroll freely and choose **Follow voice** to catch up. Highlighting and time remaining are estimates. Word timing uses each phrase's duration and pauses, not exact timestamps.

Selections and clipboard readings stay hidden until you choose **Read along**. Switch back to the draft to edit without changing playback. The transcript includes cleanup and pronunciation changes.

### Library, bookmarks and sleep

- **Queue** → **+ Draft** adds a snapshot of the current draft. Open or paste another document and repeat. **Play queue** starts the first entry and advances after natural completion. The queue lasts only for this session.
- **Save draft** explicitly saves a full text snapshot. The bookmark icon in **Read along** or **Bookmark** in the Library saves the current reading and sentence. A saved book remembers its position across restarts. Use **Resume**, **Restart**, or a bookmarked sentence. Completing a book resets its resume position but keeps bookmarks. Saved readings use your current voice and speed. Selections and clipboard playback cannot be bookmarked directly.
- Saved books are [local, unencrypted text](PRIVACY.md#local-files). **Forget** removes the saved copy, not a draft or queue item. Each list holds up to 32 entries and 8 MiB total, with 16 bookmarks per saved book.
- **Sleep timer** stops playback after 15, 30 or 60 minutes, even with the reader closed. It does not stop a WAV export. Choose **Off** to cancel it.

<p align="center"><img src="docs/library.png" width="65%" alt="Voxly Library with saved readings and bookmarks"></p>

### Continuing a long read

- **Switch headphones:** Press **Stop**, change the system's default output, then click **Resume** in the footer. If the audio device reports a disconnect, Voxly waits for the same explicit action. You can also use the global pause/resume shortcut or `voxly toggle`. There is no need to reselect the text. **Read aloud** starts the draft instead.
- **Find your place:** Rewind 15 seconds in the reader or floating player. Previous and next jump between blank-line-separated paragraphs. Jumping resets the elapsed clock and rewind range. Seeking while paused keeps playback paused.
- **Forget a selection:** Click **×** beside **Resume**. Voxly keeps just one reading in memory, including the text, original voice and pronunciation rules, and up to 60 seconds of completed source audio. Finishing, starting another request (including preview or export), or quitting also discards it. Previews and exports are not resumable.

Voxly resumes from the last reported playback position, not the end of the generated buffer. Device latency and regenerating an incomplete or evicted phrase can cause a small timing difference. If the operating system silently reroutes audio instead of reporting a disconnect, stop playback before changing outputs.

## Voices and appearance

<p align="center">
  <img src="docs/voices.png" width="49%" alt="Voice preview and nine optional voices with their access status">
  <img src="docs/settings.png" width="49%" alt="Appearance, text size, floating player and keyboard shortcuts">
</p>

- **Voices:** Press the play icon to audition a voice without changing your selected voice or draft. A preview replaces playback but cannot interrupt a WAV export. Locked voices require [local model files](#voices-and-local-storage).
- **Settings:** Use the sliders icon to choose System, Light or Dark and adjust the reader from 15 to 31 pt. Click the size value to restore 19 pt.
- **Floating player:** Toggle the window icon beside Settings. The waveform follows measured speech levels during playback. It stays still when the system requests reduced motion.

## Controls

| Action | macOS | Linux |
| --- | --- | --- |
| Read selection globally | Ctrl + Option + V | Ctrl + Alt + V |
| Pause or resume globally | Ctrl + Option + Space | Ctrl + Alt + Space |
| Read, pause or resume in the reader | Cmd + Enter | Ctrl + Enter |
| Switch between read-along and draft during playback | Cmd + L | Ctrl + L |
| Open or close Library | Cmd + U | Ctrl + U |
| Save book and bookmark sentence in read-along | Cmd + B | Ctrl + B |
| Rewind 15 seconds | Cmd + J | Ctrl + J |
| Previous / next paragraph | Cmd + [ / Cmd + ] | Ctrl + [ / Ctrl + ] |
| Open file | Cmd + O | Ctrl + O |
| Export WAV | Cmd + S | Ctrl + S |
| Settings | Cmd + , | Ctrl + , |
| Stop from the reader | Esc | Esc |
| Close window / quit | Cmd + W / Cmd + Q | Ctrl + W / Ctrl + Q |

When a request is preparing or exporting, the primary reader control cancels it instead of pausing.

### Desktop permissions and fallbacks

- **macOS:** For selection in other apps, enable Voxly in **System Settings → Privacy & Security → Accessibility**. If running the binary from a terminal, macOS may attribute the request to that terminal. Rebuilding the ad hoc signed app may require granting access again. Voxly refuses fields identified as secure by Accessibility and discards selections if focus moves during capture. Some apps do not expose selected text. The reader and clipboard action do not require selection access.
- **X11:** Selection uses PRIMARY, not CLIPBOARD. The last PRIMARY owner may still provide text after you move focus. Global shortcuts must not already be bound to another application.
- **Wayland:** Allow the desktop shortcut portal request if available. Some compositors lack a global shortcut portal, primary selection, or floating overlay support. If the shortcut is unavailable, bind `voxly selection` and `voxly toggle` in the compositor. Use `voxly clipboard` after copying when PRIMARY isn't available. These commands require a running Voxly desktop process in the same session.
- **Linux tray and dialogs:** The tray needs a StatusNotifier host. File choosers need a working desktop portal and backend. If there is no tray, run `voxly` to reopen the reader or `voxly quit` to exit.

## Build

Run these commands from the repository root. Cargo builds use the Rust toolchain in `rust-toolchain.toml` and the dependency revisions in `Cargo.lock`. Use release mode for speech performance. Building needs network access for dependencies, not model weights.

### macOS

Install Apple's Command Line Tools, Rust via rustup, Git and CMake. Use Apple's compiler and SDK rather than a Nix compiler wrapper.

```sh
export PATH="$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
cargo build --release --locked
scripts/package-macos.sh
open target/release/Voxly.app
```

The script creates an **ad hoc signed** local app bundle. It is not Developer ID signed or notarized. The CLI is `target/release/voxly` or `Voxly.app/Contents/MacOS/voxly` inside the bundle.

### NixOS

With a recent `<nixpkgs>` providing the required Rust toolchain:

```sh
nix-build
./result/bin/voxly
```

The package wraps the binary with its graphical libraries and selection utilities. Run the wrapper, not the hidden unwrapped executable. The desktop entry and icons are under `result/share`. To work on the source, use `nix-shell` and run the Cargo commands in that shell. A standalone Cargo binary on NixOS may not find the graphics libraries outside the shell.

### Other Linux distributions

Install a C/C++ toolchain, CMake, Git, pkg-config, rustup and ALSA development headers. At runtime provide an ALSA default output (including PipeWire or PulseAudio via ALSA), Vulkan or OpenGL drivers, libxkbcommon, Wayland or X11 client libraries, and GNU coreutils. Install `wl-clipboard` for Wayland or `xclip` / `xsel` for X11.

```sh
cargo build --release --locked
scripts/install-linux.sh --install
~/.local/bin/voxly
```

The installer writes the executable, desktop entry and icons under `~/.local` by default. For a different prefix use `scripts/install-linux.sh --install target/release/voxly /absolute/user/prefix`. No root installation is required.

## Command line

Use the built executable in place of `voxly` if it is not on `PATH`. `say` runs independently of the GUI and its preferences. WAV export needs neither a display nor an audio device.

```sh
voxly models
voxly say 'A short listening test.'
voxly say --speed 125 --output chapter.wav < chapter.txt
voxly extract --clean chapter.pdf
voxly say --file book.epub --clean --output book.wav
printf '%s\n' 'This stays on the computer.' | voxly say -o example.wav
```

`extract` writes text to stdout without loading a speech model. The player and WAV exporter use the same sentence, phrase and speed boundaries, but separate synthesis runs need not produce identical samples. Speed is a percentage from 50 to 250. Use stdin instead of command-line arguments for sensitive text to avoid shell history and process listings. These commands send actions to the running desktop app, not to standalone `voxly say` processes:

```sh
voxly selection
voxly clipboard
voxly toggle
voxly stop
voxly quit
```

## Voices and local storage

| English checkpoint | Size | Access |
| --- | --- | --- |
| [Phonon 31M](https://huggingface.co/gradium/phonon-31m-en/tree/0a1604157a6c659480e779361a61f809451d0d49) | ~65 MB | Default voice, Apache 2.0 model. Downloaded automatically. |
| [Phonon 4.5M, nine voices](https://huggingface.co/gradium/phonon-4.5m-en-9voices/tree/36894c6cb669fb9ee6cd6c733a019f0263dd7962) | ~11.8 MB | Optional gated checkpoint, CC BY-NC 4.0. Noncommercial only. |

Review Gradium's model and voice terms before use. No weights are bundled. For the optional model, obtain access from Gradium and download `config.json`, `tokenizer.json` and `model.q8.gguf` from the linked revision into one folder. Choose **Voices → Choose folder**, then pick a voice. For the CLI:

```sh
VOXLY_MODEL_DIR=/path/to/checkpoint voxly say \
  --model gradium/phonon-4.5m-en-9voices --voice Tilly 'A short preview.'
```

Voxly checks pinned sizes and SHA-256 digests before publishing the default files to its cache. Missing or damaged files are downloaded again on load. The optional folder is read locally and never repaired or downloaded by Voxly.

**Language selection:** By default the chosen English voice stays active. A language hint appears when a passage looks non-English. Short or ambiguous passages keep the English voice. To opt into automatic routing for Spanish, French, German and Portuguese, launch Voxly with `VOXLY_MULTILINGUAL_DIR` pointing at a trusted local [Phonon 40M multilingual checkpoint](https://huggingface.co/gradium/phonon-40m-multilingual/tree/6cd789ef4d045ecaaf164e8c49483f90f7346c48). This gated model is for noncommercial use only. Obtain `model.q8.gguf`, `default-voice.safetensors`, `config.json` and `tokenizer.json` from that revision. Voxly verifies the weights and voice locally and never downloads this model. Routing is per passage, not per word, and can misclassify mixed languages.

See [local files](PRIVACY.md#local-files) for cache, preferences, saved books and compatibility with older `vox` folders.

### Pronunciation and long documents

Voxly cleans up common Markdown headings, bullet points, link destinations and formatting without changing your draft. Inline code and fenced code content are retained. Phonon's language rules handle numbers, dates and addresses. To customize names or acronyms, place a JSON object like `{"JSX":"jay ess ex","SQL":"sequel"}` in `pronunciations.json` beside `preferences.json`. Changes apply on the next request. For one command, pass an inline object or a file path:

```sh
VOXLY_DICTIONARY='{"SQL":"sequel"}' voxly say 'The SQL query finished.'
```

Matches are case-sensitive whole words, applied once before normalization. Use one word per key (up to 64 UTF-8 bytes) and up to 128 bytes per spoken form. The file limit is 64 KiB. If replacements would add over 3 KiB to a passage, Voxly keeps that passage without substitutions.

Voxly works in 1 KiB windows, then fits normalized text to **50 Phonon tokens** per phrase using the actual tokenizer. It prefers sentences, then clauses and whole words. Blank lines add a short pause. The desktop reader and WAV exporter use the same sentence and phrase boundaries. For word timing, the desktop reader decodes a phrase before playing it. Playback adjusts its buffer target between 0.45 and 1.5 seconds. If a phrase fails before any audio is sent, Voxly retries once with a different seed. It never automatically repeats an audible prefix. Sustained silence, clipping, invalid samples or a stalled generator stop the read with an error instead of publishing a partial WAV.

## Development and support

Voxly is a native Rust and [Rune](https://github.com/anomalyco/rune) app inspired by [Hex](https://anoma.ly/hex/). Speech uses Gradium's [Phonon](https://github.com/gradium-ai/xn-ptts). Voxly code is MIT licensed. Model and voice terms are separate.

[Report a problem](https://github.com/jmariasanchez/voxly/issues) with your OS, Voxly version, steps and any error message. Remove private text and paths first.

### Verification

<details>
<summary>Developer checks</summary>

See the [speech quality suite](tests/quality/README.md) for hard sentences, long-form benchmarks, optional local transcription, and simulated audio-device failure.

The Rust suite includes [Hegel](https://hegel.dev/) properties. For a larger generated run and a separate [TLA+ playback check](tests/formal/README.md), run:

```sh
HEGEL_TEST_CASES=2000 HEGEL_SEED=20261221 cargo test --release --locked
tests/formal/check.sh  # Java, downloads the pinned TLC jar on first use
```

```sh
cargo fmt --check
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
cargo build --release --locked
tests/speech.sh target/release/voxly
tests/long-speech.sh target/release/voxly
```

The Rust suite needs no display, audio hardware or model download. The speech scripts use Python 3's standard library and the actual 31M model. They exercise stdin, WAV structure, signal level, duration at two speeds, invalid input and overwrite protection.

For selection, open `tests/selection.html` locally and try both samples with the global shortcut. For Linux, warm the model cache first, then run `tests/desktop-x11.sh` with Xvfb, xdotool, xclip, scrot, PulseAudio and its ALSA plugin.

```sh
mkdir -p target/desktop
nix-shell -p xvfb-run xdotool scrot pulseaudio alsa-plugins xclip --run '
  export TMPDIR="$PWD/target/desktop"
  for p in $buildInputs; do
    case $p in *alsa-plugins*) export ALSA_PLUGIN_DIR="$p/lib/alsa-lib" ;; esac
  done
  tests/desktop-x11.sh ./result/bin/voxly
'
```

</details>
