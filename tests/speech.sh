#!/bin/sh
set -eu
[ "$#" -eq 1 ] || { echo "Usage: $0 path/to/voxly" >&2; exit 2; }
voxly=$1
dir=$(mktemp -d "${JCODE_SCRATCH_DIR:-${TMPDIR:-/tmp}}/voxly-speech.XXXXXXXX")
echo "Speech artifacts: $dir"
text='The quick brown fox jumps over the lazy dog.'
for speed in 100 200; do
    printf '%s\n' "$text" | "$voxly" say --speed "$speed" -o "$dir/$speed.wav"
done

python3 - "$dir" <<'PY'
import struct, sys, wave

def duration(speed):
    with wave.open(f'{sys.argv[1]}/{speed}.wav', 'rb') as wav:
        print(speed, wav.getparams())
        assert wav.getnchannels() == 1 and wav.getsampwidth() == 2
        assert wav.getframerate() == 24000 and wav.getcomptype() == 'NONE'
        frames = wav.getnframes()
        raw = wav.readframes(frames)
        assert len(raw) == frames * 2 and frames > 12000
        samples = [s for s, in struct.iter_unpack('<h', raw)]
        rms = (sum(s*s for s in samples) / frames) ** 0.5
        print(f'{speed}%: RMS {rms:.1f}')
        assert 100 < rms < 20000
        return frames / wav.getframerate()

normal, fast = duration(100), duration(200)
assert 0.35 < fast / normal < 0.7, (normal, fast)
PY

reject() {
    if printf '%s\n' "$1" | "$voxly" say -s "$2" -o "$3"; then
        echo "Unexpected success: speed=$2 output=$3" >&2
        exit 1
    fi
}
reject '   ' 100 "$dir/empty.wav"
reject "$text" 251 "$dir/invalid.wav"
[ ! -e "$dir/empty.wav" ] && [ ! -e "$dir/invalid.wav" ] || exit 1
printf 'keep' > "$dir/existing.wav"
reject "$text" 100 "$dir/existing.wav"
printf 'keep' | cmp - "$dir/existing.wav"
