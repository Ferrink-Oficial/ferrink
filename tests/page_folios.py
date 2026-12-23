"""Compare automatically fragmented folios and link targets with WeasyPrint."""
import subprocess
import sys
import tempfile
from pathlib import Path

import pypdfium2
from pypdf import PdfReader
from weasyprint import HTML, __version__

SOURCE = """<!doctype html><style>
@page {size:300pt 160pt; margin:30pt;
 @bottom-center {content:counter(page,upper-roman) '/' counter(pages,decimal-leading-zero)}}
body,p {margin:0; font-size:10pt; line-height:20pt}
</style>""" + ''.join(f'<p><a href="https://example.org/{i}">Item{i}</a></p>' for i in range(13))


def read(path, labels):
    reader = PdfReader(path, strict=True)
    result = []
    with pypdfium2.PdfDocument(path) as pdf:
        assert len(pdf) == len(reader.pages) == 3
        for i, page in enumerate(reader.pages):
            words = pdf[i].get_textpage().get_text_bounded().split()
            label = labels[i]
            assert label in words, words
            links = sorted(a.get_object()['/A']['/URI'] for a in page['/Annots'])
            image = pdf[i].render(scale=1).to_pil().convert('L')
            assert image.crop((120, 130, 180, 160)).getextrema()[0] < 200
            result.append((sorted(words), links))
    return result


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as td:
        native, reference = Path(td) / 'native.pdf', Path(td) / 'reference.pdf'
        for reset, labels in [
            ('', ['I/03', 'II/03', 'III/03']),
            ('@page :first { counter-reset: page 8 }', ['VIII/03', 'IX/03', 'X/03']),
        ]:
            source = SOURCE.replace('</style>', reset + '</style>')
            subprocess.run([sys.argv[1], 'render', '-', '--strict', '--deterministic', '-o', native],
                           input=source.encode(), check=True)
            subprocess.run([sys.argv[1], 'validate', native, '--iso32000'], check=True)
            HTML(string=source).write_pdf(reference)
            viewer = [label.split('/')[0] for label in labels]
            assert PdfReader(native, strict=True).page_labels == viewer
            with pypdfium2.PdfDocument(native) as pdf:
                assert [pdf.get_page_label(i) for i in range(len(pdf))] == viewer
            a, b = read(native, labels), read(reference, labels)
            assert a == b, (a, b)
            print('WeasyPrint', __version__, 'matched three pages, labels and links; footer ink verified')
