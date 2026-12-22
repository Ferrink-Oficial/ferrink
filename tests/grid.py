"""Compare the CLI's two-column grid with Chromium print output.

Requires playwright with Chromium installed, pdftotext, pypdfium2 and pypdf.
"""
from pathlib import Path
import shutil
import hashlib
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from playwright.sync_api import sync_playwright
import pypdfium2 as pdfium
from pypdf import PdfReader

SOURCE = b'''<!doctype html><style>@page {size:300pt 200pt;margin:20pt} body {margin:0;font-size:12pt;line-height:16pt} .grid {display:grid;grid-template-columns:1fr 1fr;gap:10pt} .next {break-before:page}</style><div class="grid"><div><a href="https://example.com/a">Alpha</a></div><div>Bravo</div><div>Charlie</div><div>Delta</div></div><div class="grid next"><div><a href="https://example.com/e">Echo</a></div><div>Foxtrot</div><div>Golf</div><div>Hotel</div></div>'''


def inspect(path):
    xml = ET.fromstring(subprocess.check_output(['pdftotext', '-bbox', str(path), '-']))
    pages = xml.findall('.//{*}page')
    reader = PdfReader(path)
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) == len(reader.pages) == 2
        for i, page in enumerate(pages):
            words = page.findall('.//{*}word')
            tokens = [w.text for w in words]
            assert tokens == [['Alpha', 'Bravo', 'Charlie', 'Delta'], ['Echo', 'Foxtrot', 'Golf', 'Hotel']][i], tokens
            assert pdf[i].get_textpage().get_text_bounded().split() == tokens
            links = [r.get_object() for r in reader.pages[i].get('/Annots', []) if r.get_object().get('/Subtype') == '/Link']
            assert len(links) == 1 and links[0]['/A']['/URI'] == ['https://example.com/a', 'https://example.com/e'][i]
            image = pdf[i].render(scale=1).to_pil().convert('RGB')
            for x in (20, 155):
                for y in (20, 46):
                    assert image.crop((x, y, x+70, y+17)).getextrema() != ((255, 255),) * 3
            for j, word in enumerate(words):
                delta = float(word.get('yMin')) - float(words[0].get('yMin'))
                assert abs(delta - 26*(j//2)) < 0.6, (word.text, delta)
            result.append([(w.text, float(w.get('xMin'))) for w in words])
    return result


if __name__ == '__main__':
    binary = str(Path(sys.argv[1]).resolve())
    if sys.argv[2:] == ['--flex-row']:
        SOURCE = SOURCE.replace(b'display:grid;grid-template-columns:1fr 1fr',
                                b'display:flex;flex-direction:row;flex-wrap:wrap')
        SOURCE = SOURCE.replace(b'</style>', b'.grid div {width:125pt}</style>')
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        source = directory / 'grid.html'
        source.write_bytes(SOURCE)
        native = directory / 'native.pdf'
        reference = directory / 'chromium.pdf'
        subprocess.run([binary, 'render', str(source), '-o', str(native), '--strict', '--deterministic'], check=True)
        repeat = directory / 'repeat.pdf'
        subprocess.run([binary, 'render', str(source), '-o', str(repeat), '--strict', '--deterministic'], check=True)
        assert native.read_bytes() == repeat.read_bytes()
        subprocess.run([binary, 'validate', str(native), '--iso32000'], check=True)
        with sync_playwright() as p:
            browser = p.chromium.launch(executable_path=shutil.which("chromium"))
            page = browser.new_page()
            page.set_content(SOURCE.decode())
            page.pdf(path=str(reference), prefer_css_page_size=True, print_background=True)
            print('Chromium', browser.version)
            browser.close()
        print('source', hashlib.sha256(SOURCE).hexdigest(), 'native', hashlib.sha256(native.read_bytes()).hexdigest(), 'chromium', hashlib.sha256(reference.read_bytes()).hexdigest())
        a, b = inspect(native), inspect(reference)
        for index, (native_page, reference_page) in enumerate(zip(a, b, strict=True)):
            for (word_a, x_a), (word_b, x_b) in zip(native_page, reference_page, strict=True):
                assert word_a == word_b and abs(x_a-x_b) < 0.5, (index, word_a, x_a, x_b)
        print('Two pages: text, x coordinates, row spacing, links, repeatability and ink in each cell verified')
