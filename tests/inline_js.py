"""Compare a scripted invoice to its static control using the CLI and PDF readers."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium

FIXTURES = Path(__file__).parent / 'fixtures' / 'inline-js'


def render(binary, directory, name, javascript):
    source = FIXTURES / (name + '.html')
    output = directory / (name + '.pdf')
    command = [binary, 'render', str(source), '-o', str(output), '--strict', '--deterministic']
    if javascript:
        command.append('--javascript')
    start = time.perf_counter()
    subprocess.run(command, check=True)
    elapsed = time.perf_counter() - start
    subprocess.run([binary, 'validate', str(output), '--iso32000'], check=True)
    print(name, 'seconds', round(elapsed, 4), 'source sha256', hashlib.sha256(source.read_bytes()).hexdigest(), 'pdf sha256', hashlib.sha256(output.read_bytes()).hexdigest())
    pages = ET.fromstring(subprocess.check_output(['pdftotext', '-bbox', str(output), '-'])).findall('.//{*}page')
    result = []
    with pdfium.PdfDocument(output) as pdf:
        assert len(pdf) == len(pages) == 1
        for i, page in enumerate(pages):
            words = page.findall('.//{*}word')
            tokens = [word.text for word in words]
            assert pdf[i].get_textpage().get_text_bounded().split() == tokens
            assert tokens == ['Fatura', '1042', 'Cliente:', 'Oficina', 'Central', 'Serviços:', '120', 'reais', 'Imposto:', '12', 'reais', 'Total:', '132', 'reais', 'Pagamento', 'em', '30', 'dias.'], tokens
            boxes = [tuple(float(word.get(k)) for k in ('xMin', 'yMin', 'xMax', 'yMax')) for word in words]
            pixels = pdf[i].render(scale=1).to_pil().convert('RGB').tobytes()
            result.append((boxes, pixels))
    return result


if __name__ == '__main__':
    subprocess.run(['pdftotext', '-v'], check=True)
    with tempfile.TemporaryDirectory() as temp:
        control = render(sys.argv[1], Path(temp), 'control', False)
        scripted = render(sys.argv[1], Path(temp), 'invoice', True)
        for (boxes_a, pixels_a), (boxes_b, pixels_b) in zip(control, scripted, strict=True):
            for a, b in zip(boxes_a, boxes_b, strict=True):
                assert all(abs(x - y) < 0.01 for x, y in zip(a, b, strict=True)), (a, b)
            assert pixels_a == pixels_b, 'PDFium pixels differ'
        print('Invoice text, geometry and pixels match static control')

        if '--timing' in sys.argv:
            from statistics import median

            # Alternate order, including CLI startup and serialization in both arms.
            samples = {'control': [], 'invoice': []}
            for iteration in range(10):
                for name in (list(samples) if iteration % 2 == 0 else list(reversed(samples))):
                    args = [sys.argv[1], 'render', str(FIXTURES / (name + '.html')),
                            '-o', '-', '--strict', '--deterministic']
                    if name == 'invoice':
                        args.append('--javascript')
                    start = time.perf_counter()
                    data = subprocess.check_output(args, timeout=10)
                    samples[name].append(round(1000 * (time.perf_counter() - start), 2))
                    assert data == (Path(temp) / 'control.pdf').read_bytes()
            for name, times in samples.items():
                print(name, 'ms', times, 'median', median(times))
