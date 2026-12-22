#!/bin/sh
# Distribution only. Never publish a development or ad hoc build under this name.
set -eu
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
cd "$root"
: "${VOXLY_SIGN_IDENTITY:?Set the full Developer ID Application certificate name}"
: "${VOXLY_NOTARY_PROFILE:?Set the name of your notarytool keychain profile}"
case "$VOXLY_SIGN_IDENTITY" in
    'Developer ID Application: '*) ;;
    *) echo 'Not a Developer ID Application identity' >&2; exit 1 ;;
esac
security find-identity -v -p codesigning | grep -Fq "\"$VOXLY_SIGN_IDENTITY\"" || {
    echo 'Developer ID Application identity not found' >&2; exit 1
}
version=$(sed -n '/^\[package\]$/,/^\[/s/^version = "\([0-9A-Za-z.+-]*\)"$/\1/p' Cargo.toml)
[ -n "$version" ] && [ "$(uname -m)" = arm64 ] || exit 1
dest="dist/Voxly-$version-macos-arm64.zip"
[ ! -e "$dest" ] || { echo "$dest already exists" >&2; exit 1; }
mkdir -p dist "$root/target"
stage=$(mktemp -d "$root/target/notary.XXXXXXXX")
echo "Notarization workspace: $stage"
cargo build --release --locked
lipo -verify_arch arm64 target/release/voxly
app="$stage/Voxly.app"
scripts/package-macos.sh target/release/voxly "$app"
codesign -dv --verbose=4 "$app" 2>&1 | grep -q '^Authority=Developer ID Application: '
ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/submit.zip"
xcrun notarytool submit "$stage/submit.zip" --keychain-profile "$VOXLY_NOTARY_PROFILE" --wait
xcrun stapler staple "$app"
xcrun stapler validate "$app"
spctl --assess --type execute --verbose "$app"
ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/release.zip"
ditto -x -k "$stage/release.zip" "$stage/unpacked"
codesign --verify --deep --strict "$stage/unpacked/Voxly.app"
xcrun stapler validate "$stage/unpacked/Voxly.app"
spctl --assess --type execute --verbose "$stage/unpacked/Voxly.app"
mv -n "$stage/release.zip" "$dest"
(cd dist && shasum -a 256 "${dest##*/}" > "${dest##*/}.sha256" && shasum -a 256 -c "${dest##*/}.sha256")
