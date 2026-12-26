from contextlib import redirect_stderr, redirect_stdout
import io
import json
import os
from pathlib import Path
import runpy
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch
import wave

import benchmark


class BenchmarkTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(dir=os.getenv('JCODE_SCRATCH_DIR'))
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)

    def test_pcm(self):
        path = self.root / 'tone.wav'
        with wave.open(str(path), 'wb') as wav:
            wav.setparams((1, 2, 8000, 0, 'NONE', ''))
            wav.writeframes(struct.pack('<hhhh', 0, 16384, 32767, -32767) * 20000)
        metrics = benchmark.audio_metrics(path)
        self.assertEqual(metrics['duration_s'], 10)
        self.assertEqual(metrics['silence'], .25)
        self.assertEqual(metrics['clipping'], .5)
        self.assertAlmostEqual(metrics['rms'], .75, places=4)

    def test_words(self):
        self.assertEqual(benchmark.word_errors('Don’t, STRAẞE!', "don't strasse")['wer'], 0)
        result = benchmark.word_errors('a b c d e', 'a c d e f')
        self.assertEqual(result['insertions'], 1)
        self.assertEqual(result['deletions'], 1)
        self.assertEqual(result['wer'], .4)
        self.assertEqual(benchmark.word_errors('a b', '')['deletions'], 2)
        self.assertEqual(benchmark.word_errors('word ' * 12000, 'word ' * 11999)['deletions'], 1)

    def executable(self, name, source):
        path = self.root / name
        path.write_text('#!/bin/sh\nset -eu\nfixtures=${0%/*}\n' + source)
        path.chmod(0o700)
        return path

    def run_cli(self, expected_exit, *args):
        stdout, stderr = io.StringIO(), io.StringIO()
        argv = [benchmark.__file__, *map(str, args)]
        with patch.object(sys, 'argv', argv), redirect_stdout(stdout), redirect_stderr(stderr), \
                self.assertRaises(SystemExit) as exit_status:
            runpy.run_path(benchmark.__file__, run_name='__main__')
        self.assertEqual(exit_status.exception.code, expected_exit, stdout.getvalue() + stderr.getvalue())
        return stdout.getvalue(), stderr.getvalue()

    def test_runner(self):
        # Keep the subprocess boundary, but build the WAV only once in this process.
        (self.root / 'input').write_text('42')
        with wave.open(str(self.root / 'speech.wav'), 'wb') as wav:
            wav.setparams((1, 2, 8000, 0, 'NONE', ''))
            wav.writeframes(bytes(16000))
        voxly = self.executable('voxly', '''
[ "$#" -eq 8 ]
[ "$1" = say ]
[ "$2" = --metrics ]
[ "$3" = -o ]
[ "$5" = --model ]
[ "$6" = m ]
[ "$7" = --voice ]
[ "$8" = v ]
cmp "$fixtures/input" -
cp "$fixtures/speech.wav" "$4"
echo 'VOXLY_METRICS {"first_audio_ms":12.5,"synthesis_ms":500}' >&2
''')
        asr = self.executable('asr', '''
cmp "$fixtures/speech.wav" "$1"
echo 'Forty three!'
''')
        cases = self.root / 'cases'
        cases.write_text('{"id":"a","category":"number","text":"42","reference":"forty two"}\n' * 2)
        args = [voxly, '--cases', cases, '--limit', '1', '--model', 'm', '--voice', 'v', '--max-rtf', '.5']
        stdout, _ = self.run_cli(0, *args)
        row = json.loads(stdout)
        self.assertNotIn('wer', row)
        self.assertGreater(row['peak_rss_mib'], 0)
        self.assertEqual(row['rtf'], .5)
        self.assertEqual(row['first_audio_ms'], 12.5)
        out = self.root / 'out'
        stdout, stderr = self.run_cli(1, *args, '--asr', asr, '--max-wer', '.2', '--output', out)
        self.assertEqual(json.loads(stdout)['failures'], ['max_wer'])
        self.assertEqual(json.loads(stderr)['corpus_wer'], .5)
        self.assertEqual((out / 'results.jsonl').read_text(), stdout)
        self.assertEqual(json.loads((out / 'summary.json').read_text())['failed'], 1)

    def test_missing_metrics_and_timeout(self):
        with self.assertRaisesRegex(ValueError, 'missing VOXLY_METRICS'):
            benchmark.run(['true'], '', 5)
        with self.assertRaisesRegex(ValueError, 'timed out'):
            benchmark.run(['sleep', '5'], '', .05)


if __name__ == '__main__':
    unittest.main()
