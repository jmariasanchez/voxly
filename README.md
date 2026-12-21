# Vox

**Local text to speech for macOS and Linux.**

Select text in another app and press **Ctrl + Option + V** on macOS or **Ctrl + Alt + V** on Linux. Vox reads the selection aloud without replacing your clipboard or switching your draft. The floating player lets you pause, resume and stop without returning to the reader.

<p align="center">
  <img src="docs/reader.png" width="49%" alt="Vox in dark mode with the empty reader and paste button">
  <img src="docs/playing.png" width="49%" alt="Light mode with the sample playing and a live audio meter">
</p>

Vox is a native Rust and [Rune](https://github.com/anomalyco/rune) app inspired by [Hex](https://anoma.ly/hex/), with the flow reversed: text goes in, speech comes out. It runs Gradium's [Phonon](https://github.com/gradium-ai/xn-ptts) on your CPU. All supported models are under 60 million parameters. The default voice needs no microphone, account or API key.

[Build for macOS](#macos) · [NixOS](#nixos) · [Other Linux](#other-linux-distributions) · [Keyboard shortcuts](#controls) · [Command line](#command-line)

## First run

1. [Build for your desktop](#build). Launch Vox and choose **Try sample → Read aloud**. The first request downloads about 65 MB from Hugging Face. You can follow progress in the reader or floating player. After that, the default voice works offline as long as the cache is intact.
2. Set the speed between **0.5× and 2.5×** before or during a reading. Speed changes preserve pitch and take effect on newly generated phrases. Click the speed value to reset it to **1.0×**. To save audio instead, choose **Export WAV** and a **new** filename. Exports are mono, 16-bit PCM at 24 kHz. Vox does not overwrite existing files.
3. Select text in another app and use the global shortcut. If the source app doesn't expose a selection, copy it and choose **Read clipboard** in the tray or menu bar. Vox never sends a synthetic Copy command.

Start typing, paste text, or use **Open file**. You can also drop a single file onto the page. File imports are undoable, and **Undo clear** restores a cleared draft.

### Documents and web articles

- **PDF and EPUB:** Vox extracts selectable text from PDFs and follows EPUB reading order. It does not perform OCR or support encrypted books. Multi-column PDFs can read out of order. The file limit is 64 MiB, with a 2 MiB limit on extracted text.
- **Web:** Copy article content in your browser, then choose **Paste article** in the empty reader. Vox uses clipboard HTML if available, otherwise plain text. You can also open a saved `.html` or `.htm` page. It prefers article content over menus and sidebars, without fetching links or running scripts. HTML is limited to 8 MiB. TXT, Markdown and HTML input must be UTF-8.
- **Cleanup:** Toggle **Cleanup on** in the reader before starting a reading. This skips common English web clutter, URLs, numeric citations and repeated page headers for drafts, selections, clipboard, queued snapshots and exports. It leaves the editor unchanged. **Paste article** applies cleanup directly to the import. Review the result when numbers, URLs or repeated lines matter. The rules are heuristic and off by default for ordinary readings.

**Long reads:** Selections, clipboard text, drafts and stdin support up to **2 MiB of UTF-8 text** per request. Desktop playback indexes the text first, then synthesizes one passage at a time. Pause, Resume and Stop control the entire reading. For very long exports, split the document before the WAV reaches 4 GiB (about 24 hours of audio).

The toolbar shows a word count and an estimated listening time at your chosen speed. **Read aloud** and **Export WAV** use the whole draft. The selection shortcut reads only the highlighted portion when the reader has focus. Starting another selection replaces the current playback or export.

<p align="center"><img src="docs/player.png" width="292" alt="Floating player with live waveform, elapsed time, pause and stop"></p>

Closing the window keeps the player and shortcuts running. Click the floating timer, choose **Open Vox** in the tray, or run `vox` again to reopen the same draft. **Quit Vox** discards the unsaved draft and queue. Vox does not automatically save a history.

### Read along

**Read aloud** opens a scrolling view of your draft. Vox highlights the current word against the playback clock. Phonon doesn't supply word timestamps, so Vox estimates boundaries from the duration and quiet spots of each synthesized phrase. Timing resets at every phrase. The progress bar uses elapsed playback and estimated remaining time, not the number of sentences. Skipped text and ungenerated speech are estimated at 185 words per minute adjusted for speed.

Click a sentence to start there. If paused, click a sentence and then **Resume**. Scroll away to browse without interrupting the voice, then click **Follow voice** to return.

Selections and clipboard readings stay hidden until you choose **Read along**. Switch between the transcript and your editable draft with **Cmd + L** on macOS or **Ctrl + L** on Linux. Edits do not change a reading in progress. The transcript reflects text cleanup and pronunciation rules. Long sentences can span several phrases or be split at passage boundaries.

### Library, bookmarks and sleep

- **Queue** → **+ Draft** adds a snapshot of the current draft. Open or paste another document and repeat. **Play queue** starts the first entry and advances after natural completion. The queue lasts only for this session.
- **Save draft** explicitly saves a full text snapshot. The bookmark icon in **Read along** or **Bookmark** in the Library saves the current reading and sentence. A saved book remembers its position across restarts. Use **Resume**, **Restart**, or a bookmarked sentence. Completing a book resets its resume position but keeps bookmarks. Saved readings use your current voice and speed. Selections and clipboard playback cannot be bookmarked directly.
- Saved text and sentence positions are **local plaintext**, not encrypted. The private `shelf.json` file is under `~/Library/Application Support/vox/` on macOS or `$XDG_DATA_HOME/vox/` (normally `~/.local/share/vox/`) on Linux. **Forget** removes the saved copy, not a separate draft or queue item. Each list holds up to 32 entries and 8 MiB total, with 16 bookmarks per saved book.
- **Sleep timer** stops playback after 15, 30 or 60 minutes, even with the reader closed. It does not stop a WAV export. Choose **Off** to cancel it.

### Continuing a long read

- **Switch headphones:** Press **Stop**, change the system's default output, then click **Resume** in the footer. If the audio device reports a disconnect, Vox waits for the same explicit action. You can also use the global pause/resume shortcut or `vox toggle`. There is no need to reselect the text. **Read aloud** starts the draft instead.
- **Find your place:** Rewind 15 seconds in the reader or floating player. Previous and next jump between blank-line-separated paragraphs. Jumping resets the elapsed clock and rewind range. Seeking while paused keeps playback paused.
- **Forget a selection:** Click **×** beside **Resume**. Vox keeps just one reading in memory, including the text, original voice and pronunciation rules, and up to 60 seconds of completed source audio. Finishing, starting another request (including preview or export), or quitting also discards it. Previews and exports are not resumable.

Vox resumes from the last reported playback position, not the end of the generated buffer. Device latency and regenerating an incomplete or evicted phrase can cause a small timing difference. If the operating system silently reroutes audio instead of reporting a disconnect, stop playback before changing outputs.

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

- **macOS:** For selection in other apps, enable Vox in **System Settings → Privacy & Security → Accessibility**. If running the binary from a terminal, macOS may attribute the request to that terminal. Rebuilding the ad hoc signed app may require granting access again. Vox refuses fields identified as secure by Accessibility and discards selections if focus moves during capture. Some apps do not expose selected text. The reader and clipboard action do not require selection access.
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
vox extract --clean chapter.pdf
vox say --file book.epub --clean --output book.wav
printf '%s\n' 'This stays on the computer.' | vox say -o example.wav
```

`extract` writes text to stdout without loading a speech model. The player and WAV exporter use the same sentence, phrase and speed boundaries, but separate synthesis runs need not produce identical samples. Speed is a percentage from 50 to 250. Use stdin instead of command-line arguments for sensitive text to avoid shell history and process listings. These commands send actions to the running desktop app, not to standalone `vox say` processes:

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

Linux respects `XDG_CACHE_HOME`, `XDG_CONFIG_HOME` and `XDG_DATA_HOME`. Preferences store model, voice, speed, article cleanup, appearance, text size, floating player visibility and the optional checkpoint folder. Desktop control uses a local Unix socket with single-byte commands. No text or audio is sent to the model host.

### Pronunciation and long documents

Vox cleans up common Markdown headings, bullet points, link destinations and formatting without changing your draft. Inline code and fenced code content are retained. Phonon's language rules handle numbers, dates and addresses. To customize names or acronyms, place a JSON object like `{"JSX":"jay ess ex","SQL":"sequel"}` in `pronunciations.json` beside `preferences.json`. Changes apply on the next request. For one command, pass an inline object or a file path:

```sh
VOX_DICTIONARY='{"SQL":"sequel"}' vox say 'The SQL query finished.'
```

Matches are case-sensitive whole words, applied once before normalization. Use one word per key (up to 64 UTF-8 bytes) and up to 128 bytes per spoken form. The file limit is 64 KiB. If replacements would add over 3 KiB to a passage, Vox keeps that passage without substitutions.

Vox works in 1 KiB windows, then fits normalized text to **50 Phonon tokens** per phrase using the actual tokenizer. It prefers sentences, then clauses and whole words. Blank lines add a short pause. The desktop reader and WAV exporter use the same sentence and phrase boundaries. For word timing, the desktop reader decodes a phrase before playing it. Playback adjusts its buffer target between 0.45 and 1.5 seconds. If a phrase fails before any audio is sent, Vox retries once with a different seed. It never automatically repeats an audible prefix. Sustained silence, clipping, invalid samples or a stalled generator stop the read with an error instead of publishing a partial WAV.

**Language selection:** By default the chosen English voice stays active. A language hint appears when a passage looks non-English. Short or ambiguous passages keep the English voice. To opt into automatic routing for Spanish, French, German and Portuguese, launch Vox with `VOX_MULTILINGUAL_DIR` pointing at a trusted local [Phonon 40M multilingual checkpoint](https://huggingface.co/gradium/phonon-40m-multilingual/tree/6cd789ef4d045ecaaf164e8c49483f90f7346c48). This gated model is for noncommercial use only. Obtain `model.q8.gguf`, `default-voice.safetensors`, `config.json` and `tokenizer.json` from that revision. Vox verifies the weights and voice locally and never downloads this model. Routing is per passage, not per word, and can misclassify mixed languages. Gated voice synthesis has not been tested.

## Verification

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
tests/speech.sh target/release/vox
tests/long-speech.sh target/release/vox
```

The Rust suite needs no display, audio hardware or model download. The speech scripts use Python 3's standard library and the actual 31M model. They exercise stdin, WAV structure, signal level, duration at two speeds, invalid input and overwrite protection. The long check separates 252 words with enough whitespace to cross the old 128 KiB boundary, checks the end of the WAV and verifies rejection above 2 MiB. Each prints the temporary output directory for inspection.

To check browser selection on macOS, open `tests/selection.html` locally in Comet or Chrome. Test both **Short sample** and **Long sample** (224,999 bytes). Once the page highlights the sample, press **Ctrl + Option + V** without switching windows. Pause and resume with **Ctrl + Option + Space**, then stop in the floating player. No Copy command is needed.

For a Linux desktop smoke test, warm the model cache with the speech test first. `tests/desktop-x11.sh` uses Xvfb, xdotool, xclip, scrot, PulseAudio and the ALSA Pulse plugin. It checks that keyboard playback and selection bring up the player, stopping hides it, and the clipboard survives. Inspect `reader.png`, `paused.png` and `settings.png` in the printed directory for the draft, paused controls and compact layout. On the tested NixOS host:

```sh
mkdir -p target/desktop
nix-shell -p xvfb-run xdotool scrot pulseaudio alsa-plugins xclip --run '
  export TMPDIR="$PWD/target/desktop"
  for p in $buildInputs; do
    case $p in *alsa-plugins*) export ALSA_PLUGIN_DIR="$p/lib/alsa-lib" ;; esac
  done
  tests/desktop-x11.sh ./result/bin/vox
'
```

### Initial 0.1.0 validation

| Environment | Checks performed |
| --- | --- |
| Both native builds | Locked release build, 31 Rust tests per platform, strict Clippy, real 31M model download and cached synthesis, WAV and negative CLI checks. The test sentence at 2× was half the normal duration on both platforms. |
| Reader and player | Rune tests for paste, file drop, undo, preview isolation, export protection and playback levels. Native light and dark layouts on both platforms, including 600 × 530 and 780 × 650 on X11 and a large Retina window on macOS. |
| macOS, Apple Silicon | Rustfmt and ShellCheck, plist and code signature checks, library linkage, ZIP extraction and signature verification, Launch Services startup, native UTF-8 import and 9.28-second WAV export, shortcut capture from a separate AppKit text view and the focused draft, HUD controls, background close and reopen. |
| NixOS, x86-64 | Cargo shell and sandboxed `nix-build` with tests, repeated build with identical output path, isolated user-prefix installation and desktop entry validation. The packaged reader ran without the development shell's library path. |
| X11, Xvfb | Read PRIMARY via global shortcut while preserving a different clipboard, pause via shortcut, resume and stop via IPC, HUD visibility, Voices page, D-Bus menu inspection and background reopen through the tray service. |
| Wayland, headless Sway | PRIMARY and clipboard capture, pause and stop via IPC, floating player appearance and dismissal. The test session did not provide a working global shortcut portal, so this covered the fallback, not portal approval. |

The final builds address earlier compiler, linker and packaging failures by pinning Rust, using the Apple SDK, syncing the locked Sonic dependency, building the locked AWS-LC sources and restoring Rune's relative shader and font paths for Nix. Linux GUI tests used a private PulseAudio null sink and software rendering, not physical speakers. Physical Linux playback, other distributions, gated voice output and public macOS distribution remain unverified. Windows is outside the target platforms.
