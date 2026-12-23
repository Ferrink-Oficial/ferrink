"""Check token and literal print output in Ferrink and Chromium."""
from pathlib import Path
import hashlib
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from playwright.sync_api import sync_playwright
from pypdf import PdfReader
import pypdfium2 as pdfium

SOURCE = Path(__file__).with_name("fixtures").joinpath("design-tokens.html").read_text()
LITERAL = SOURCE.replace("html { --brand: #004488; --inset: 12pt; --label: 14pt; --amount: 110pt; --a: var(--b); --b: var(--a) }", "")
LITERAL = LITERAL.replace("var(--inset)", "12pt").replace("var(--brand)", "#004488")
LITERAL = LITERAL.replace("var(--a, var(--label))", "14pt").replace("var(--amount)", "110pt")
LITERAL = LITERAL.replace("--inset: 24pt; --brand: #882200 !important", "margin-left: 24pt; color: #882200")
LITERAL = LITERAL.replace(' style="--brand: black"', '')
assert "--" not in LITERAL

if sys.argv[2:] == ["--root"]:
    # Inherit both values through body. Keep the literal control independent
    # of root styling so a dropped root declaration cannot pass by symmetry.
    SOURCE = SOURCE.replace("html { --brand:", ":root { --brand:").replace(
        "body { margin: 0; font-size: 12pt;",
        """html { --brand: red; --label: 8pt }
html:root { font-size: var(--a, var(--label)); color: var(--brand) }
body { margin: 0;""").replace(
        "color: var(--brand); font-size: var(--a, var(--label))", "").replace(
        ".next {", ".next { color: var(--brand);")
    LITERAL = LITERAL.replace("font-size: 12pt", "font-size: 14pt")



def inspect(path):
    pages = ET.fromstring(subprocess.check_output(["pdftotext", "-bbox", path, "-"])).findall(".//{*}page")
    reader = PdfReader(path)
    results = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(reader.pages) == len(pages) == len(pdf) == 2
        for i, page in enumerate(pages):
            title = ["Orders", "Refunds"][i]
            words = page.findall(".//{*}word")
            expected = sorted([title, "DRAFT", "Details"])
            assert sorted(w.text for w in words) == expected
            assert "".join(pdf[i].get_textpage().get_text_bounded().split()) == title + "DetailsDRAFT"
            annots = [a.get_object() for a in reader.pages[i]["/Annots"]]
            assert [a["/A"]["/URI"] for a in annots if a["/Subtype"] == "/Link"] == [
                "https://example.com/" + title.lower()]
            image = pdf[i].render(scale=2).to_pil().convert("RGB")
            for word in words:
                x = float(word.get("xMin"))
                assert abs(x - {title: 32 + 12*i, "DRAFT": 215, "Details": 20}[word.text]) < 0.6, (word.text, x)
            assert (0, 68, 136) in {rgb for _, rgb in image.crop((420, 36, 600, 110)).getcolors(65536)}
            assert [(0, 68, 136), (136, 34, 0)][i] in {rgb for _, rgb in image.crop((40, 36, 300, 80)).getcolors(65536)}
            results.append(([(w.text, w.attrib) for w in words], image.tobytes()))
    return results


with tempfile.TemporaryDirectory() as temp, sync_playwright() as p:
    browser = p.chromium.launch(executable_path=shutil.which("chromium"))
    print("Chromium", browser.version)
    page = browser.new_page()
    for engine in ("chromium", "native"):
        results = []
        for name, source in (("literal", LITERAL), ("tokens", SOURCE)):
            path = Path(temp) / f"{engine}-{name}.pdf"
            if engine == "native":
                cmd = [sys.argv[1], "render", "-", "--strict", "--deterministic", "-o", path]
                subprocess.run(cmd, input=source.encode(), check=True)
                data = path.read_bytes()
                subprocess.run(cmd, input=source.encode(), check=True)
                assert data == path.read_bytes()
                subprocess.run([sys.argv[1], "validate", path, "--iso32000"], check=True)
            else:
                page.set_content(source)
                page.pdf(path=str(path), prefer_css_page_size=True, print_background=True)
            print(engine, name, hashlib.sha256(path.read_bytes()).hexdigest())
            results.append(inspect(path))
        assert results[0] == results[1], engine
    browser.close()


def render(css, body):
    html = f'<style>{css}</style>{body}'
    return subprocess.check_output(
        [sys.argv[1], "render", "-", "--strict", "--deterministic", "-o", "-"],
        input=html.encode())


# A missing winning declaration must not uncover a weaker author value.
for dynamic, literal in [
    ("color:red;color:var(--missing)", "color:blue"),
    ("--x:12pt;color:red;color:var(--x,green)", "color:blue"),
    ("width:10pt;width:var(--missing)", "width:auto"),
    ("font-size:32pt;font-size:var(--missing)", "font-size:12pt"),
    ("margin-left:40pt;margin-left:var(--missing)", "margin-left:0"),
    ("--X:green;--x:red;color:var(--X)", "color:green"),
    ("--x:green ! IMPORTANT;--x:red;color:var(--x)", "color:green"),
]:
    base = "body{color:blue;font-size:12pt}"
    content = '<div dir="rtl">Invoice 2026</div>'
    assert render(base + "div{" + dynamic + "}", content) == render(
        base + "div{" + literal + "}", content), dynamic
