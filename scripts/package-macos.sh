#!/bin/sh
set -eu
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
bin=${1:-"$root/target/release/voxly"}
app=${2:-"$root/target/release/Voxly.app"}
if [ $# -gt 2 ] || [ ! -f "$bin" ] || [ ! -x "$bin" ]; then
    echo "Usage: $0 [executable [output.app]] (build voxly first)" >&2
    exit 1
fi
version=$(sed -n '/^\[package\]$/,/^\[/s/^version *= *"\([0-9.]*\)[-+a-zA-Z0-9.]*".*/\1/p' "$root/Cargo.toml")
[ -n "$version" ] || { echo 'Missing package version' >&2; exit 1; }
contents=$app/Contents
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$bin" "$contents/MacOS/voxly"
install -m 644 "$root/assets/Voxly.icns" "$contents/Resources/Voxly.icns"
for file in LICENSE THIRD_PARTY_NOTICES.md PRIVACY.md; do
    install -m 644 "$root/$file" "$contents/Resources/$file"
done
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Voxly</string>
    <key>CFBundleIdentifier</key><string>dev.jmariasanchez.voxly</string>
    <key>CFBundleExecutable</key><string>voxly</string>
    <key>CFBundleIconFile</key><string>Voxly.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHumanReadableCopyright</key><string>Copyright © 2026 Jose Sanchez and Voxly contributors</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist"
case ${VOXLY_SIGN_IDENTITY:-} in
    '') codesign --force --sign - "$app" ;;
    'Developer ID Application: '*)
        codesign --force --options runtime --timestamp --sign "$VOXLY_SIGN_IDENTITY" "$app" ;;
    *) echo 'Expected a Developer ID Application identity' >&2; exit 1 ;;
esac
codesign --verify --deep --strict "$app"
printf '%s\n' "$app"
