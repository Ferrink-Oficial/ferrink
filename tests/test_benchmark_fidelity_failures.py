import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from pdfbench.fidelity import Page, verify


class FidelityFailureTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.output = Path(self.tmp.name)
        self.fixtures = [SimpleNamespace(name=name, html=Path(name), min_pages=1, max_pages=1,
                                         required_text=[], ordered_ids=[], repeated_text=None,
                                         page_counter=False) for name in ('a', 'b', 'c')]
        self.options = {'reference': 'ref', 'chromium': None, 'candidate': None, 'timeout': 1,
                        'dpi': 72, 'pixel_delta': 24, 'strict': True,
                        'max_displacement_pt': 1, 'max_pixel_fraction': .02}

    def test_matrix_survives_render_reference_and_analysis_failures(self):
        def render(command, sources, timeout):
            engine = command[-1]
            for source, target in sources:
                if (engine, source) in (('ref', 'b'), ('candidate', 'c')):
                    if source == 'b':
                        raise subprocess.TimeoutExpired(command, timeout)
                    raise subprocess.CalledProcessError(1, command)
                Path(target).write_bytes(b'pdf')
        def analyze(path):
            if path.parent.name == 'candidate' and path.stem == 'b':
                raise ValueError('broken PDF')
            return [Page((1, 1), '', {})]
        with patch('pdfbench.fidelity.render_isolated', side_effect=render), \
             patch('pdfbench.fidelity.analyze', side_effect=analyze), \
             patch('pdfbench.fidelity.compare', return_value={'same_page_count': True,
                    'same_page_size_within_1pt': True, 'same_text_by_page': True,
                    'matched_word_positions_ratio': None, 'word_position_displacement_p95_pt': None,
                    'visual_changed_fraction_max': 0}):
            self.assertTrue(verify(self.fixtures, ['ref', 'candidate'], self.options, self.output))
        rows = {(r['engine'], r['fixture']): r for r in json.loads((self.output / 'fidelity.json').read_text())['results']}
        self.assertEqual(len(rows), 6)
        self.assertEqual(rows['candidate', 'a']['errors'], [])
        self.assertIn('timeout', rows['ref', 'b']['errors'][0].lower())
        self.assertTrue(any('reference' in e.lower() for e in rows['candidate', 'b']['errors']))
        self.assertTrue(any('analysis error' in e.lower() for e in rows['candidate', 'b']['errors']))
        self.assertIn('render error', rows['candidate', 'c']['errors'][0].lower())

    def test_strict_missing_metrics_and_blank_page(self):
        def render(command, sources, timeout):
            for _, target in sources:
                Path(target).write_bytes(b'pdf')
        diff = {'same_page_count': True, 'same_page_size_within_1pt': True, 'same_text_by_page': True,
                'matched_word_positions_ratio': .5, 'word_position_displacement_p95_pt': None,
                'visual_changed_fraction_max': None}
        with patch('pdfbench.fidelity.render_isolated', side_effect=render), \
             patch('pdfbench.fidelity.analyze', return_value=[Page((1, 1), 'word', {('word', 1): (0, 0)})]), \
             patch('pdfbench.fidelity.compare', return_value=diff):
            self.assertTrue(verify(self.fixtures[:1], ['ref', 'candidate'], self.options, self.output))
        row = json.loads((self.output / 'fidelity.json').read_text())['results'][1]
        self.assertEqual(len(row['errors']), 3)
        diff['matched_word_positions_ratio'] = None
        self.options['dpi'] = 0
        with patch('pdfbench.fidelity.render_isolated', side_effect=render), \
             patch('pdfbench.fidelity.analyze', return_value=[Page((1, 1), '', {})]), \
             patch('pdfbench.fidelity.compare', return_value=diff):
            self.assertFalse(verify(self.fixtures[:1], ['ref', 'candidate'], self.options, self.output))


if __name__ == '__main__':
    unittest.main()
