import io
import json
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import corpus


class CorpusTests(unittest.TestCase):
    def test_offline_cli(self):
        output = io.StringIO()
        with patch('sys.argv', ['corpus.py']), redirect_stdout(output), \
                patch.object(corpus, 'urlopen', side_effect=AssertionError):
            corpus.main()
        rows = list(map(json.loads, output.getvalue().splitlines()))
        self.assertEqual(rows, list(corpus.offline()))
        for key in ('id', 'text'):
            self.assertEqual(len(rows), len({r[key] for r in rows}))
        short = [r for r in rows if '\n' not in r['text']]
        self.assertGreaterEqual(len(short), 500)
        self.assertTrue({'numbers', 'names', 'dates', 'code', 'urls', 'punctuation',
                         'repetition'} <= {r['category'] for r in short})
        self.assertEqual({r['category'] for r in rows if '\n\n' in r['text']},
                         {'news', 'article', 'technical', 'finance', 'book', 'dialogue'})

    def test_stress(self):
        *normal, last = corpus.offline(stress=True)
        self.assertEqual(normal, list(corpus.offline()))
        self.assertEqual(last['category'], 'stress')
        self.assertTrue(8500 <= len(last['text'].split()) <= 9500)
        self.assertLessEqual(len(last['text'].encode()), 2 * 1024 * 1024)

    @staticmethod
    def page(revision=corpus.REVISION, count=100):
        row = {'row': {'id': 'a', 'category': 'names', 'text': 'Changed.'}}
        response = io.StringIO(json.dumps({'rows': [row] * count, 'num_rows_total': 500}))
        response.headers = {'x-revision': revision}
        return response

    def test_fail_closed(self):
        for reason, pages in [('revision', [self.page('other')]),
                              ('row count', [self.page(count=99)]),
                              ('checksum', [self.page() for _ in range(5)])]:
            with self.subTest(reason=reason), patch.object(corpus, 'urlopen', side_effect=pages):
                with self.assertRaisesRegex(ValueError, reason):
                    corpus.gradium()


if __name__ == '__main__':
    unittest.main()
