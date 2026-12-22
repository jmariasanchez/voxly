#!/bin/sh
set -eu
if { [ "${1:-}" != --install ] && [ "${1:-}" != --check ]; } || [ $# -gt 3 ]; then
    echo "Usage: $0 --install|--check [executable [absolute-user-prefix]]" >&2
    exit 1
fi
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
default=$root/target/release/voxly
if [ -f "$root/bin/voxly" ]; then default=$root/bin/voxly; fi
bin=${2:-"$default"}
prefix=${3:-"$HOME/.local"}
case "$prefix" in
    /*) ;;
    *) echo 'Expected an absolute user prefix' >&2; exit 1 ;;
esac
# Reject characters requiring extra desktop Exec escaping.
case "$prefix" in
    *'%'*|*'"'*|*'$'*|*'`'*|*\\*|*'
'*) echo 'Unsupported desktop entry path' >&2; exit 1 ;;
esac
if [ ! -f "$bin" ] || [ ! -x "$bin" ]; then
    echo "Not executable: $bin" >&2
    exit 1
fi
id=dev.jmariasanchez.voxly
for file in "$root/packaging/$id.desktop" "$root/assets/voxly-32.png" "$root/assets/voxly.svg" \
    "$root/LICENSE" "$root/THIRD_PARTY_NOTICES.md" "$root/PRIVACY.md"; do
    if [ ! -r "$file" ] || [ ! -s "$file" ]; then
        echo "Missing package file: $file" >&2
        exit 1
    fi
done
apps=$prefix/share/applications
docs=$prefix/share/doc/voxly
icons=$prefix/share/icons/hicolor
desktop() {
    while IFS= read -r line; do
        case "$line" in
            Exec=*) printf 'Exec="%s/bin/voxly"\n' "$prefix" ;;
            *) printf '%s\n' "$line" ;;
        esac
    done < "$root/packaging/$id.desktop"
}
if [ "$1" = --check ]; then
    test -x "$prefix/bin/voxly"
    cmp "$bin" "$prefix/bin/voxly"
    cmp "$root/assets/voxly-32.png" "$icons/32x32/apps/$id.png"
    cmp "$root/assets/voxly.svg" "$icons/scalable/apps/$id.svg"
    desktop | cmp - "$apps/$id.desktop"
    for name in LICENSE THIRD_PARTY_NOTICES.md PRIVACY.md; do cmp "$root/$name" "$docs/$name"; done
else
    mkdir -p "$prefix/bin" "$apps" "$icons/32x32/apps" "$icons/scalable/apps" "$docs"
    install -m 644 "$root/LICENSE" "$root/THIRD_PARTY_NOTICES.md" "$root/PRIVACY.md" "$docs/"
    install -m 755 "$bin" "$prefix/bin/voxly"
    install -m 644 "$root/assets/voxly-32.png" "$icons/32x32/apps/$id.png"
    install -m 644 "$root/assets/voxly.svg" "$icons/scalable/apps/$id.svg"
    desktop | install -m 644 /dev/stdin "$apps/$id.desktop"
fi
printf '%s\n' "$apps/$id.desktop"
