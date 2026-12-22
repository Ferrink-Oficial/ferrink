"""Compare native relative positioning against static flow with two PDF readers."""

import hashlib
import importlib.metadata
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium


def render(binary, directory, position):
    source = f"""<!doctype html><style>div {{ position:{position}; left:16px;
    top:6pt; width:300pt; border:1pt solid red }}</style>
    <div>{'Item<br>' * 110}</div><p>Next</p>""".encode()
    path = directory / f"{position}.pdf"
    subprocess.run([binary, "render", "-", "-o", path, "--strict", "--deterministic"],
                   input=source, check=True)
    subprocess.run([binary, "validate", path, "--iso32000"], check=True)
    print(position, hashlib.sha256(source).hexdigest(), hashlib.sha256(path.read_bytes()).hexdigest())
    xml = subprocess.check_output(["pdftotext", "-bbox", path, "-"])
    pages = ET.fromstring(xml).findall(".//{*}page")
    words = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) >= 3
        for index, page in enumerate(pages):
            tokens = page.findall(".//{*}word")
            text = pdf[index].get_textpage().get_text_bounded()
            assert text.split() == [token.text for token in tokens]
            words.extend((index, token.text, float(token.get("xMin")), float(token.get("yMin")))
                         for token in tokens)
    assert [word[1] for word in words] == ["Item"] * 110 + ["Next"]
    return words


if __name__ == "__main__":
    print("pypdfium2", importlib.metadata.version("pypdfium2"))
    subprocess.run(["pdftotext", "-v"], check=True)
    with tempfile.TemporaryDirectory() as temp:
        control = render(sys.argv[1], Path(temp), "static")
        moved = render(sys.argv[1], Path(temp), "relative")
        for a, b in zip(control, moved, strict=True):
            assert a[:2] == b[:2]
            dx, dy = (12, 6) if a[1] == "Item" else (0, 0)
            assert abs(b[2] - a[2] - dx) < 0.01
            assert abs(b[3] - a[3] - dy) < 0.01
        print(len(moved), "words verified on", moved[-1][0] + 1, "pages")
