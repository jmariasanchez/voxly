#!/usr/bin/env bash
# Opt in: tests/quality/read-along-x11.sh /path/to/voxly (Linux, default model cached).
set -euo pipefail
[[ $# == 1 && -f $1 && -x $1 && $(uname -s) == Linux ]] || {
    echo "Usage (Linux): $0 path/to/voxly" >&2; exit 2
}
for cmd in Xvfb xauth mcookie xdotool xclip scrot pulseaudio pactl timeout; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 2; }
done
voxly=$1
work=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-read-along.XXXXXXXX")
echo "Read-along artifacts: $work"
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
    xdotool windowfocus --sync "$window" key --clearmodifiers "ctrl+$1"
}
# Inspect screenshots for sentence position, scrolling and selection privacy.
# The HUD and audio checks establish liveness only.
evidence() {
    sleep .6
    until_ready "$2"
    sleep .3
    kill -0 "$app"
    scrot "$work/$1.png"
}
start_pulse
"$voxly" >"$work/voxly.log" 2>&1 &
app=$!
window=$(timeout 20 xdotool search --sync --onlyvisible --limit 1 --name '^Voxly$')
xdotool windowsize "$window" 780 650
until_ready idle

draft=$(printf 'At station %s, we stepped off the train to look around. Listen. The same bell rang twice across the valley. We climbed back aboard before the doors closed. ' {1..12})
copy_text clipboard "$draft"
control v
sleep .5
control Return
evidence 01-playing playing
xdotool mousemove --window "$window" "${VOXLY_CLICK_X:-300}" "${VOXLY_CLICK_Y:-280}" click 1
evidence 02-clicked playing
sleep 8
evidence 03-following playing
"$voxly" toggle
evidence 04-paused hud
xdotool mousemove --window "$window" 300 280 click --repeat 8 5
evidence 04a-browsing hud
xdotool mousemove --window "$window" 688 110 click 1
evidence 04b-refollow hud
control l
evidence 05-draft-paused hud
xdotool mousemove --window "$window" 300 280 click --repeat 6 5
evidence 05a-draft-scrolled hud
"$voxly" toggle
evidence 06-resumed playing
"$voxly" stop
evidence 07-stopped idle

# Keep the second paragraph below the fold and visually distinct.
first=$(printf 'Offshore buoy %s recorded the height and direction of each passing wave. ' {1..55})
second=$(printf 'Lighthouse keeper %s reported clear skies over the harbor. ' {1..15})
copy_text primary "$first"$'\n\n'"$second"
"$voxly" selection
evidence 08-selection-private playing
control l
evidence 09-selection-visible playing
control bracketright
evidence 10-second-paragraph playing
"$voxly" stop
until_ready idle

long=$(printf 'the keeper watched the tide climb past marker %s, ' {1..16})
copy_text primary "As the sun rose, ${long}and finally went home."
"$voxly" selection
until_ready playing
control l
evidence 11-first-phrase playing
sleep 15
evidence 12-next-phrase playing
"$voxly" stop
until_ready idle
"$voxly" quit
wait "$app"
echo 'Read-along scenario finished. Review the numbered screenshots.'
