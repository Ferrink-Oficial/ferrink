"""Compare following text and replaced element positions with WeasyPrint 70."""
import base64
import subprocess
import sys
import tempfile
from pathlib import Path

import pypdfium2 as pdfium
from weasyprint import HTML, __version__
from PIL import Image
from io import BytesIO

image = BytesIO()
Image.new('RGB', (100, 50), 'black').save(image, format='PNG')
data = base64.b64encode(image.getvalue()).decode()

def after_y(path):
    with pdfium.PdfDocument(path) as pdf:
        page = pdf[0]
        text = page.get_textpage()
        index = text.get_text_bounded().find('After')
        assert index >= 0
        return 200 - text.get_charbox(index)[3]

with tempfile.TemporaryDirectory() as td:
    for kind in ('svg', 'img'):
        for align in ('baseline', 'top', 'bottom'):
            element = (f'<svg width="100" height="50" style="vertical-align:{align}"><rect width="100" height="50"/></svg>' if kind == 'svg' else f'<img width="100" height="50" style="vertical-align:{align}" src="data:image/png;base64,{data}">')
            html = f'<style>@page{{size:200pt 200pt;margin:0}}body{{font:10pt/1.35 "DejaVu Sans";margin:0}}p{{margin:0}}</style><div>{element}</div><p>After</p>'
            native, ref = Path(td)/'n.pdf', Path(td)/'r.pdf'
            subprocess.run([sys.argv[1], 'render', '-', '-o', str(native), '--strict', '--deterministic'], input=html.encode(), check=True)
            HTML(string=html).write_pdf(ref)
            a, b = after_y(native), after_y(ref)
            print(kind, align, round(a,3), round(b,3), round(a-b,3))
            assert abs(a-b) < 0.6
print('WeasyPrint', __version__)

# Text and a tall graphic on the same line exercise line height and painted placement.
with tempfile.TemporaryDirectory() as td:
    for align in ('top', 'bottom'):
        svg = f'<svg width="100" height="50" style="vertical-align:{align}"><rect width="100" height="50" fill="black"/></svg>'
        html = f'<style>@page{{size:200pt 200pt;margin:20pt}}body{{font:10pt/1.35 "DejaVu Sans";margin:0}}p{{margin:0}}</style><div>Text {svg}</div><p>After</p>'
        native, reference = Path(td)/'native.pdf', Path(td)/'reference.pdf'
        subprocess.run([sys.argv[1], 'render', '-', '-o', str(native), '--strict', '--deterministic'], input=html.encode(), check=True)
        HTML(string=html).write_pdf(reference)
        def bounds(path):
            with pdfium.PdfDocument(path) as pdf:
                page = pdf[0]
                im = page.render(scale=1).to_pil().convert('RGB')
                rows = [y for y in range(100) if all(max(im.getpixel((x, y))) < 40 for x in range(50, 100))]
                assert rows
                return min(rows), max(rows)
        assert bounds(native) == bounds(reference), (align, bounds(native), bounds(reference))
        assert abs(after_y(native) - after_y(reference)) < 0.1
        print('mixed', align, bounds(native), round(after_y(native) - after_y(reference), 3))
