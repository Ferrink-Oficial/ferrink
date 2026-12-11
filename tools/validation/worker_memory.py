#!/usr/bin/env python3
"""Linux sustained RSS regression check for the native job worker.

The thresholds and workload below apply only to this bounded synthetic scenario.
"""
import argparse
import hashlib
import json
import os
import platform
import select
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WARMUP = 50
MEASURED = 3000
MAX_PEAK_KIB = 256 * 1024
MAX_GROWTH_KIB = 32 * 1024
TIMEOUT = 30


def evaluate(samples, peak_kib):
    """Compare post-job RSS in equal windows, and kernel-reported peak RSS."""
    if len(samples) != MEASURED or peak_kib is None or any(x is None for x in samples):
        return False
    window = MEASURED // 3
    return (peak_kib <= MAX_PEAK_KIB and
            max(samples[-window:]) <= max(samples[:window]) + MAX_GROWTH_KIB)


def memory(pid):
    values = {}
    for line in Path(f'/proc/{pid}/status').read_text().splitlines():
        if line.startswith(('VmRSS:', 'VmHWM:')):
            key, amount, unit = line.split()
            if unit != 'kB':
                raise RuntimeError('unexpected /proc memory unit')
            values[key[:-1]] = int(amount)
    if set(values) != {'VmRSS', 'VmHWM'}:
        raise RuntimeError('missing /proc memory fields')
    return values['VmRSS'], values['VmHWM']


def read_exact(fd, size, deadline):
    chunks = bytearray()
    while len(chunks) < size:
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([fd], [], [], max(0, remaining))[0]:
            raise TimeoutError('worker response timed out')
        chunk = os.read(fd, min(size - len(chunks), 65536))
        if not chunk:
            raise EOFError('worker closed stdout')
        chunks.extend(chunk)
    return bytes(chunks)


def response(fd):
    deadline = time.monotonic() + TIMEOUT
    line = bytearray()
    while not line.endswith(b'\n'):
        line.extend(read_exact(fd, 1, deadline))
        if len(line) > 65536:
            raise ValueError('response header exceeds protocol bound')
    header = json.loads(line)
    length = header['pdf_bytes']
    if not isinstance(length, int) or not 0 <= length <= 256 * 1024 * 1024:
        raise ValueError('invalid payload length')
    return header, read_exact(fd, length, deadline)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--worker', type=Path, default=ROOT / 'target/release/pdf-worker')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    worker = args.worker.resolve(strict=True)
    case_dir = ROOT / 'tests/corpus/real'
    valid = (case_dir / 'business-letter.html').resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix='ferrink-memory-') as tmp:
        unsupported = Path(tmp) / 'unsupported.html'
        unsupported.write_text('<style>p {display: flex}</style><p>unsupported</p>', encoding='utf-8')
        cases = [(valid, 'ok', None), (unsupported, 'error', 'unsupported_feature'),
                 (Path(tmp) / 'missing.html', 'error', 'io_error')]
        env = dict(os.environ, LANG='C.UTF-8', LC_ALL='C.UTF-8', TZ='UTC')
        proc = subprocess.Popen([str(worker), '--native', '--job-protocol',
                                 '--allow-asset-dir', str(case_dir)],
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, env=env, bufsize=0)
        samples, peak, reference, failures, attempts = [], 0, None, [], 0
        start = time.monotonic()
        try:
            for index in range(WARMUP + MEASURED):
                attempts += 1
                path, status, error = cases[index % len(cases)]
                frame = json.dumps({'id': str(index), 'path': str(path)}, ensure_ascii=True).encode() + b'\n'
                proc.stdin.write(frame)
                h, pdf = response(proc.stdout.fileno())
                if h.get('protocol') != 'ferrink-job-v1' or h.get('id') != str(index) or h.get('status') != status:
                    raise RuntimeError(f'unexpected response for job {index}: {h}')
                if error:
                    if pdf or h.get('error', {}).get('code') != error:
                        raise RuntimeError(f'unexpected error for job {index}: {h}')
                else:
                    if not pdf.startswith(b'%PDF-') or not pdf.rstrip().endswith(b'%%EOF'):
                        raise RuntimeError(f'invalid PDF framing for job {index}')
                    digest = hashlib.sha256(pdf).hexdigest()
                    if reference is None:
                        reference = digest
                    if digest != reference:
                        raise RuntimeError(f'PDF output changed for job {index}')
                rss, hwm = memory(proc.pid)
                peak = max(peak, hwm)
                if index >= WARMUP:
                    samples.append(rss)
            proc.stdin.close()
            if proc.wait(timeout=TIMEOUT) != 0:
                raise RuntimeError('worker did not exit successfully')
        except (OSError, ValueError, KeyError, RuntimeError, TimeoutError, EOFError,
                subprocess.TimeoutExpired) as exc:
            failures.append(f'{type(exc).__name__}: {exc}')
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        report = {'schema': 1, 'warmup_jobs': WARMUP, 'measured_jobs': MEASURED,
                  'workload': 'repeating business letter with authorized assets, unsupported CSS, missing file',
                  'worker_sha256': hashlib.sha256(worker.read_bytes()).hexdigest(),
                  'fixture_sha256': hashlib.sha256(valid.read_bytes()).hexdigest(),
                  'asset_sha256': {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
                                   for p in [case_dir / 'assets/shared.css', case_dir / 'assets/logo-alpha.png',
                                             ROOT / 'assets/fonts/MANIFEST.json']},
                  'kernel': platform.release(), 'platform': platform.platform(),
                  'python': platform.python_version(), 'locale': 'C.UTF-8', 'timezone': 'UTC',
                  'duration_seconds': round(time.monotonic() - start, 3), 'pdf_sha256': reference,
                  'attempts': attempts, 'failures': failures,
                  'peak_rss_kib': peak, 'post_job_rss_kib': samples,
                  'max_peak_kib': MAX_PEAK_KIB, 'max_growth_kib': MAX_GROWTH_KIB,
                  'passed': not failures and attempts == WARMUP + MEASURED and evaluate(samples, peak)}
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')
        print(json.dumps({k: v for k, v in report.items() if k != 'post_job_rss_kib'}, indent=2))
        if not report['passed']:
            raise SystemExit('sustained worker memory gate failed')


if __name__ == '__main__':
    main()
