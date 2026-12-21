#!/bin/sh
set -eu
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
bin=${1:-"$root/target/release/vox"}
app=${2:-"$root/target/release/Vox.app"}
if [ $# -gt 2 ] || [ ! -f "$bin" ] || [ ! -x "$bin" ]; then
    echo "Usage: $0 [executable [output.app]] (build vox first)" >&2
    exit 1
fi
version=$(sed -n '/^\[package\]$/,/^\[/s/^version *= *"\([0-9.]*\)[-+a-zA-Z0-9.]*".*/\1/p' "$root/Cargo.toml")
[ -n "$version" ] || { echo 'Missing package version' >&2; exit 1; }
contents=$app/Contents
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$bin" "$contents/MacOS/vox"
install -m 644 "$root/assets/Vox.icns" "$contents/Resources/Vox.icns"
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Vox</string>
    <key>CFBundleIdentifier</key><string>dev.jmariasanchez.vox</string>
    <key>CFBundleExecutable</key><string>vox</string>
    <key>CFBundleIconFile</key><string>Vox.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
printf '%s\n' "$app"
