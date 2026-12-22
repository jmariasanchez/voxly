#!/usr/bin/env bash
# Opt in: tests/quality/library-x11.sh /path/to/voxly (Linux, default model cached).
set -euo pipefail
[[ $# == 1 && -f $1 && -x $1 && $(uname -s) == Linux ]] || {
    echo "Usage (Linux): $0 path/to/voxly" >&2; exit 2
}
for cmd in Xvfb xauth mcookie xdotool xclip scrot pulseaudio pactl timeout python3; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 2; }
done
voxly=$1
work=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-library.XXXXXXXX")
echo "Library artifacts: $work"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET VOXLY_MODEL_DIR PULSE_SINK PULSE_SOURCE
export XDG_SESSION_TYPE=x11 XDG_RUNTIME_DIR="$work" XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$work/no-bus" XAUTHORITY="$work/auth"
export PULSE_SERVER="unix:$work/native" PULSE_RUNTIME_PATH="$work/pulse"
export ALSA_CONFIG_PATH="$work/alsa.conf" PULSE_CLIENTCONFIG="$work/client.conf"
printf 'autospawn = no\n' > "$PULSE_CLIENTCONFIG"
printf 'pcm.!default { type pulse }\nctl.!default { type pulse }\n' > "$ALSA_CONFIG_PATH"
cleanup() {
    local child
    while read -r child; do
        kill "$child" 2>/dev/null || true
    done < <(jobs -pr)
}
trap cleanup EXIT
trap 'exit 130' INT TERM
until_ready() {
    local end=$((SECONDS + 45))
    until "$@"; do
        (( SECONDS < end )) || { echo "Timeout: $*" >&2; exit 1; }
        sleep .1
    done
}
# Xvfb chooses an unused display. Never inherit or probe the caller's display.
cookie=$(mcookie)
: > "$XAUTHORITY"
xauth add :0 . "$cookie"
Xvfb -displayfd 3 -nolisten tcp -auth "$XAUTHORITY" -screen 0 1140x920x24 \
    3>"$work/display" >"$work/x.log" 2>&1 &
until_ready test -s "$work/display"
read -r number < "$work/display"
[[ $number =~ ^[0-9]+$ ]]
export DISPLAY=":$number"
xauth add "$DISPLAY" . "$cookie"

sink_ready() { timeout 3 pactl list short sinks 2>/dev/null | grep -qw voxly_test; }
start_pulse() {
    pulseaudio -n --daemonize=no --exit-idle-time=-1 \
        -L 'module-null-sink sink_name=voxly_test' \
        -L "module-native-protocol-unix socket=$work/native auth-anonymous=1" \
        >>"$work/pulse.log" 2>&1 &
    until_ready sink_ready
}
hud() { xdotool search --onlyvisible --name '^Voxly player$' >/dev/null; }
playing() { hud && timeout 3 pactl list short sink-inputs | grep -q .; }
idle() {
    local inputs
    xdotool getdisplaygeometry >/dev/null && ! hud &&
        inputs=$(timeout 3 pactl list short sink-inputs) && [[ -z $inputs ]]
}
selected() {
    local actual
    actual=$(timeout 2 xclip -o -selection "$1" 2>>"$work/clip.log") && [[ $actual == "$2" ]]
}
copy_text() {
    printf '%s' "$2" > "$work/$1.txt"
    xclip -quiet -selection "$1" < "$work/$1.txt" 2>>"$work/clip.log" &
    until_ready selected "$1" "$2"
}
control() {
    timeout 5 xdotool windowfocus --sync "$window" key --clearmodifiers "ctrl+$1"
}
launch() {
    "$voxly" >>"$work/voxly.log" 2>&1 &
    app=$!
    window=$(timeout 20 xdotool search --sync --onlyvisible --limit 1 --name '^Voxly$')
    until_ready idle
    sleep .5
}
quit() { control q; timeout 15 tail --pid="$app" -f /dev/null; wait "$app"; }
start_pulse
launch
passage=$(printf 'The keeper checked the weather at station %s. ' {1..24})
copy_text clipboard "First ${passage% }"$'\n\n'"Second ${passage% }"
control v
sleep .5
control Return
until_ready playing
control bracketright
sleep 2
until_ready playing
control b
sleep .5
"$voxly" stop
until_ready idle
shelf="$XDG_DATA_HOME/voxly/shelf.json"
until_ready test -s "$shelf"
python3 -I - "$shelf" "$work/clipboard.txt" <<'PY'
import json, stat, sys
from pathlib import Path
shelf, draft = map(Path, sys.argv[1:])
assert stat.S_IMODE(shelf.stat().st_mode) == 0o600
[item] = json.loads(shelf.read_text())
assert item['text'] == draft.read_text()
[mark] = item['marks']
for position in (mark, item['resume']):
    assert type(position) in (int, float) and position > 0, position
PY
cp "$shelf" "$work/before.json"
copy_text primary "Private synthetic selection. $passage"
"$voxly" selection
until_ready playing
control b
sleep .5
cmp "$work/before.json" "$shelf"
"$voxly" stop
until_ready idle
quit
cmp "$work/before.json" "$shelf"
launch
control u
sleep 1
scrot "$work/library.png"
quit
echo 'Check library.png for the saved First draft and its bookmark.'
