# Generated tests and the playback model

Run from the repository root. Neither check uses a model download, a display or an audio device. Hegel is a Rust dev dependency. Java is needed only for the separate TLA+ check.

## Hegel: run the Rust implementation

`cargo test --release --locked` includes ten [Hegel properties](https://hegel.dev/). To run the suite with a fixed seed, 2,000 examples per property and generation statistics:

```sh
HEGEL_SEED=20261221 HEGEL_TEST_CASES=2000 HEGEL_STATISTICS=1 \
  cargo test --release --locked -- --nocapture
```

For another run change or omit the seed. When a property fails, keep the minimized input from Hegel and repeat the command with the same seed and the individual test name. Run the commands in `nix-shell` for a source checkout on NixOS.

| Module | Inputs and assertions |
| --- | --- |
| `src/engine.rs` | UTF-8 around the 1 KiB window boundary, with exact byte reconstruction. |
| `src/prepare.rs` | Pasted markup and Unicode controls, bounded cleanup, pronunciation boundaries and single-pass replacement. |
| `src/quality.rs` | Token fitting with a synthetic non-monotonic cost, PCM validation across different block boundaries, and an injected stream failure or cancellation at different positions. A delivered prefix must never play twice. |
| `src/audio.rs` | Underruns and refills, playback time monotonicity, level range and sample preservation at six rates. |
| `src/desktop.rs` | Sequences of new reads, selections, clipboard requests, previews, exports, cancellations and delayed completions. Compare the real request identity guard with a reference index, without starting the native speech thread. |
| `src/desktop/reading.rs` | Inject a disconnect at different playback times with future phrases already queued. Resume or rewind and verify the cursor, offset, speed, source and request identity. |

The generated tests exercise the implementation with synthetic inputs, not real model accuracy. Use the [speech quality checks](../quality/README.md) for actual voices, local transcription and device restart.

## TLA+: explore playback orderings

```sh
tests/formal/check.sh
# Alternatively, on NixOS:
nix-shell -p jdk21_headless curl --run tests/formal/check.sh
```

The script uses Bash, Java, `curl` and `sha256sum` or `shasum`. It caches [TLC 1.8.0](https://github.com/tlaplus/tlaplus/releases/tag/v1.8.0) under `target/formal/` and checks SHA-256 before use. For offline use, set `TLA2TOOLS_JAR` to that release's `tla2tools.jar`. Each run prints its own working directory for inspecting any generated counterexample.

`Playback.tla` models one serialized engine. `Request` and `Stop` invalidate the previous token, as in `State::dispatch` and `State::stop`. `Deliver` represents the `State::current` guard used by desktop worker callbacks. `Start`, `Retry`, `Produce` and `Release` model the lease and channel in `quality::Workers::stream`. `Append`, `Play` and `EOF` represent the handoff to `audio::Player` and draining the final samples.

`Playback.cfg` checks four requests, five blocks per request, three producer leases, two channel slots and a scaled two-slot sink. Four requests allow a new read to arrive while three cancelled producers still occupy every slot. Five blocks exceed the combined model channel and sink capacity. With these bounds TLC explores 6,834 distinct states.

- `Bounds` and `LatestWins` check capacity, block accounting and current request identity.
- `Safety` checks that stale callbacks do not change the active job, no sound advances while paused and retries only start before the first block is sent.
- `Progress` assumes weak fairness of internal work and an eventually unpaused reader. It checks that requests resolve, including by cancellation or failure, and that an uninterrupted drain plays its tail.

The model groups native teardown into a lease, treats deadlines as possible failures rather than real clocks and omits the adaptive timer and in-flight emit. It does not prove the Rust code, audio driver behavior or unbounded liveness. Keep the bounds and transitions aligned with the code when changing the worker protocol.

`Resume.tla` separately checks recovery safety across four runs, five blocks and up to three blocks of lookahead (915 distinct states). Stopping or losing the device saves the rendered position. Explicit resume starts a new generation at that position or one block earlier. A new request or Forget invalidates the checkpoint, and late events cannot advance a different generation. This model assumes reconstructible blocks and does not assert sample accuracy or eventual device availability.
