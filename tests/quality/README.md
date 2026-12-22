# Speech quality checks

Run from the repository root on macOS or Linux. The benchmark needs Python 3.10+ and the release CLI, not an audio device. The first default-model run can download weights. Warm the cache first if measuring local latency. Use the same machine, power mode, model, pronunciation dictionary and cases for comparisons.

```sh
cargo build --release --locked
python3 -B -m unittest discover -s tests/quality
mkdir -p target/quality
python3 tests/quality/corpus.py > target/quality/local.jsonl
python3 tests/quality/benchmark.py target/release/voxly \
  --cases target/quality/local.jsonl --limit 10 \
  --max-rtf 1 --min-rms 0.001 --max-silence 0.99
```

The default corpus contains 500 generated hard sentences and six original multi-paragraph documents. Remove `--limit` for the full run. Use `--model` and `--voice` for a different installed voice. Optional corpus flags:

- `--stress` adds one 8,570-word read. Duration depends on the voice. Use `tail -n 1` on the resulting JSONL to isolate it when not also using `--gradium`.
- `--gradium` downloads the 500 English [Gradium hard sentences (202610)](https://huggingface.co/datasets/hf-audio/gradium-hard-sentences-202610/tree/2911a3d7e55a5b069ff279091ec9691e22aec9da) by Gradium from the Open TTS Leaderboard copy, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Only ID, category and text are used. The generator checks revision headers and SHA-256 before emitting cases. Do not silently update the pin when the upstream snapshot changes.

## Reading the report

Each input line is JSON, for example `{"id":"currency-1","category":"money","text":"I paid $2.","reference":"I paid two dollars."}`. The benchmark runs a fresh `voxly say --metrics -o ...` process per case with text on stdin. It prints per-case JSON to stdout and a summary to stderr. Use `--output target/quality/run-01` to retain numbered WAVs, `results.jsonl` and `summary.json`. Choose a fresh path and use synthetic or shareable text only. Without `--output` the WAVs live in a temporary directory for the run.

- `first_audio_ms` is time to the first generated block written into the WAV writer, not speaker latency. `synthesis_ms` includes voice setup, cache checks and file finalization. Both exclude CLI parsing. Real-time factor (`rtf`) is synthesis time divided by audio duration. Below 1 means faster than playback.
- `peak_rss_mib` measures the Voxly process, not the transcription program. `rms` uses a linear full-scale reference. `silence` is the fraction of samples within 32 PCM16 steps of zero, **not** the duration of a continuous gap. `clipping` counts samples at either Voxly output rail.
- `--help` lists per-case limits. Exceeding a configured limit, a timeout, an invalid WAV, a failed command or no cases returns a nonzero exit status. With no thresholds this checks successful measurement, not subjective voice quality. Listen to retained WAVs when comparing timing, pitch or pronunciation.

## Local transcription (optional)

Install `ffmpeg` and `whisper-cli` from whisper.cpp, then point the adapter at a local English model. It resamples to 16 kHz and transcribes via stdin. No recognizer is linked into Voxly.

```sh
tail -n 6 target/quality/local.jsonl > target/quality/docs.jsonl
VOXLY_WHISPER_MODEL=/path/to/ggml-tiny.en.bin \
  python3 tests/quality/benchmark.py target/release/voxly \
  --cases target/quality/docs.jsonl --asr tests/quality/whisper.sh
```

Any local executable accepting the WAV path and writing plain text to stdout can replace the adapter. Word error rate (WER) counts insertions, deletions and substitutions relative to `reference` or, by default, `text`. The corpus rate weights by reference length. Empty transcripts fail. Alignment is limited to 2,000 edits per case. Case, apostrophes and punctuation are normalized, but different ways of writing numbers can still register as errors. A transcription error is not necessarily a synthesis error. Check the corresponding audio before changing normalization. Use `--max-wer` only with a calibrated reference set.

With `--asr`, `skipped_words` counts deletions and `repeated_words` counts inserted words that exactly echo an adjacent transcript span (including multiple copies). `skipped_phrases` and `repeated_phrases` count corresponding contiguous runs of at least two words. Add e.g. `--max-skipped-phrases 0 --max-repeated-words 1` to fail individual cases. All four metrics accept `--max-...` limits. Intentional repeats matching the reference are not errors. Alignment ties, substitutions and mixed insertions can hide or misclassify events.

## Bluetooth or speaker loopback (offline analysis)

`latency.py` only handles files or synthetic samples. It never opens an audio device. Run `python3 tests/quality/latency.py demo` for **synthetic** 120 ms initial lag, +250 ppm drift, ±1 ms jitter and a missing fifth pulse.

```sh
python3 tests/quality/latency.py generate reference.wav --count 30
# Separately supply capture.wav. Example: recording started 500 ms before playback.
python3 tests/quality/latency.py measure capture.wav --count 30 --offset-ms 500
```

Only with explicit consent for playback and recording, use a local recorder with a shared timeline. Play the reference once at low volume through the selected device and capture near the speaker or unworn earcup. Export mono 8 kHz PCM16 WAV without trimming silence or stretching time. Keep the same pulse count (one every two seconds). Use playback submission time minus recording start in ms, negative for late capture. Disable automatic latency compensation. Without known timing, absolute delay is unknown. A software monitor may bypass Bluetooth entirely.

The analyzer regenerates each probe and finds the strongest absolute normalized correlation above 0.45 at 0–900 ms lag (0.125 ms steps). Missing matches are `null`, with at least half and at least three required. Inspect per-pulse lags for echoes and jumps before relying on median lag, linear drift (+1000 ppm means lag grows 1 ms/s) and RMS jitter about that fit. Results include acoustic travel, capture buffering and clock mismatch, not isolated Bluetooth or Voxly UI latency. Compare with a wired baseline using the same recording chain.

## Playback timing and export parity

```sh
VOXLY_TEST_PHONON=1 cargo test --release --locked seek_preserves
VOXLY_TEST_PHONON=1 cargo test --release --locked tracked_and_exported
```

The first test uses the real 31M checkpoint when opted in. It changes speed from 1.0× to 1.4×, seeks half a second into the second paragraph and compares every remaining PCM sample with the uninterrupted WAV. Without the environment variable the same test uses a synthetic signal. This checks cached audio and timing, not the accuracy of a physical speaker clock.

The second test checks that tracked reading and untracked WAV export produce the same ordered phrase cursors and tempo at 1.4×. It also checks that word cues advance in tracked speech. Without `VOXLY_TEST_PHONON=1` it only checks the transcript. Phonon can vary between generations, so this is not a binary WAV comparison.

Set `VOXLY_SYNC_METRICS=1` before launching the desktop app to log `VOXLY_SYNC` when each tracked reading is released. Mean and maximum lag compare the audio renderer clock with the timestamp being handled on the UI thread. `max_step_ms` is the largest forward clock step between updates. These values can reveal a stalled UI, not the time a pixel or sound reaches you. Word boundaries are estimates within each phrase, not forced alignments.

## Linux playback and recovery

Run the [X11 smoke test](../../README.md#verification) first. In the same environment, add `util-linux` for `mcookie`, plus Xvfb and `xauth` if not provided by `xvfb-run`. Use a short, writable `TMPDIR` for Unix sockets.

```sh
tests/quality/stress-x11.sh target/release/voxly
tests/quality/resume-x11.sh target/release/voxly
VOXLY_SYNC_METRICS=1 tests/quality/read-along-x11.sh target/release/voxly
tests/quality/library-x11.sh target/release/voxly  # also requires Python 3
```

Each script starts its own display and PulseAudio null sink. The stress test replaces a long PRIMARY selection ten times, toggles playback, stops, shuts down only the private server, then verifies a fresh read after restart. The resume test disconnects the private sink during playback, empties PRIMARY and verifies that `voxly toggle` restores the stream after restart. It exercises paragraph and rewind shortcuts. Inspect the optional `scrot` captures for the elapsed clock and paragraph number. Neither test uses physical headphones or checks Bluetooth routing.

The read-along script checks player and stream liveness. Review its numbered screenshots: clicking jumps to sentence 3, playback advances, scrolling suspends following, and **Follow voice** returns to the highlight. The paused draft should scroll without covering the player. The buoy selection should appear only after Ctrl + L, Ctrl + ] should reveal the lighthouse paragraph, and the final two images should highlight different words in a single sentence. Check `voxly.log` for the clock statistics.

The library script uses its own XDG data directory. It checks private file permissions, a second-paragraph bookmark, and that selection playback does not alter the book. Inspect `library.png` after relaunch for the saved resume position and bookmark.

## Development measurements

During development, the 31M voice completed all 1,006 non-stress cases on Apple silicon with `--max-rtf 1 --min-rms 0.001 --max-silence 0.99`. An extended 13,571-word fixture produced 80:07 of audio, with 198 ms to the first WAV block and 399 MiB peak RSS. No five-second window was silent. These were synthesis runs, not listening tests. On NixOS, a separate six-document round trip using Whisper tiny.en measured 22 edits over 542 reference words (4.06%). With shared sentence planning, a repeat run measured 24 edits over 542 words (4.43%), seven deletion flags and no adjacent echoes. The only multiword deletion flag, “The county will keep its”, was recognized when transcribing the last ten seconds of the same WAV separately. Confirm flags against the recording. These results are observations, not portable performance targets.
