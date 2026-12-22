#!/usr/bin/env bash
# Opt in: tests/quality/stress-x11.sh /path/to/voxly (Linux, default model cached).
set -euo pipefail
[[ $# == 1 && -f $1 && -x $1 && $(uname -s) == Linux ]] || {
    echo "Usage (Linux): $0 path/to/voxly" >&2; exit 2
}
for cmd in Xvfb xauth mcookie xdotool xclip pulseaudio pactl timeout; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 2; }
done
voxly=$1
work=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-stress.XXXXXXXX")
echo "Stress artifacts: $work"
unset DISPLAY WAYLAND_DISPLAY VOXLY_MODEL_DIR PULSE_SINK PULSE_SOURCE
export XDG_SESSION_TYPE=x11 XDG_RUNTIME_DIR="$work" XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data"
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
    pulse=$!
    until_ready sink_ready
}
hud() { xdotool search --onlyvisible --name '^Voxly player$' >/dev/null; }
playing() { hud && timeout 3 pactl list short sink-inputs | grep -q .; }
idle() {
    local inputs
    xdotool getdisplaygeometry >/dev/null && ! hud &&
        inputs=$(timeout 3 pactl list short sink-inputs) && [[ -z $inputs ]]
}
selected() { [[ $(timeout 2 xclip -o -selection primary 2>/dev/null) == "$1" ]]; }
select_text() {
    local text="Selection $1. $passage"
    xclip -quiet -selection primary <<<"$text" 2>>"$work/clip.log" &
    until_ready selected "$text"
    "$voxly" selection
}
passage=$(printf 'This long passage keeps the generator busy during playback. %.0s' {1..100})
start_pulse
"$voxly" >"$work/voxly.log" 2>&1 &
app=$!
timeout 20 xdotool search --sync --onlyvisible --name '^Voxly$' >/dev/null
until_ready idle
select_text initial
until_ready playing
for i in {1..10}; do select_text "$i"; sleep .08; done
sleep .5
until_ready playing
"$voxly" toggle
sleep 1
# Rodio pauses its source, not the Pulse stream.
playing
"$voxly" stop
until_ready idle

select_text loss
until_ready playing
kill "$pulse"
wait "$pulse" || true
if sink_ready; then echo 'Private sink survived shutdown' >&2; exit 1; fi
sleep "${VOXLY_PULSE_LOSS_SLEEP:-3}"
kill -0 "$app"
"$voxly" stop
start_pulse
until_ready idle
select_text recovery
until_ready playing
"$voxly" stop
until_ready idle
"$voxly" quit
wait "$app"
echo 'X11 stress and private Pulse restart passed'
