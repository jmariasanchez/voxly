#!/usr/bin/env bash
# Opt in: tests/quality/resume-x11.sh /path/to/voxly (Linux, default model cached).
set -euo pipefail
[[ $# == 1 && -f $1 && -x $1 && $(uname -s) == Linux ]] || {
    echo "Usage (Linux): $0 path/to/voxly" >&2; exit 2
}
for cmd in Xvfb xauth mcookie xdotool xclip pulseaudio pactl timeout; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 2; }
done
voxly=$1
work=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-resume.XXXXXXXX")
echo "Resume artifacts: $work"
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
hud_gone() { xdotool getdisplaygeometry >/dev/null && ! hud; }
selected() {
    local actual
    actual=$(timeout 2 xclip -o -selection primary 2>>"$work/clip.log") && [[ $actual == "$1" ]]
}
set_primary() {
    printf '%s' "$1" > "$work/$2.txt"
    xclip -quiet -selection primary < "$work/$2.txt" 2>>"$work/clip.log" &
    until_ready selected "$1"
}
evidence() {
    if command -v scrot >/dev/null; then
        # The HUD and main window paint on separate frames.
        sleep .3
        scrot "$work/$1.png" || echo "Screenshot failed: $1" >&2
    fi
}
# Exercise the GUI shortcuts. Stream and HUD checks establish liveness, not position.
control() {
    xdotool windowfocus --sync "$window" key --clearmodifiers "ctrl+$1"
    sleep .5
    until_ready playing
    evidence "$2"
}
passage=$(printf 'This long passage keeps the generator busy during playback. %.0s' {1..40})
text=$(printf 'Paragraph %s. %s\n\n' one "$passage" two "$passage" three "$passage")
start_pulse
"$voxly" >"$work/voxly.log" 2>&1 &
app=$!
window=$(timeout 20 xdotool search --sync --onlyvisible --limit 1 --name '^Voxly$')
until_ready idle
set_primary "$text" original
"$voxly" selection
until_ready playing
# Interrupt mid-phrase rather than during device startup.
sleep 3
playing
evidence original

kill "$pulse"
wait "$pulse" || true
if sink_ready; then echo 'Private sink survived shutdown' >&2; exit 1; fi
deadline=$((SECONDS + 20))
until hud_gone; do
    (( SECONDS < deadline )) || { echo 'HUD still visible after audio loss' >&2; exit 1; }
    sleep .1
done
kill -0 "$app"
evidence interrupted
# Empty PRIMARY rules out recovering by reading the current selection again.
set_primary '' empty
start_pulse
idle
selected ''
"$voxly" toggle
until_ready playing
sleep 3
playing
kill -0 "$app"
evidence resumed
control bracketright next
control bracketleft previous
control j rewind-15
"$voxly" stop
until_ready idle
evidence idle
"$voxly" quit
wait "$app"
echo 'X11 interrupted selection resume passed'
