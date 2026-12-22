"""Compare facing-page margins with a static control through the CLI.

Requires pdftotext, pypdfium2 pypdf and Pillow; pass the ferrink binary as argv[1].
"""

import hashlib
import importlib.metadata
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader


def render(binary, directory, facing):
    selectors = """@page :left { margin-left:30pt; margin-right:10pt }
    @page :right { margin-left:10pt; margin-right:30pt }""" if facing else ""
    source = f'''<!doctype html><style>
    @page {{ size: 300pt 200pt; margin:20pt;
      @bottom-center {{ content: "Page " counter(page) " of " counter(pages) }} }}
    {selectors}
    body {{ margin:0 }} section {{ break-before:page }}
    section {{ background-color:#eef; border:1pt solid blue; padding:3pt }}
    section:first-child {{ break-before:auto }}
    </style><body>
    <section><a href="https://example.com/one">Alpha</a></section>
    <section><a href="https://example.com/two">Bravo</a></section>
    <section><a href="https://example.com/three">Charlie</a></section>
    <section><a href="https://example.com/four">Delta</a></section>
    </body>'''.encode()
    path = directory / ("facing.pdf" if facing else "control.pdf")
    subprocess.run([binary, "render", "-", "-o", path, "--strict", "--deterministic"],
                   input=source, check=True)
    subprocess.run([binary, "validate", path, "--iso32000"], check=True)
    print(path.name, hashlib.sha256(source).hexdigest(), hashlib.sha256(path.read_bytes()).hexdigest())
    pages = ET.fromstring(subprocess.check_output(["pdftotext", "-bbox", path, "-"])).findall(".//{*}page")
    reader = PdfReader(path)
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) == len(reader.pages) == 4
        for index, page in enumerate(pages):
            words = page.findall(".//{*}word")
            assert pdf[index].get_textpage().get_text_bounded().split() == [word.text for word in words]
            assert [word.text for word in words] == [["Alpha", "Bravo", "Charlie", "Delta"][index],
                                                     "Page", str(index + 1), "of", "4"]
            annotations = [ref.get_object() for ref in reader.pages[index].get("/Annots", [])]
            links = [item for item in annotations if item.get("/Subtype") == "/Link"]
            assert len(links) == 1
            assert links[0]["/A"]["/URI"] == "https://example.com/" + ["one", "two", "three", "four"][index]
            rect = tuple(float(value) for value in links[0]["/Rect"])
            result.append((float(words[0].get("xMin")), float(words[0].get("yMin")), rect))
    return result


def verify_pixels(directory):
    # At 144 dpi the expected 10 pt translation is exactly 20 pixels.
    from PIL import Image

    with pdfium.PdfDocument(directory / "control.pdf") as base, pdfium.PdfDocument(directory / "facing.pdf") as actual:
        for index in range(4):
            reference = base[index].render(scale=2).to_pil().convert("RGB")
            expected = Image.new("RGB", reference.size, "white")
            expected.paste(reference, (-20 if index % 2 == 0 else 20, 0))
            rendered = actual[index].render(scale=2).to_pil().convert("RGB")
            assert rendered.tobytes() == expected.tobytes(), index



if __name__ == "__main__":
    print("pypdfium2", importlib.metadata.version("pypdfium2"), "pypdf", importlib.metadata.version("pypdf"))
    subprocess.run(["pdftotext", "-v"], check=True)
    with tempfile.TemporaryDirectory() as temp:
        control = render(sys.argv[1], Path(temp), False)
        facing = render(sys.argv[1], Path(temp), True)
        for index, (a, b) in enumerate(zip(control, facing, strict=True)):
            dx = -10 if index % 2 == 0 else 10
            assert abs(b[0] - a[0] - dx) < 0.01, (index, a, b)
            assert abs(b[1] - a[1]) < 0.01, (index, a, b)
            for coordinate in (0, 2):
                assert abs(b[2][coordinate] - a[2][coordinate] - dx) < 0.01, (index, a, b)
            for coordinate in (1, 3):
                assert abs(b[2][coordinate] - a[2][coordinate]) < 0.01, (index, a, b)
        verify_pixels(Path(temp))
        print("4 pages, counters and link annotations verified")
