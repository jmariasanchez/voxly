# Preparing a Voxly release

Keep the repository private until its name, commit metadata (including author emails), screenshots, model terms and release contents have been reviewed. A draft is not a public release. Changing repository visibility is a separate decision.

## Candidate checks

1. Match `Cargo.toml`, `Cargo.lock`, [release notes](../CHANGELOG.md), installation examples and the proposed `v` tag. Run the [local checks](../README.md#verification) and both native Verify jobs on the exact commit.
2. Run `cargo audit` with a current advisory database and `gitleaks git --redact` on a full clone. Review unmaintained dependencies too. Regenerate [notices](../THIRD_PARTY_NOTICES.md) with the instructions in `scripts/notices.py` after any dependency, toolchain or embedded asset change. Do not include model weights, caches, reading history, signing material or test captures in archives.
3. Check a clean first launch, the model download and an offline restart. Test **Try sample**, paste, denied and granted selection access, read along, save and resume after restart, and WAV export. With existing Vox data, verify Voxly can read it without changing the original files.
4. Run the [audio and X11 checks](../tests/quality/README.md) and `tests/quality/wayland.sh target/release/voxly` with Weston. Separately test real Wayland shortcut permissions, Bluetooth disconnect, reconnect and resume on physical hardware. Null sinks and simulated latency do not qualify. Record the OS, output route, result and any skipped checks privately, not user text or audio.

## Artifacts

**Linux:** use the `linux-x86_64` artifact from the verified Ubuntu run. Extract it on a clean machine, run `./scripts/install-linux.sh --install` then `./scripts/install-linux.sh --check` from the extracted folder, and test the menu shortcut. A NixOS build references its Nix store and is not the standard Linux download. Test NixOS with `nix-build` separately.

**Apple silicon:** a local `scripts/package-macos.sh` build is ad hoc by default. Do not distribute it. On a clean checkout of the candidate, use an installed Developer ID Application identity and a previously configured `notarytool` Keychain profile. Keep credentials out of the tree, shell history and CI logs. With the full certificate name in `VOXLY_SIGN_IDENTITY` and the profile name in `VOXLY_NOTARY_PROFILE`, run:

```sh
scripts/release-macos.sh
```

The script signs with hardened runtime and timestamp, submits the ZIP to Apple, staples the ticket and verifies the extracted app with Gatekeeper. Only use the final `dist/Voxly-<version>-macos-arm64.zip`. Check a browser-downloaded copy on another Mac before release. Never instruct users to disable Gatekeeper.

## Draft and review

An approved `v<version>` tag runs both platforms again. The draft workflow requires the tag to match the manifest and attaches the Linux archive and `SHA256SUMS` only. It marks beta versions as prereleases. Do not create a second draft for an existing tag.

Attach the notarized ZIP to the same draft. Regenerate `SHA256SUMS` in a clean directory containing exactly the two final downloads. For example:

```sh
version=0.1.0-beta.1
shasum -a 256 "Voxly-$version-macos-arm64.zip" "voxly-$version-linux-x86_64.tar.gz" > SHA256SUMS
shasum -a 256 -c SHA256SUMS
```

Replace the draft checksum file, download the assets again and verify both. Review the release text, remove the unreleased label and confirm the prerelease flag. Publication is always manual. Once public, check the release listing without credentials and verify **Settings → Check now** from an older beta. Stable clients should ignore prereleases.
