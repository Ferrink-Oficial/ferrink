"""Compare a PDF/A-3b candidate with normal output; not a conformance validator."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader

FIXTURE = Path(__file__).resolve().parent / 'fixtures/profiles/archive.html'


def render(binary, icc, directory, candidate):
    path = directory / ('candidate.pdf' if candidate else 'normal.pdf')
    command = [binary, 'render', str(FIXTURE), '-o', str(path), '--deterministic']
    if candidate:
        command += ['--pdfa3b-candidate', str(icc)]
    subprocess.run(command, check=True)
    subprocess.run([binary, 'validate', str(path), '--iso32000'], check=True)
    print(path.name, 'sha256', hashlib.sha256(path.read_bytes()).hexdigest())
    reader = PdfReader(path)
    if candidate:
        metadata = reader.trailer['/Root']['/Metadata'].get_object().get_data()
        root = ET.fromstring(metadata)
        text = ' '.join(root.itertext())
        for expected in ('Arquivo & memória <2026>', 'Ana & Bruno', 'Relatório & registro <oficial>'):
            assert expected in text, (expected, text)
        ns = {'pdfaid': 'http://www.aiim.org/pdfa/ns/id/'}
        assert root.find('.//pdfaid:part', ns).text == '3'
        assert root.find('.//pdfaid:conformance', ns).text == 'B'
    pages = ET.fromstring(subprocess.check_output(['pdftotext', '-bbox', str(path), '-'])).findall('.//{*}page')
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) == len(reader.pages) == 3
        for i, page in enumerate(pages):
            words = page.findall('.//{*}word')
            tokens = [w.text for w in words]
            assert pdf[i].get_textpage().get_text_bounded().split() == tokens
            if i == 0:
                assert 'Arquivo' in tokens and 'Consultar' in tokens
                links = [r.get_object() for r in reader.pages[i].get('/Annots', []) if r.get_object().get('/Subtype') == '/Link']
                assert len(links) == 1 and links[0]['/A']['/URI'] == 'https://example.com/arquivo'
            result.append(([(w.text, tuple(float(w.get(k)) for k in ('xMin', 'yMin', 'xMax', 'yMax'))) for w in words], pdf[i].render(scale=1).to_pil().convert('RGB').tobytes()))
    return result


if __name__ == '__main__':
    binary, icc = str(Path(sys.argv[1]).resolve()), Path(sys.argv[2]).resolve()
    print('fixture sha256', hashlib.sha256(FIXTURE.read_bytes()).hexdigest(), 'ICC sha256', hashlib.sha256(icc.read_bytes()).hexdigest())
    with tempfile.TemporaryDirectory() as temp:
        normal = render(binary, icc, Path(temp), False)
        candidate = render(binary, icc, Path(temp), True)
        for i, ((a, pixels_a), (b, pixels_b)) in enumerate(zip(normal, candidate, strict=True)):
            assert [x[0] for x in a] == [x[0] for x in b]
            for (_, box_a), (_, box_b) in zip(a, b, strict=True):
                assert all(abs(x-y) < .01 for x, y in zip(box_a, box_b, strict=True)), (i, box_a, box_b)
            assert pixels_a == pixels_b, f'page {i+1} raster differs'
        print('Text, geometry, raster and XMP verified; external PDF/A validation remains necessary')
