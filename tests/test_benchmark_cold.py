import shlex
import sys
import tempfile
import unittest
from pathlib import Path

from pdfbench.performance import open_trial, trial


WORKER = '''
import json, sys, time
with open(sys.argv[1], 'a') as log:
    for line in sys.stdin:
        json.loads(line)
        log.write('render\\n')
        log.flush()
        time.sleep(.03)
        pdf = b'%PDF-1.7\\n%%EOF\\n'
        sys.stdout.buffer.write(str(len(pdf)).encode() + b'\\n' + pdf)
        sys.stdout.buffer.flush()
'''


class ColdBenchmarkTests(unittest.TestCase):
    def test_cold_first_render_is_measured_in_both_load_modes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script, log, html = root / 'worker.py', root / 'log', root / 'fixture.html'
            script.write_text(WORKER)
            html.write_text('<p>sample</p>')
            options = {'candidate': shlex.join([sys.executable, str(script), str(log)]),
                       'chromium': None, 'warmup': 2, 'jobs': 2, 'seconds': 0,
                       'arrival_rate': 100, 'arrival_pattern': 'burst', 'seed': 4,
                       'timeout': 10, 'sample_ms': 10, 'vcpus': 1, 'memory_gib': 1,
                       'cpu_rate': 0, 'memory_rate': 0, 'temperature': 'cold'}
            for run in (trial, open_trial):
                log.unlink(missing_ok=True)
                result = run('candidate', [html], 1, options)
                self.assertEqual(result['attempts'], 2)
                self.assertEqual(result['pdfs'], 2)
                self.assertEqual(len(log.read_text().splitlines()), 2)
                self.assertEqual(len(result['startup_ms_by_worker']), 1)
                self.assertIsNone(result['warm_pss_mib'])
                self.assertGreater(result['first_pdf_ms_median'], 0)
                self.assertGreaterEqual(result['elapsed_s'], result['first_pdf_ms_median'] / 1000)
                if run is open_trial:
                    self.assertGreater(result['jobs'][0]['queue_ms'], 0)

    def test_default_warm_still_prerenders(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script, log, html = root / 'worker.py', root / 'log', root / 'fixture.html'
            script.write_text(WORKER)
            html.write_text('<p>sample</p>')
            options = {'candidate': shlex.join([sys.executable, str(script), str(log)]),
                       'chromium': None, 'warmup': 1, 'jobs': 1, 'seconds': 0,
                       'timeout': 10, 'sample_ms': 10, 'vcpus': 1, 'memory_gib': 1,
                       'cpu_rate': 0, 'memory_rate': 0}
            result = trial('candidate', [html], 1, options)
            self.assertEqual(result['attempts'], 1)
            self.assertEqual(len(log.read_text().splitlines()), 3)
            self.assertIsNotNone(result['warm_pss_mib'])


if __name__ == '__main__':
    unittest.main()
