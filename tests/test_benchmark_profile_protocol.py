import json
from pathlib import Path
import shlex
import sys
import tempfile
import unittest

from pdfbench.engines import decode_profile_header, renderer
from pdfbench.performance import open_trial, trial


STAGES = dict.fromkeys(('parsing', 'normalization', 'styles', 'layout', 'fragmentation',
                        'drawing', 'serialization'), 10)
PDF = b'%PDF-1.7\n%%EOF\n'
PROFILE = {'protocol': 'pdfbench-profile-v1', 'pdf_bytes': len(PDF), 'stages_ns': STAGES,
           'text_ns': 2, 'width_requests': 3, 'width_cache_hits': 1, 'width_shapes': 2}


def frame(value):
    return json.dumps(value).encode() + b'\n'


class ProfileProtocolTests(unittest.TestCase):
    def test_valid_and_invalid_headers(self):
        self.assertEqual(decode_profile_header(frame(PROFILE)), PROFILE)
        invalid = [b'', b'{}', b'{' + b'x' * 16384 + b'\n', b'not-json\n',
                   b'{"protocol":1,"protocol":2}\n', frame({**PROFILE, 'protocol': 'unknown'}),
                   frame({**PROFILE, 'pdf_bytes': True}), frame({**PROFILE, 'text_ns': -1}),
                   frame({**PROFILE, 'width_shapes': 1.2}), frame({**PROFILE, 'stages_ns': {}}),
                   frame({**PROFILE, 'extra': 1})]
        for header in invalid:
            with self.subTest(header=header[:80]), self.assertRaises(ValueError):
                decode_profile_header(header)

    def test_profile_stream_multiple_responses_and_short_payload(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script = root / 'worker.py'
            script.write_text('import sys\nfor line in sys.stdin.buffer:\n sys.stdout.buffer.write('
                              + repr(frame(PROFILE) + PDF) + '); sys.stdout.buffer.flush()\n')
            command = shlex.join([sys.executable, str(script)])
            with renderer('candidate', command, profile=True) as render:
                for _ in range(2):
                    pdf, profile = render(root / 'x.html', '')
                    self.assertEqual(pdf, PDF)
                    self.assertEqual(profile, PROFILE)
            script.write_text('import sys\nsys.stdin.buffer.readline()\nsys.stdout.buffer.write('
                              + repr(frame(PROFILE) + PDF[:2]) + '); sys.stdout.buffer.flush()\n')
            with renderer('candidate', command, profile=True) as render:
                with self.assertRaisesRegex(ValueError, 'incomplete PDF'):
                    render(root / 'x.html', '')

    def test_measured_profiles_do_not_leak_across_failed_jobs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script = root / "worker.py"
            script.write_text(
                "import json, sys\nfor line in sys.stdin.buffer:\n"
                " if json.loads(line)['path'].endswith('bad.html'): sys.exit(1)\n"
                f" sys.stdout.buffer.write({(frame(PROFILE) + PDF)!r}); sys.stdout.buffer.flush()\n"
            )
            paths = [root / name for name in ("good.html", "bad.html")]
            for path in paths:
                path.write_text("<p>Benchmark</p>", encoding="utf-8")
            options = {
                "candidate": shlex.join([sys.executable, str(script)]), "chromium": None,
                "native_stage_timings": True, "temperature": "cold", "warmup": 0, "jobs": 3,
                "seconds": 0, "arrival_rate": 10, "arrival_pattern": "burst", "seed": 1,
                "timeout": 5, "sample_ms": 50, "vcpus": 1, "memory_gib": 1,
                "cpu_rate": 0, "memory_rate": 0,
            }
            for execute in (trial, open_trial):
                with self.subTest(execute=execute.__name__):
                    result = execute("candidate", paths, 1, options)
                    self.assertEqual([job["native_profile"] for job in result["jobs"]], [PROFILE, None, PROFILE])
                    self.assertEqual([job["renderer_restarts"] for job in result["jobs"]], [0, 0, 1])
                    self.assertEqual(result["render_failures"], 1)

    def test_unprofiled_contract(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script = root / 'worker.py'
            script.write_text('import sys\nsys.stdin.buffer.readline()\nsys.stdout.buffer.write('
                              + repr(str(len(PDF)).encode() + b'\n' + PDF) + '); sys.stdout.buffer.flush()\n')
            with renderer('candidate', shlex.join([sys.executable, str(script)])) as render:
                self.assertEqual(render(root / 'x.html', ''), PDF)
        with self.assertRaises(ValueError):
            with renderer('weasyprint', profile=True):
                pass


if __name__ == '__main__':
    unittest.main()
