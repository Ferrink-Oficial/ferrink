"""Compare qualified page-margin boxes with unqualified per-page controls via CLI."""
from pathlib import Path
import hashlib
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader

SLOTS = ('top-left', 'top-center', 'top-right', 'bottom-left', 'bottom-center', 'bottom-right')
BASE = ['Base', 'Old', 'Base', 'Base', 'Base', 'Base']
# First overrides the right page; later rules override earlier ones within a selector.
EXPECTED = [ ['First', 'One', 'Right', None, '1 / 4', 'Base'],
             ['Left', 'Four', 'Base', None, '2 / 4', 'Base'],
             ['Right', 'Three', 'Right', None, '3 / 4', 'Base'],
             ['Left', 'Four', 'Base', None, '4 / 4', 'Base'] ]


def box(slot, content):
    value = 'none' if content is None else '"' + content + '"'
    return f'@{slot} {{ font-size:9pt; content:{value} }}'


def source(index=None):
    base = ''.join(box(slot, text) for slot, text in zip(SLOTS, BASE, strict=True))
    if index is None:
        rules = '''@page :left { margin-left:30pt; margin-right:10pt }
        @page :right { margin-left:10pt; margin-right:30pt }
        @page :left { @top-left {content:"Left"} @bottom-left {content:none} }
        @page :right { @top-left {content:"Right"} @top-right {content:"Right"} @bottom-left {content:normal} }
        @page :first { @top-left {content:"First"} }
        @page :first { @top-center {content:"One"} }
        @page :left { @top-center {content:"Two"} }
        @page :right { @top-center {content:"Three"} }
        @page :left { @top-center {content:"Four"} }
        @page :left { @bottom-center {content:counter(page) " / " counter(pages)} }
        @page :right { @bottom-center {content:counter(page) " / " counter(pages)} }'''
        body = ''.join(f'<div class="sheet"><a href="https://example.com/{i}">Item{i}</a></div>' for i in range(1, 5))
        margins = 'margin:20pt'
    else:
        values = EXPECTED[index].copy()
        base = ''.join(box(slot, text) for slot, text in zip(SLOTS, values, strict=True))
        margins = 'margin:20pt; margin-left:10pt; margin-right:30pt' if index % 2 == 0 else 'margin:20pt; margin-left:30pt; margin-right:10pt'
        rules = ''
        body = f'<div class="sheet"><a href="https://example.com/{index+1}">Item{index+1}</a></div>'
    return f'''<!doctype html><style>@page {{size:300pt 200pt; {margins}; {base} }}
    {rules} body {{margin:0; direction:ltr}} .sheet {{break-before:page}} .sheet:first-child {{break-before:auto}}</style>{body}'''.encode()


def render(binary, directory, index):
    data = source(index)
    path = directory / ('book.pdf' if index is None else f'control{index}.pdf')
    subprocess.run([binary, 'render', '-', '-o', str(path), '--strict', '--deterministic'], input=data, check=True)
    subprocess.run([binary, 'validate', str(path), '--iso32000'], check=True)
    print(path.name, hashlib.sha256(data).hexdigest(), hashlib.sha256(path.read_bytes()).hexdigest())
    pages = ET.fromstring(subprocess.check_output(['pdftotext', '-bbox', str(path), '-'])).findall('.//{*}page')
    reader = PdfReader(path, strict=True)
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) == len(reader.pages) == (4 if index is None else 1)
        for i, page in enumerate(pages):
            words = page.findall('.//{*}word')
            tokens = [w.text for w in words]
            assert sorted(pdf[i].get_textpage().get_text_bounded().split()) == sorted(tokens), tokens
            number = i + 1 if index is None else index + 1
            assert f'Item{number}' in tokens and str(number) in tokens and '4' in tokens
            links = [r.get_object() for r in reader.pages[i].get('/Annots', []) if r.get_object().get('/Subtype') == '/Link']
            assert len(links) == 1 and links[0]['/A']['/URI'] == f'https://example.com/{number}'
            boxes = [(w.text, tuple(float(w.get(k)) for k in ('xMin', 'yMin', 'xMax', 'yMax'))) for w in words]
            rect = tuple(float(x) for x in links[0]['/Rect'])
            pixels = pdf[i].render(scale=1).to_pil().convert('RGB').tobytes()
            result.append((boxes, rect, pixels))
    return result


if __name__ == '__main__':
    subprocess.run(['pdftotext', '-v'], check=True)
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        book = render(sys.argv[1], directory, None)
        for i, actual in enumerate(book):
            expected = render(sys.argv[1], directory, i)[0]
            assert [x[0] for x in actual[0]] == [x[0] for x in expected[0]], (i, actual[0], expected[0])
            for (_, a), (_, b) in zip(actual[0], expected[0], strict=True):
                assert all(abs(x-y) < .01 for x, y in zip(a, b, strict=True)), (i, a, b)
            assert all(abs(x-y) < .01 for x, y in zip(actual[1], expected[1], strict=True))
            assert actual[2] == expected[2], f'page {i+1} pixels differ'
        print('Four pages match static controls: text, links, geometry and pixels')
