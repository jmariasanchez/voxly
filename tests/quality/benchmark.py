#!/usr/bin/env python3
"""Benchmark local voxly. JSONL cases: id, category, text, optional spoken reference.

Print per-case JSONL to stdout and summary JSON to stderr. --output retains
WAVs and both reports in a new directory. Limits apply to individual cases.
RMS is linear full scale. Clipping and silence are fractions of PCM samples
at either rail and below -60 dBFS respectively. RTF includes model loading and WAV finalization, not CLI startup or ASR.
"""
import argparse
from array import array
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unicodedata
import wave


def audio_metrics(path):
    count = squares = clipped = silent = 0
    with wave.open(str(path), 'rb') as wav:
        if wav.getsampwidth() != 2 or wav.getnchannels() != 1 or not wav.getframerate():
            raise ValueError('expected mono PCM16')
        while True:
            samples = array('h', wav.readframes(65536))
            if not samples:
                break
            if sys.byteorder == 'big':
                samples.byteswap()
            count += len(samples)
            for x in samples:
                squares += x * x
                clipped += abs(x) >= 32767  # voxly maps -1 to -32767
                silent += abs(x) <= 32
        if not count or count != wav.getnframes():
            raise ValueError('empty or truncated WAV')
        return dict(duration_s=count / wav.getframerate(), rms=math.sqrt(squares / count) / 32768,
                    clipping=clipped / count, silence=silent / count)


def words(text):
    text = unicodedata.normalize('NFKC', text).casefold()
    return re.findall(r'[^\W_]+', text.replace("'", '').replace('’', ''))


def word_errors(reference, transcript):
    a, b = words(reference), words(transcript)
    if not a:
        raise ValueError('no reference words')
    # Store each winning edit and its pre-match endpoint in one integer.
    # Traceback costs O(edits**2), not O(reference * transcript).
    trace = []
    front = {0: 0}
    for edits in range(2001):
        following = {}
        layer = array('I', [0]) * (2 * edits + 1)
        trace.append(layer)
        for k, entry in front.items():
            layer[k] = entry
            i = entry >> 2
            j = i - k
            while i < len(a) and j < len(b) and a[i] == b[j]:
                i += 1
                j += 1
            if i == len(a) and j == len(b):
                return alignment_metrics(a, b, trace)
            for di, dj in ((1, 1), (0, 1), (1, 0)):
                if i + di <= len(a) and j + dj <= len(b):
                    key = k + di - dj
                    if key not in following or following[key] >> 2 < i + di:
                        following[key] = ((i + di) << 2) | (di << 1) | dj
        front = following
    raise ValueError('WER exceeds 2000-edit work limit, split the case')


def alignment_metrics(a, b, trace):
    edits = len(trace) - 1
    result = dict(wer=edits / len(a), reference_words=len(a), insertions=0,
                  deletions=0, substitutions=0, skipped_words=0, repeated_words=0,
                  skipped_phrases=0, repeated_phrases=0)
    k = len(a) - len(b)
    runs = []
    for layer in reversed(trace[1:]):
        entry = layer[k]
        i, op = divmod(entry, 4)
        j = i - k
        di, dj = divmod(op, 2)
        k -= di - dj
        result[('', 'insertions', 'deletions', 'substitutions')[op]] += 1
        if op == 3:
            continue
        end = i if di else j
        if runs and runs[-1][:2] == (op, end):
            end = runs.pop()[2]
        runs.append((op, (i if di else j) - 1, end))

    for op, start, end in runs:
        n = end - start
        kind = 'skipped'
        if op == 1:
            # An insertion must actually echo adjacent speech. Allow multiple
            # copies of a shorter unit (e.g. go go go).
            if not any(n % size == 0 and (
                    (start >= size and b[start-size:end-size] == b[start:end]) or
                    b[start+size:end+size] == b[start:end])
                    for size in range(1, n + 1)):
                continue
            kind = 'repeated'
        result[kind + '_words'] += n
        result[kind + '_phrases'] += int(n >= 2)
    return result


def run(cmd, text, timeout, asr=False):
    # File-backed streams avoid pipe deadlock while wait4 collects per-child RSS.
    with tempfile.TemporaryFile() as stdin, tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        stdin.write(text.encode())
        stdin.seek(0)
        with subprocess.Popen(cmd, stdin=stdin, stdout=out if asr else subprocess.DEVNULL,
                              stderr=err, start_new_session=True) as child:
            deadline = time.monotonic() + timeout
            while True:
                pid, status, usage = os.wait4(child.pid, os.WNOHANG)
                if pid:
                    child.returncode = os.waitstatus_to_exitcode(status)
                    break
                if time.monotonic() >= deadline:
                    os.killpg(child.pid, 9)
                    raise ValueError(f'{cmd[0]} timed out')
                time.sleep(.02)
        err.seek(max(0, err.tell() - 65536))
        log = err.read().decode(errors='replace')
        if child.returncode:
            raise ValueError(f'{cmd[0]} exited {child.returncode}: {log[-500:]}')
        if asr:
            if out.tell() > 2**22:
                raise ValueError('transcript exceeds 4 MiB')
            out.seek(0)
            return out.read().decode()
        for line in reversed(log.splitlines()):
            if line.startswith('VOXLY_METRICS '):
                data = json.loads(line.partition(' ')[2])
                metrics = dict(peak_rss_mib=usage.ru_maxrss / (2**20 if sys.platform == 'darwin' else 1024))
                for key in ('first_audio_ms', 'synthesis_ms'):
                    value = data[key]
                    if type(value) not in (float, int) or not math.isfinite(value) or value < 0:
                        raise ValueError(f'invalid {key}')
                    metrics[key] = value
                return metrics
        raise ValueError('missing VOXLY_METRICS')


