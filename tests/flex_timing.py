"""Local CLI timing including process startup, with identical text in each layout."""
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
import time

layouts = {
    'row': 'display:flex;flex-direction:row;flex-wrap:wrap',
    'grid': 'display:grid;grid-template-columns:1fr 1fr',
    'column': 'display:flex;flex-direction:column',
}
items = ''.join(f'<div>Item{i}</div>' for i in range(100))
times = {name: [] for name in layouts}
with tempfile.TemporaryDirectory() as td:
    for run in range(6):
        for name, css in layouts.items():
            width = 'width:125pt' if name == 'row' else ''
            html = (f'<style>@page{{size:300pt 400pt;margin:20pt}}body{{margin:0}}'
                    f'section{{{css};gap:10pt}}div{{line-height:16pt;{width}}}</style>'
                    f'<section>{items}</section>')
            path = Path(td) / (name + '.pdf')
            start = time.perf_counter()
            subprocess.run([sys.argv[1], 'render', '-', '--strict', '--deterministic', '-o', path],
                           input=html.encode(), check=True)
            if run:
                times[name].append((time.perf_counter() - start) * 1000)
    for name, samples in times.items():
        print(name, len(samples), round(median(samples), 2), 'ms median')
    assert (Path(td) / 'row.pdf').read_bytes() == (Path(td) / 'grid.pdf').read_bytes()
