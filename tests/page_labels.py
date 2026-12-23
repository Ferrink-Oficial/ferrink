"""Check viewer labels independently of the printed page number and physical links."""

import hashlib
import subprocess
import sys
import tempfile
from pathlib import Path

import pypdfium2
from pypdf import PdfReader

BODY = """<div style="position:fixed;left:140pt;top:10pt">DRAFT</div>
<p><a href="#end">Start</a></p><p class="next">Middle</p><p class="next" id="end">End</p>"""


def render(binary, style, path):
    html = f"""<!doctype html><style>
    @page {{size:300pt 180pt;margin:30pt}}
    @page :left {{margin-left:40pt;margin-right:20pt}}
    body,p {{margin:0}} .next {{break-before:page}}
    {style}</style>{BODY}"""
    subprocess.run([binary, "render", "-", "--strict", "--deterministic", "-o", path],
                   input=html.encode(), check=True)


def check(binary, directory, style, expected, baseline):
    path = directory / "labels.pdf"
    render(binary, style, path)
    repeat = directory / "repeat.pdf"
    render(binary, style, repeat)
    assert path.read_bytes() == repeat.read_bytes()
    reader = PdfReader(path, strict=True)
    assert len(reader.pages) == 3
    assert ("/PageLabels" in reader.root_object) == bool(expected), style
    link = reader.pages[0]["/Annots"][0].get_object()
    dest = link["/Dest"] if "/Dest" in link else link["/A"]["/D"]
    assert dest[0] == reader.pages[2].indirect_reference, dest
    if expected:
        assert reader.page_labels == expected, (style, reader.page_labels)
    with pypdfium2.PdfDocument(path) as pdf:
        for i in range(3):
            words = pdf[i].get_textpage().get_text_bounded().split()
            assert words.count("DRAFT") == 1 and ["Start", "Middle", "End"][i] in words
            if expected:
                assert pdf.get_page_label(i) == expected[i], (style, i, pdf.get_page_label(i))
                assert expected[i] in words, words
    if baseline:
        old = directory / "old.pdf"
        render(baseline, style, old)
        if not expected:
            assert path.read_bytes() == old.read_bytes()
        with pypdfium2.PdfDocument(path) as pdf, pypdfium2.PdfDocument(old) as before:
            for i in range(3):
                assert pdf[i].render(scale=2).to_pil().tobytes() == before[i].render(scale=2).to_pil().tobytes()
    print(expected, hashlib.sha256(path.read_bytes()).hexdigest())


if __name__ == "__main__":
    baseline = sys.argv[2] if len(sys.argv) > 2 else None
    with tempfile.TemporaryDirectory() as tmp:
        for start, fmt, expected in [
            (0, "decimal", ["0", "1", "2"]),
            (8, "decimal-leading-zero", ["08", "09", "10"]),
            (26, "upper-alpha", ["Z", "AA", "AB"]),
            (3999, "lower-roman", ["mmmcmxcix", "4000", "4001"]),
            (2147483647, "decimal", ["2147483647", "2147483648", "2147483649"]),
            (1, "decimal", None),
        ]:
            css = f"@page :first {{counter-reset:page {start}}} @page {{@bottom-center {{content:counter(page,{fmt})}}}}"
            check(sys.argv[1], Path(tmp), css, expected, baseline)
        base = "@page {@bottom-center {content:counter(page,upper-roman)}}"
        for css, expected in [
            (base + "@page :first {@bottom-center {content:counter(page,lower-alpha)}}"
             "@page :left {@bottom-center {content:counter(page)}}", ["a", "2", "III"]),
            ("", None),
            ("@page {@top-left {content:counter(pages)}}", None),
            (base + "@page :first {@bottom-center {content:'Cover'}}", None),
            (base + "@page {@top-left {content:counter(page)}}", None),
        ]:
            check(sys.argv[1], Path(tmp), css, expected, baseline)

        # Exercise the default page limit with a label for every physical page.
        path = Path(tmp) / "book.pdf"
        source = ("<style>@page {margin:30pt;@bottom-center {content:counter(page,upper-alpha)}}"
                  "p {margin:0;break-after:page}</style>" +
                  "".join(f"<p>Section{i}</p>" for i in range(1, 1001)))
        subprocess.run([sys.argv[1], "render", "-", "--strict", "--deterministic", "-o", path],
                       input=source.encode(), check=True)
        subprocess.run([sys.argv[1], "validate", path, "--iso32000"], check=True)
        reader = PdfReader(path, strict=True)
        nums = reader.root_object["/PageLabels"]["/Nums"]
        assert list(nums[::2]) == list(range(1000))
        with pypdfium2.PdfDocument(path) as pdf:
            assert len(pdf) == len(reader.pages) == 1000
            for i in range(1000):
                label = pdf.get_page_label(i)
                assert nums[2*i+1]["/P"] == label
                assert pdf[i].get_textpage().get_text_bounded().split() == [f"Section{i+1}", label]
            assert pdf.get_page_label(999) == "ALL"
        print("1000 pages", hashlib.sha256(path.read_bytes()).hexdigest())