ASR_LIMITS = ('max_wer', 'max_skipped_words', 'max_repeated_words',
              'max_skipped_phrases', 'max_repeated_phrases')
LIMITS = ASR_LIMITS + ('max_first_audio_ms', 'max_rtf', 'max_peak_rss_mib', 'min_rms',
          'max_clipping', 'max_silence', 'min_duration_s', 'max_duration_s')


def benchmark(args, directory, report):
    count = failed = measured = 0
    sums, maxima = {}, {}
    with args.cases.open(encoding='utf8') as cases:
        for line in cases:
            if not line.strip():
                continue
            count += 1
            row = {'case': count, 'failures': []}
            try:
                case = json.loads(line)
                row.update(id=case['id'], category=case['category'])
                wav = directory / f'{count:05}.wav'
                cmd = [args.voxly, 'say', '--metrics', '-o', wav]
                if args.model:
                    cmd.extend(['--model', args.model])
                if args.voice:
                    cmd.extend(['--voice', args.voice])
                metrics = run(cmd, case['text'], args.timeout)
                metrics.update(audio_metrics(wav))
                metrics['rtf'] = metrics['synthesis_ms'] / (1000 * metrics['duration_s'])
                row.update(metrics)
                if args.asr:
                    transcript = run([args.asr, wav], '', args.timeout, asr=True)
                    if not words(transcript):
                        raise ValueError('ASR returned no words, check the adapter and audio')
                    metrics.update(word_errors(case.get('reference', case['text']), transcript))
                    row.update(metrics)
                for name in LIMITS:
                    limit = getattr(args, name)
                    bound, key = name.split('_', 1)
                    if limit is not None and (metrics[key] > limit if bound == 'max' else metrics[key] < limit):
                        row['failures'].append(name)
                measured += 1
                for key, value in metrics.items():
                    sums[key] = sums.get(key, 0) + value
                    maxima[key] = max(maxima.get(key, 0), value)
            except (OSError, ValueError, TypeError, KeyError, AttributeError, OverflowError, EOFError, wave.Error) as exc:
                row['failures'].append(f'{type(exc).__name__}: {exc}')
            failed += bool(row['failures'])
            result = json.dumps(row)
            print(result, flush=True)
            if report:
                print(result, file=report, flush=True)
            if count == args.limit:
                break
    summary = dict(cases=count, failed=failed, measured=measured, maximum=maxima,
                   mean={k: v / measured for k, v in sums.items()})
    if 'reference_words' in sums:
        summary['corpus_wer'] = sum(sums[k] for k in ('insertions', 'deletions', 'substitutions')) / sums['reference_words']
    print(json.dumps(summary), file=sys.stderr)
    if report:
        (directory / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
    return int(bool(failed) or not count)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('voxly')
    p.add_argument('--cases', type=Path, required=True)
    p.add_argument('--limit', type=int)
    p.add_argument('--timeout', type=float, default=3600, help='seconds per subprocess')
    p.add_argument('--output', type=Path)
    p.add_argument('--model')
    p.add_argument('--voice')
    p.add_argument('--asr', help='local executable taking a WAV path and printing UTF-8 text')
    for key in LIMITS:
        p.add_argument('--' + key.replace('_', '-'), type=float)
    args = p.parse_args()
    for key in ASR_LIMITS:
        if getattr(args, key) is not None and not args.asr:
            p.error('--' + key.replace('_', '-') + ' requires --asr')
    if args.timeout <= 0 or (args.limit is not None and args.limit <= 0):
        p.error('timeout and limit must be positive')
    for key in LIMITS + ('timeout',):
        value = getattr(args, key)
        if value is not None and not math.isfinite(value):
            p.error(f'nonfinite {key}')
    if args.output:
        args.output.mkdir(parents=True, exist_ok=True)
        with (args.output / 'results.jsonl').open('x') as report:
            return benchmark(args, args.output, report)
    with tempfile.TemporaryDirectory(dir=os.getenv('JCODE_SCRATCH_DIR')) as scratch:
        return benchmark(args, Path(scratch), None)


if __name__ == '__main__':
    sys.exit(main())
