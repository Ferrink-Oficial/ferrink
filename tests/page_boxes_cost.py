"""Shared-host diagnostic: python tests/page_boxes_cost.py BASELINE CANDIDATE."""
import hashlib
import statistics
import subprocess
import sys
import time

data = ('<style>@page {margin:30pt;@top-center{content:counter(page)}} div {break-before:page}</style>'
        + ''.join(f'<div>Chapter {i}</div>' for i in range(40))).encode()
times = [[], []]
reference = None
for iteration in range(11):
    for k in [iteration % 2, 1 - iteration % 2]:
        start = time.perf_counter()
        pdf = subprocess.check_output(
            [sys.argv[k+1], 'render', '-', '-o', '-', '--strict', '--deterministic'],
            input=data, timeout=30)
        elapsed = (time.perf_counter() - start) * 1000
        if reference is None:
            reference = pdf
        assert pdf == reference
        text = subprocess.check_output(['pdftotext', '-', '-'], input=pdf)
        assert text.count(b'Chapter') == 40
        assert text.count(b'\f') == 40
        if iteration:  # one warm-up per binary
            times[k].append(elapsed)
print(hashlib.sha256(reference).hexdigest(), len(reference))
for binary, samples in zip(sys.argv[1:], times, strict=True):
    print(binary, 'median ms', statistics.median(samples), 'samples', samples)
