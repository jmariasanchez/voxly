#!/usr/bin/env python3
"""Offline PCM16 probe. Never plays or records sound."""
import argparse
from array import array
import json
import math
from operator import mul
import random
import statistics
import sys
import wave

RATE = 8000
MS = RATE // 1000
WIDTH = 160


def pulses(count):
    rng = random.Random(42)
    for i in range(count):
        # Distinct, smoothed noise bursts prevent matching the wrong period.
        noise = [rng.randrange(-3000, 3001) for _ in range(WIDTH + 1)]
        yield (1 + 2 * i) * RATE, [(a + b) // 2 for a, b in zip(noise, noise[1:])]


def generate(path, count):
    samples = array('h', [0]) * (2 * count * RATE)
    for start, pulse in pulses(count):
        samples[start:start + WIDTH] = array('h', pulse)
    if sys.byteorder == 'big':
        samples.byteswap()
    with open(path, 'xb') as out, wave.open(out, 'wb') as wav:
        wav.setparams((1, 2, RATE, 0, 'NONE', ''))
        wav.writeframes(samples.tobytes())


def read_pcm(path):
    with wave.open(str(path), 'rb') as wav:
        if wav.getparams()[:3] != (1, 2, RATE):
            raise ValueError('expected mono 8000 Hz PCM16 WAV')
        samples = array('h', wav.readframes(wav.getnframes()))
        if len(samples) != wav.getnframes():
            raise ValueError('truncated recording')
        if sys.byteorder == 'big':
            samples.byteswap()
        return samples


def match(samples, pulse, origin):
    # Sliding normalized cross-correlation, permitting inverted polarity.
    start = max(0, origin)
    window = samples[start:max(start, origin + 900 * MS + WIDTH)].tolist()
    power = sum(x*x for x in pulse)
    energy = sum(x*x for x in window[:WIDTH])
    best = .45
    lag = None
    for i in range(len(window) - WIDTH + 1):
        if i:
            energy += window[i + WIDTH - 1]**2 - window[i - 1]**2
        if energy:
            dot = sum(map(mul, pulse, window[i:i + WIDTH]))
            score = abs(dot) / math.sqrt(power * energy)
            if score > best:
                best = score
                lag = (start + i - origin) / MS
    return lag


def measure(samples, count, offset_ms):
    offset = round(offset_ms * MS)
    lags = [match(samples, pulse, start + offset) for start, pulse in pulses(count)]
    points = [(1 + 2*i, lag) for i, lag in enumerate(lags) if lag is not None]
    if len(points) < max(3, math.ceil(count / 2)):
        raise ValueError('too few matching pulses: check offset, recording and count')
    times, delays = zip(*points)
    center = statistics.mean(times)
    slope = sum((t - center) * lag for t, lag in points) / sum((t - center)**2 for t in times)
    residuals = [lag - slope*t for t, lag in points]
    return dict(offset_ms=offset / MS, pulse_lags_ms=lags, missing=count - len(points),
                median_lag_ms=statistics.median(delays),
                drift_ppm=slope * 1000, jitter_rms_ms=statistics.pstdev(residuals))


def demo():
    # Synthetic 500 ms pre-roll, 120 ms delay and +250 ppm, one dropout.
    samples = array('h', [0]) * (18 * RATE)
    for i, (start, pulse) in enumerate(pulses(9)):
        if i == 4:
            continue
        jitter = (1, -1, -1, 1, 0, 1, -1, -1, 1)[i]
        pos = start + (620 + jitter) * MS + round(start * .00025)
        samples[pos:pos + WIDTH] = array('h', (-x // 2 for x in pulse))
    return dict(synthetic=True, **measure(samples, 9, 500))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['generate', 'measure', 'demo'])
    parser.add_argument('wav', nargs='?')
    parser.add_argument('--count', type=int, default=30)
    parser.add_argument('--offset-ms', type=float, help='playback start minus capture start')
    args = parser.parse_args()
    if args.action == 'demo':
        print(json.dumps(demo()))
        return
    if not args.wav:
        parser.error('WAV path required')
    if args.count < 3:
        parser.error('need at least three pulses')
    try:
        if args.action == 'generate':
            if args.offset_ms is not None:
                parser.error('offset only applies to measure')
            generate(args.wav, args.count)
        else:
            if args.offset_ms is None or not math.isfinite(args.offset_ms):
                parser.error('supply a finite --offset-ms')
            print(json.dumps(measure(read_pcm(args.wav), args.count, args.offset_ms)))
    except (ValueError, OSError, EOFError, wave.Error) as exc:
        parser.error(str(exc))


if __name__ == '__main__':
    main()
