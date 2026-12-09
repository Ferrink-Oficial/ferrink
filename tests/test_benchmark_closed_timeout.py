import shlex
import sys
import tempfile
import unittest
from pathlib import Path

from pdfbench.performance import open_trial, trial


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

CRASH_WORKER = '''
import json, os, sys
count = 0
for line in sys.stdin:
    json.loads(line)
    count += 1
    if count > int(sys.argv[1]):
        os._exit(2)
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
                    self.assertEqual(result['unknown_outcomes'], 1)
                    self.assertEqual(result['attempts'], 2)
                    self.assertEqual(result['pdfs'], 1)
                    self.assertEqual(result['render_failures'], 1)
                    self.assertEqual(len(result['jobs']), 2)
                    completed = [job for job in result['jobs'] if job['status'] == 'completed']
                    unknown = [job for job in result['jobs'] if job['status'] == 'started_unknown']
                    self.assertEqual(len(completed), 1)
                    self.assertEqual(len(unknown), 1)
                    self.assertTrue(Path(completed[0]['artifact']).exists())
                    self.assertIsNone(unknown[0]['artifact'])
                    self.assertEqual(unknown[0]['error'], 'outcome unknown')

    def test_open_timeout_and_crash_track_unknown_and_queued_jobs(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            slow_script, crash_script, html = base / 'slow.py', base / 'crash.py', base / 'input.html'
            slow_script.write_text(WORKER)
            crash_script.write_text(CRASH_WORKER)
            html.write_text('<p>sample</p>')
            slow_options = {'candidate': shlex.join([sys.executable, str(slow_script), '1']),
                            'chromium': None, 'warmup': 0, 'jobs': 3, 'seconds': 0,
                            'timeout': 1, 'sample_ms': 10, 'vcpus': 1, 'memory_gib': 1,
                            'cpu_rate': 0, 'memory_rate': 0, 'temperature': 'cold',
                            'arrival_rate': 100.0, 'arrival_pattern': 'burst', 'seed': 7,
                            'audit_directory': str(base)}
            timed = open_trial('candidate', [html], 1, slow_options)
            self.assertTrue(timed['timed_out'])
            self.assertEqual(timed['pdfs'], 1)
            self.assertEqual(timed['unknown_outcomes'], 1)
            self.assertEqual(timed['queued_unobserved'], 1)
            self.assertEqual(timed['attempts'], 2)
            self.assertEqual(timed['render_failures'], 1)

            crash_options = dict(slow_options, candidate=shlex.join([sys.executable, str(crash_script), '1']),
                                 timeout=5)
            crashed = open_trial('candidate', [html], 1, crash_options)
            self.assertFalse(crashed['timed_out'])
            self.assertIsNone(crashed['batch_error'])
            self.assertEqual(crashed['pdfs'], 2)
            self.assertEqual(crashed['attempts'], 3)
            self.assertEqual(crashed['render_failures'], 1)
            self.assertEqual(crashed['observed_renderer_restarts'], 1)


if __name__ == '__main__':
    unittest.main()
