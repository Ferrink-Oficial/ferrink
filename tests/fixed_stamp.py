"""Three-page CLI vs WeasyPrint 70.0. Compare ink bounds at 144 dpi, not glyph identity."""

import hashlib
import importlib.metadata
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader
from PIL import ImageChops

SOURCE = b"""<!doctype html><style>
@page {size:240pt 140pt;margin:20pt}
@page :left {margin-left:30pt;margin-right:10pt}
body {margin:0;font-family:DejaVu Sans;font-size:10pt;line-height:15pt}
p {margin:0}
.next {break-before:page}
.stamp {position:fixed;left:120pt;top:5pt;color:#cc0000}
</style><body><div class="stamp">DRAFT</div>
<p><a href="https://example.com/a">Alpha</a></p>
<p class="next">Bravo</p><p class="next">Charlie</p></body>"""


def inspect(path):
    print(path.name, hashlib.sha256(path.read_bytes()).hexdigest())
    reader = PdfReader(path)
    pages = ET.fromstring(subprocess.check_output(
        ["pdftotext", "-bbox", path, "-"])).findall(".//{*}page")
    boxes = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(reader.pages) == len(pages) == 3
        for i, label in enumerate(["Alpha", "Bravo", "Charlie"]):
            page = pdf[i]
            assert page.get_size() == (240, 140)
            words = pages[i].findall(".//{*}word")
            expected = sorted([label, "DRAFT"])
            assert sorted(w.text for w in words) == expected
            assert sorted(page.get_textpage().get_text_bounded().split()) == expected
            links = [r.get_object()["/A"]["/URI"] for r in reader.pages[i].get("/Annots", [])
                     if r.get_object()["/Subtype"] == "/Link"]
            assert links == (["https://example.com/a"] if i == 0 else [])
            for word in words:
                x = (30 if i == 1 else 20) + (120 if word.text == "DRAFT" else 0)
                assert abs(float(word.get("xMin")) - x) < 0.5, (word.text, x)
            image = page.render(scale=2).to_pil().convert("RGB")
            red, green, _ = image.split()
            bounds = ImageChops.subtract(red, green).point(lambda p: 255 if p > 50 else 0).getbbox()
            assert bounds and 279 <= bounds[0] <= 303 and 50 <= bounds[1] <= 65, bounds
            boxes.append(bounds)
    print("stamp bounds (px)", boxes)
    return boxes


if __name__ == "__main__":
    for name in ("weasyprint", "pypdfium2", "pypdf"):
        print(name, importlib.metadata.version(name))
    print("source", hashlib.sha256(SOURCE).hexdigest())
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        native, repeat, reference = [directory / f"{n}.pdf" for n in ("native", "repeat", "ref")]
        for path in (native, repeat):
            subprocess.run([sys.argv[1], "render", "-", "-o", path, "--strict", "--deterministic"],
                           input=SOURCE, check=True)
        assert native.read_bytes() == repeat.read_bytes()
        subprocess.run([sys.argv[1], "validate", native, "--iso32000"], check=True)
        font = Path(__file__).resolve().parents[1] / "assets/fonts/DejaVuSans.ttf"
        print("DejaVu Sans", hashlib.sha256(font.read_bytes()).hexdigest())
        css = directory / "font.css"
        css.write_text(f"@font-face {{font-family:DejaVu Sans;src:url('{font.as_uri()}')}}")
        subprocess.run(["weasyprint", "-s", css, "-", reference], input=SOURCE, check=True)
        for a, b in zip(inspect(native), inspect(reference), strict=True):
            assert max(abs(x-y) for x, y in zip(a, b, strict=True)) <= 2, (a, b)
