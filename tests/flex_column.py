"""Compare a paginated flex column with an equivalent block reference via CLI."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader


def render(binary, directory, flex):
    layout = 'display:flex;flex-direction:column;gap:10pt' if flex else ''
    reference = '' if flex else '.item + .item { margin-top:10pt } .item.page { margin-top:0 }'
    items = ''.join(f'<div class="item {"page" if i and i % 2 == 0 else ""}"><a href="https://example.com/{i}">Item{i}</a></div>' for i in range(8))
    source = f'''<!doctype html><style>@page {{ size:300pt 200pt; margin:20pt;
    @bottom-center {{ content:"Page " counter(page) " of " counter(pages) }} }}
    body {{ margin:0 }} .container {{{layout}}} .item {{margin:0; line-height:25pt}}
    .item.page {{break-before:page}} {reference}</style><div class="container">{items}</div>'''.encode()
    (directory / ('flex.html' if flex else 'control.html')).write_bytes(source)
    path = directory / ('flex.pdf' if flex else 'control.pdf')
    start = time.perf_counter()
    subprocess.run([binary, 'render', '-', '-o', path, '--strict', '--deterministic'], input=source, check=True)
    elapsed = time.perf_counter() - start
    subprocess.run([binary, 'validate', path, '--iso32000'], check=True)
    print(path.name, 'render seconds', round(elapsed, 4), 'source sha256', hashlib.sha256(source).hexdigest(), 'pdf sha256', hashlib.sha256(path.read_bytes()).hexdigest())
    pages = ET.fromstring(subprocess.check_output(['pdftotext', '-bbox', path, '-'])).findall('.//{*}page')
    reader = PdfReader(path)
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) == len(reader.pages) == 4
        for i, page in enumerate(pages):
            words = page.findall('.//{*}word')
            tokens = [w.text for w in words]
            assert tokens == [f'Item{2*i}', f'Item{2*i+1}', 'Page', str(i+1), 'of', '4'], tokens
            assert pdf[i].get_textpage().get_text_bounded().split() == tokens
            links = [r.get_object() for r in reader.pages[i].get('/Annots', []) if r.get_object().get('/Subtype') == '/Link']
            assert [x['/A']['/URI'] for x in links] == [f'https://example.com/{2*i}', f'https://example.com/{2*i+1}']
            boxes = [tuple(float(w.get(k)) for k in ('xMin', 'yMin', 'xMax', 'yMax')) for w in words]
            rects = [tuple(float(v) for v in x['/Rect']) for x in links]
            image = pdf[i].render(scale=1).to_pil().convert('RGB')
            result.append((boxes, rects, image.tobytes()))
    return result


if __name__ == '__main__':
    subprocess.run(['pdftotext', '-v'], check=True)
    with tempfile.TemporaryDirectory() as temp:
        control = render(sys.argv[1], Path(temp), False)
        flex = render(sys.argv[1], Path(temp), True)
        for i, (a, b) in enumerate(zip(control, flex, strict=True)):
            for group_a, group_b in zip(a[:2], b[:2], strict=True):
                for box_a, box_b in zip(group_a, group_b, strict=True):
                    assert all(abs(x-y) < 0.01 for x, y in zip(box_a, box_b, strict=True)), (i, box_a, box_b)
            assert a[2] == b[2], f'page {i+1} pixels differ'
        print('4 pages: text, counters, link geometry and pixels match')
        if '--timing' in sys.argv:
            from statistics import median

            # Alternate launch order. Include CLI startup and PDF serialization.
            samples = {'control': [], 'flex': []}
            for iteration in range(10):
                for name in (list(samples) if iteration % 2 == 0 else list(reversed(samples))):
                    source = (Path(temp) / (name + '.html')).read_bytes()
                    start = time.perf_counter()
                    subprocess.run([sys.argv[1], 'render', '-', '-o', '-', '--strict', '--deterministic'],
                                   input=source, stdout=subprocess.DEVNULL, check=True)
                    samples[name].append(round(1000 * (time.perf_counter() - start), 2))
            for name, values in samples.items():
                print(name, 'ms', values, 'median', median(values))

    if '--weasyprint' in sys.argv:
        from weasyprint import HTML, __version__

        print('WeasyPrint', __version__)
        source = """<style>@page {size:300pt 300pt;margin:20pt}
        body { margin:0; font-family:DejaVu Sans; font-size:10pt }
        section { display:flex; flex-direction:column; gap:10pt }
        div { margin:0; line-height:25pt }</style>
        <section><div>Alpha</div><div>Bravo</div><div>Charlie</div></section>"""
        native = subprocess.check_output([sys.argv[1], 'render', '-', '-o', '-', '--strict'],
                                         input=source.encode())
        for data in (native, HTML(string=source).write_pdf()):
            xml = subprocess.check_output(['pdftotext', '-bbox', '-', '-'], input=data)
            words = ET.fromstring(xml).findall('.//{*}word')
            assert [word.text for word in words] == ['Alpha', 'Bravo', 'Charlie']
            for i, word in enumerate(words):
                assert abs(float(word.get('xMin')) - 20) < 0.01
                assert abs(float(word.get('yMin')) - float(words[0].get('yMin')) - i*35) < 0.01
        print('Three labels and 35 pt vertical steps verified in both engines')
