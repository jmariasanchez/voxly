import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import benchmark
import latency


class AlignmentTests(unittest.TestCase):
    def test_skips(self):
        r = benchmark.word_errors('one two three four five six', 'two five six')
        self.assertEqual((r['skipped_words'], r['skipped_phrases']), (3, 1))

    def test_echoes(self):
        r = benchmark.word_errors('go home now', 'Go go home now HOME NOW!')
        self.assertEqual((r['repeated_words'], r['repeated_phrases']), (3, 1))
        self.assertEqual(benchmark.word_errors('go', 'go go go')['repeated_words'], 2)

    def test_expected_repetition_and_unrelated_insertions(self):
        r = benchmark.word_errors('no no thanks', 'no no more thanks')
        self.assertEqual((r['insertions'], r['repeated_words']), (1, 0))

    def test_threshold_requires_asr(self):
        with patch('sys.argv', ['bench', 'voxly', '--cases', 'cases', '--max-skipped-words', '0']), \
                patch('sys.stderr'), self.assertRaises(SystemExit) as error:
            benchmark.main()
        self.assertEqual(error.exception.code, 2)


class LatencyTests(unittest.TestCase):
    def test_injected_drift_jitter_and_dropout(self):
        result = latency.demo()
        self.assertTrue(result['synthetic'])
        self.assertEqual(result['missing'], 1)
        self.assertIsNone(result['pulse_lags_ms'][4])
        self.assertEqual(result['pulse_lags_ms'][0], 121.25)
        self.assertAlmostEqual(result['drift_ppm'], 250)
        self.assertAlmostEqual(result['jitter_rms_ms'], 1)

    def test_late_capture(self):
        with tempfile.TemporaryDirectory(dir=os.getenv('JCODE_SCRATCH_DIR')) as root:
            path = Path(root) / 'reference.wav'
            latency.generate(path, 3)
            samples = latency.read_pcm(path)[800:]
            result = latency.measure(samples, 3, -150)
            self.assertEqual(result['pulse_lags_ms'], [50] * 3)

    def test_silence_fails(self):
        with self.assertRaisesRegex(ValueError, 'too few'):
            latency.measure(latency.array('h', [0]) * 48000, 3, 0)
