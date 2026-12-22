#!/bin/sh
set -eu
[ "$#" -eq 1 ] || { echo "Usage: $0 path/to/voxly" >&2; exit 2; }
voxly=$1
dir=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-long-speech.XXXXXXXX")
echo "Speech artifacts: $dir"

python3 - "$dir" <<'PY'
from pathlib import Path
import sys

dir = Path(sys.argv[1])
first = ('Experienced photographers carefully adjusted their equipment before recording the magnificent sunrise above distant mountains. ' * 9).strip()
last = ('Curious travelers continued exploring the picturesque countryside until brilliant constellations appeared above the horizon. ' * 9).strip()
assert min(len(first), len(last)) > 1024
# Cross the old input limit without synthesizing hours of speech.
for name, size in [('long', 128 * 1024 + 1), ('oversized', 2 * 1024 * 1024 + 1)]:
    gap = '\n' + ' ' * (size - len(first) - len(last) - 2) + '\n'
    (dir / f'{name}.txt').write_bytes((first + gap + last).encode('ascii'))
PY

"$voxly" say --speed 100 -o "$dir/long.wav" < "$dir/long.txt"
python3 - "$dir/long.wav" <<'PY'
import struct, sys, wave

with wave.open(sys.argv[1], 'rb') as wav:
    assert wav.getnchannels() == 1 and wav.getsampwidth() == 2
    assert wav.getframerate() == 24000 and wav.getcomptype() == 'NONE'
    frames = wav.getnframes()
    seconds = frames / 24000
    assert seconds > 80, seconds
    wav.setpos(frames - 48000)
    tail = wav.readframes(48000)
    assert len(tail) == 96000
    rms = (sum(s*s for s, in struct.iter_unpack('<h', tail)) / 48000) ** 0.5
    print(f'{seconds:.1f}s, final two seconds RMS {rms:.1f}')
    assert rms > 100, rms
PY

if "$voxly" say -o "$dir/oversized.wav" < "$dir/oversized.txt" 2> "$dir/error.txt"; then
    echo 'Unexpected success for input over 2 MiB' >&2
    exit 1
fi
grep -Ei 'exceed|too (large|long)|2 MiB' "$dir/error.txt"
[ ! -e "$dir/oversized.wav" ]
