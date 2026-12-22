#!/bin/sh
# Package a glibc Linux build on the release host. No libraries are bundled.
# Nix-built binaries still require their original Nix store dependencies.
set -eu
if [ "$#" != 2 ] || [ ! -f "$1" ] || [ ! -x "$1" ]; then
    echo "Usage: $0 path/to/voxly output.tar.gz" >&2
    exit 2
fi
case "$2" in
    *.tar.gz) ;;
    *) echo 'Expected .tar.gz output' >&2; exit 2 ;;
esac
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
version=$(sed -n '/^\[package\]$/,/^\[/s/^version = "\([0-9A-Za-z.+-]*\)"$/\1/p' "$root/Cargo.toml")
[ -n "$version" ] || { echo 'Missing package version' >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
name=voxly-$version
dest=$work/$name
mkdir -p "$dest/bin" "$dest/scripts" "$dest/assets" "$dest/packaging"
install -m 755 "$1" "$dest/bin/voxly"
install -m 755 "$root/scripts/install-linux.sh" "$dest/scripts/"
install -m 644 "$root/assets/voxly.svg" "$root/assets/voxly-32.png" "$dest/assets/"
install -m 644 "$root/packaging/dev.jmariasanchez.voxly.desktop" "$dest/packaging/"
for doc in LICENSE THIRD_PARTY_NOTICES.md PRIVACY.md; do
    install -m 644 "$root/$doc" "$dest/"
done
mkdir -p "$(dirname "$2")"
tar -czf "$2" -C "$work" "$name"
