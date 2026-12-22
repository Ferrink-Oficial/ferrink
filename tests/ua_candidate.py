"""Compare the PDF/UA candidate with normal output and inspect its structure tree."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader

FIXTURE = Path(__file__).resolve().parent / 'fixtures/profiles/ua.html'


def render(binary, directory, candidate):
    path = directory / ('candidate.pdf' if candidate else 'normal.pdf')
    command = [binary, 'render', str(FIXTURE), '-o', str(path), '--deterministic']
    if candidate:
        command.append('--pdfua1-candidate')
    subprocess.run(command, check=True)
    subprocess.run([binary, 'validate', str(path), '--iso32000'], check=True)
    print(path.name, hashlib.sha256(path.read_bytes()).hexdigest())
    reader = PdfReader(path)
    if candidate:
        root = reader.trailer['/Root']
        assert root['/Lang'] == 'en'
        tree = root['/StructTreeRoot'].get_object()
        document = tree['/K'].get_object()
        assert document['/S'] == '/Document'
        nums = tree['/ParentTree']['/Nums']
        assert len(nums) == 4
        parents = dict(zip(nums[::2], nums[1::2], strict=True))
        remaining = set()
        for i, page in enumerate(reader.pages):
            assert page['/StructParents'] == i
            marked = [args[1]['/MCID'] for args, op in page.get_contents().operations if op == b'BDC']
            assert marked == list(range(len(parents[i])))
            remaining.update((i, mcid) for mcid in marked)
        children = document['/K']
        assert len(children) == 4
        for ref, role, lang in zip(children, ('/H1', '/P', '/H2', '/P'), ('en', 'en', 'en', 'fr'), strict=True):
            child = ref.get_object()
            assert child['/S'] == role and child['/Lang'] == lang
            runs = child['/K']
            assert isinstance(runs, list) and runs
            for run in runs:
                mcr = run.get_object()
                assert mcr['/Type'] == '/MCR' and int(mcr['/MCID']) >= 0
                page_id = mcr['/Pg']['/StructParents']
                mcid = mcr['/MCID']
                remaining.remove((page_id, mcid))
                assert parents[page_id][mcid].idnum == ref.idnum
        assert not remaining
    pages = ET.fromstring(subprocess.check_output(['pdftotext', '-bbox', str(path), '-'])).findall('.//{*}page')
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) == len(reader.pages) == 2
        for i, page in enumerate(pages):
            words = page.findall('.//{*}word')
            tokens = [w.text for w in words]
            assert pdf[i].get_textpage().get_text_bounded().split() == tokens
            assert tokens == [['Annual', 'report', 'Results', 'for', 'the', 'year.'], ['French', 'summary', 'Bonjour', 'le', 'monde.']][i], tokens
            boxes = [(w.text, tuple(float(w.get(k)) for k in ('xMin', 'yMin', 'xMax', 'yMax'))) for w in words]
            result.append((boxes, pdf[i].render(scale=1).to_pil().convert('RGB').tobytes()))
    return result


if __name__ == '__main__':
    binary = str(Path(sys.argv[1]).resolve())
    print('fixture sha256', hashlib.sha256(FIXTURE.read_bytes()).hexdigest())
    with tempfile.TemporaryDirectory() as temp:
        normal = render(binary, Path(temp), False)
        candidate = render(binary, Path(temp), True)
        for i, ((a, pixels_a), (b, pixels_b)) in enumerate(zip(normal, candidate, strict=True)):
            assert [x[0] for x in a] == [x[0] for x in b]
            for (_, box_a), (_, box_b) in zip(a, b, strict=True):
                assert all(abs(x-y) < .01 for x, y in zip(box_a, box_b, strict=True)), (i, box_a, box_b)
            assert pixels_a == pixels_b, f'page {i+1} raster differs'
        print('Text, geometry, raster and structure verified; external PDF/UA validation remains necessary')
