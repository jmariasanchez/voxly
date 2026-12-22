#!/usr/bin/env bash
set -euo pipefail

[[ $# == 1 && -f $1 ]] || { echo "usage: $0 input.wav" >&2; exit 2; }
: "${VOXLY_WHISPER_MODEL:?set VOXLY_WHISPER_MODEL to a local Whisper model}"

ffmpeg -nostdin -v error -xerror -f wav -i "file:$1" -ac 1 -ar 16000 -c:a pcm_s16le -f wav pipe:1 |
    whisper-cli -m "$VOXLY_WHISPER_MODEL" -l en -nt -np -otxt -of - -f -
