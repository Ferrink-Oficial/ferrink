"""Compare a trusted script rendered by the classic worker with a static control."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / 'tests/fixtures/dynamic/scripted-summary.html'


def render(worker, html, trusted, output):
    command = [worker, '--native']
    if trusted:
        command += ['--trusted-javascript', str(html.resolve())]
    raw = subprocess.check_output(command, input=(json.dumps({'path': str(html.resolve())}) + '\n').encode())
    length, pdf = raw.split(b'\n', 1)
    assert int(length) == len(pdf), 'worker length header mismatch'
    output.write_bytes(pdf)
    print(output.name, 'sha256', hashlib.sha256(pdf).hexdigest())
    pages = ET.fromstring(subprocess.check_output(['pdftotext', '-bbox', str(output), '-'])).findall('.//{*}page')
    result = []
    with pdfium.PdfDocument(output) as document:
        assert len(document) == len(pages) == 1
        for i, page in enumerate(pages):
            words = page.findall('.//{*}word')
            tokens = [w.text for w in words]
            assert document[i].get_textpage().get_text_bounded().split() == tokens
            assert tokens == ['Script-generated', 'summary', 'SCRIPTED', '42'], tokens
            boxes = [tuple(float(w.get(k)) for k in ('xMin', 'yMin', 'xMax', 'yMax')) for w in words]
            pixels = document[i].render(scale=1).to_pil().convert('RGB').tobytes()
            result.append((boxes, pixels))
    return result


if __name__ == '__main__':
    worker = str(Path(sys.argv[1]).resolve())
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        original = FIXTURE.read_text()
        control = re.sub(r'<script>.*?</script>', '', original, flags=re.S).replace('<p id="computed"></p>', '<p id="computed">SCRIPTED 42</p>')
        assert control != original and 'SCRIPTED 42' in control and '<script>' not in control
        control_path = directory / 'control.html'
        control_path.write_text(control)
        expected = render(worker, control_path, False, directory / 'control.pdf')
        actual = render(worker, FIXTURE, True, directory / 'dynamic.pdf')
        for (boxes_a, pixels_a), (boxes_b, pixels_b) in zip(expected, actual, strict=True):
            for a, b in zip(boxes_a, boxes_b, strict=True):
                assert all(abs(x-y) < .01 for x, y in zip(a, b, strict=True)), (a, b)
            assert pixels_a == pixels_b, 'raster differs'
        print('Worker output matches static text, geometry and pixels')
