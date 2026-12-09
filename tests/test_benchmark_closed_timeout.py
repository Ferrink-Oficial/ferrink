import shlex
import sys
import tempfile
import unittest
from pathlib import Path

from pdfbench.performance import trial


WORKER = '''
import json, sys, time
count = 0
for line in sys.stdin:
    json.loads(line)
    count += 1
    if count > int(sys.argv[1]):
        time.sleep(3)
    pdf = b'%PDF-1.7\\n%%EOF\\n'
    sys.stdout.buffer.write(str(len(pdf)).encode() + b'\\n' + pdf)
    sys.stdout.buffer.flush()
'''


class ClosedTimeoutTests(unittest.TestCase):
    def test_timeout_preserves_observed_jobs_in_warm_and_cold(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            script, html = base / 'worker.py', base / 'input.html'
            script.write_text(WORKER)
            html.write_text('<p>sample</p>')
            for temperature, fast_count in [('warm', 2), ('cold', 1)]:
                with self.subTest(temperature=temperature):
                    options = {'candidate': shlex.join([sys.executable, str(script), str(fast_count)]),
                               'chromium': None, 'warmup': 0, 'jobs': 3, 'seconds': 0,
                               'timeout': 1, 'sample_ms': 10, 'vcpus': 1, 'memory_gib': 1,
                               'cpu_rate': 0, 'memory_rate': 0, 'temperature': temperature,
                               'audit_directory': str(base)}
                    result = trial('candidate', [html], 1, options)
                    self.assertTrue(result['timed_out'])
                    self.assertIn('unobserved', result['batch_error'])
                    self.assertEqual(result['unobserved_workers'], 1)
                    self.assertEqual(result['attempts'], 1)
                    self.assertEqual(result['pdfs'], 1)
                    self.assertEqual(len(result['jobs']), 1)
                    self.assertTrue(Path(result['jobs'][0]['artifact']).exists())


if __name__ == '__main__':
    unittest.main()
