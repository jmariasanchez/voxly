#!/usr/bin/env bash
# Exercise a real desktop without using the signed-in session's devices or clipboard.
set -euo pipefail
[[ $# == 1 && -x $1 ]] || { echo "Usage: $0 path/to/voxly" >&2; exit 2; }
exec xvfb-run -a -s '-screen 0 1140x920x24' bash -s -- "$1" <<'TEST'
set -euo pipefail
voxly=$1
work=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-desktop.XXXXXXXX")
echo "Desktop artifacts: $work"
unset WAYLAND_DISPLAY VOXLY_MODEL_DIR
export XDG_SESSION_TYPE=x11 XDG_RUNTIME_DIR="$work" XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$work/no-bus" PULSE_SERVER="unix:$work/pulse-socket"
export ALSA_CONFIG_PATH="$work/alsa.conf"
printf 'pcm.!default { type pulse }\nctl.!default { type pulse }\n' > "$ALSA_CONFIG_PATH"
pulseaudio -n --daemonize=no --exit-idle-time=-1 -L 'module-null-sink sink_name=voxly_test' \
    -L "module-native-protocol-unix socket=$work/pulse-socket auth-anonymous=1" > "$work/pulse.log" 2>&1 &
pulse=$!
cleanup() {
    if [[ -n ${pid:-} ]] && kill -0 "$pid" 2>/dev/null; then "$voxly" quit || true; fi
    kill "$pulse" 2>/dev/null || true
}
trap cleanup EXIT
"$voxly" > "$work/voxly.log" 2>&1 &
pid=$!
wait_for() { timeout 20 xdotool search --sync --onlyvisible --name "^$1$" | head -1; }
reader=$(wait_for Voxly)
xdotool windowfocus "$reader"
sleep 1
xdotool type --delay 40 'This is a test of direct typing on the welcome screen. The draft should survive playback.'
xdotool key ctrl+Return
wait_for 'Voxly player'
sleep 1
scrot "$work/reader.png"
"$voxly" stop
sleep .5
if xdotool search --onlyvisible --name '^Voxly player$'; then exit 1; fi
printf %s 'A new selection to read aloud without replacing either the clipboard or the draft.' | xclip -selection primary
printf %s 'Keep this clipboard.' | xclip -selection clipboard
xdotool key ctrl+alt+v
wait_for 'Voxly player'
sleep 4
xdotool key ctrl+alt+space
sleep .5
scrot "$work/paused.png"
[[ $(xclip -o -selection clipboard) == 'Keep this clipboard.' ]]
"$voxly" toggle
"$voxly" stop
xdotool windowsize "$reader" 600 530 key ctrl+comma
sleep .5
scrot "$work/settings.png"
"$voxly" quit
wait "$pid"
TEST
