#!/usr/bin/env bash
# Linux with Weston 13+ and a Vulkan driver (Mesa lavapipe works).
# Exercise a native window and IPC, without capturing pixels or playing audio.
set -euo pipefail
[[ $# == 1 && -f $1 && -x $1 && $(uname -s) == Linux ]] || {
    echo "Usage: $0 path/to/voxly" >&2; exit 2
}
for cmd in weston timeout grep sed awk; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 2; }
done
bin=$(realpath "$1")
work=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-wl.XXXXXXXX")
echo "Wayland logs: $work"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET VOXLY_MODEL_DIR VOX_MODEL_DIR XDG_ACTIVATION_TOKEN
export HOME="$work" XDG_RUNTIME_DIR="$work" XDG_SESSION_TYPE=wayland
export XDG_CONFIG_HOME="$work/config" XDG_DATA_HOME="$work/data" XDG_CACHE_HOME="$work/cache"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$work/no-bus" PIPEWIRE_REMOTE="$work/no-pipewire"
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"
export PULSE_SERVER="unix:$work/no-pulse" ALSA_CONFIG_PATH="$work/alsa.conf"
printf 'pcm.!default { type null }\n' > "$ALSA_CONFIG_PATH"
cleanup() {
    local pid
    while read -r pid; do kill "$pid" 2>/dev/null || true; done < <(jobs -pr)
    wait || true
}
trap cleanup EXIT
trap 'exit 130' INT TERM
until_ready() {
    local pid=$1 end=$((SECONDS + 30))
    shift
    until "$@"; do
        if ! kill -0 "$pid" 2>/dev/null || (( SECONDS >= end )); then
            echo "Failed waiting for $* (see $work)" >&2; exit 1
        fi
        sleep .1
    done
}
weston --no-config --backend=headless --renderer=pixman --socket=voxly-test \
    --idle-time=0 >"$work/weston.log" 2>&1 &
until_ready "$!" test -S "$work/voxly-test"
export WAYLAND_DISPLAY=voxly-test
WAYLAND_DEBUG=client timeout -k 3 100 "$bin" >"$work/client.log" 2>&1 &
app=$!
until_ready "$app" grep -Eq 'xdg_toplevel.*set_title\("Voxly' "$work/client.log"
# Ignore cursor and decoration buffers. The first xdg surface is the reader.
surface=$(sed -nE '/get_xdg_surface/ { s/.*(wl_surface[#@][0-9]+).*/\1/p; q; }' "$work/client.log")
[[ $surface =~ ^wl_surface[#@][0-9]+$ ]]
# shellcheck disable=SC2016 # $0 is the current awk record.
until_ready "$app" awk -v surface="$surface" '
    index($0, surface ".attach(wl_buffer") { attached = 1 }
    attached && index($0, surface ".commit()") { committed = 1 }
    END { exit !committed }
' "$work/client.log"
timeout 5 "$bin" quit
until_ready "$app" test ! -d "/proc/$app"
wait "$app"
echo 'PASS: native Wayland reader frame and IPC quit'
