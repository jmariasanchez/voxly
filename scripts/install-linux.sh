#!/bin/sh
set -eu
if [ "${1:-}" != --install ] || [ $# -gt 3 ]; then
    echo "Usage: $0 --install [executable [absolute-user-prefix]]" >&2
    exit 1
fi
root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
bin=${2:-"$root/target/release/vox"}
prefix=${3:-"$HOME/.local"}
case "$prefix" in
    /*) ;;
    *) echo 'Expected an absolute user prefix' >&2; exit 1 ;;
esac
# Reject characters requiring extra desktop Exec escaping.
case "$prefix" in
    *'%'*|*'"'*|*'$'*|*'`'*|*'\'*|*'
'*) echo 'Unsupported desktop entry path' >&2; exit 1 ;;
esac
[ -f "$bin" ] && [ -x "$bin" ] || { echo "Not executable: $bin" >&2; exit 1; }
id=dev.jmariasanchez.vox
apps=$prefix/share/applications
icons=$prefix/share/icons/hicolor
mkdir -p "$prefix/bin" "$apps" "$icons/32x32/apps" "$icons/scalable/apps"
install -m 755 "$bin" "$prefix/bin/vox"
install -m 644 "$root/assets/vox-32.png" "$icons/32x32/apps/$id.png"
install -m 644 "$root/assets/vox.svg" "$icons/scalable/apps/$id.svg"
while IFS= read -r line; do
    case "$line" in
        Exec=*) printf 'Exec="%s/bin/vox"\n' "$prefix" ;;
        *) printf '%s\n' "$line" ;;
    esac
done < "$root/packaging/$id.desktop" > "$apps/$id.desktop"
printf '%s\n' "$apps/$id.desktop"
