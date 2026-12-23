"""Inspect the actual marked content, destinations, labels and unchanged page paint."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader

FIXTURE = Path(__file__).parent / "fixtures/profiles/ua-margins.html"


def marked_text(page, underlines=0):
    groups = []
    active = None

    def visit(op, args, cm, tm):
        nonlocal active
        nonlocal underlines
        if op == b"BMC":
            assert active is None and args == ["/Artifact"] and underlines > 0
            active = "underline"
        elif op == b"S":
            assert active == "underline"
            underlines -= 1
        elif op == b"BDC":
            assert active is None
            tag, props = args
            if tag == "/Artifact":
                assert props["/Type"] == "/Pagination" and "/MCID" not in props
                active = props["/Subtype"]
            else:
                assert tag == "/Span"
                active = int(props["/MCID"])
            groups.append([active, ""])
        elif op == b"EMC":
            assert active is not None
            active = None
        elif op in (b"Tj", b"TJ"):
            assert active is not None

    def text(value, cm, tm, font, size):
        if value.strip():
            assert active not in (None, "underline"), value
            groups[-1][1] += value

    page.extract_text(visitor_operand_before=visit, visitor_text=text)
    assert active is None and underlines == 0
    return [(kind, " ".join(value.split())) for kind, value in groups]


def verify(path, tagged):
    reader = PdfReader(path, strict=True)
    assert reader.page_labels == ["VIII", "IX", "X"]
    assert {k: reader.get_destination_page_number(v) for k, v in reader.named_destinations.items()} == {
        "start": 0, "sales": 1, "summary": 2}
    if tagged:
        tree = reader.root_object["/StructTreeRoot"]
        doc = tree["/K"]
        assert doc["/S"] == "/Document"
        kids = doc["/K"]
        assert [r.get_object()["/S"] for r in kids] == ["/H1", "/P", "/H2", "/P", "/H2", "/P"]
        assert kids[-1].get_object()["/Lang"] == "fr"
        nums = tree["/ParentTree"]["/Nums"]
        assert nums[::2] == [0, 1, 2]
    else:
        assert "/StructTreeRoot" not in reader.root_object
    xml = ET.fromstring(subprocess.check_output(["pdftotext", "-bbox", path, "-"]))
    pages = xml.findall(".//{*}page")
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(pages) == len(reader.pages) == 3
        for i, page in enumerate(reader.pages):
            heading = ["Quarterly results", "Sales", "Summary"][i]
            paragraph = ["Orders increased.", "Revenue increased.", "Bon trimestre."][i]
            footer = reader.page_labels[i] + " / 3"
            if tagged:
                assert page["/StructParents"] == i
                groups = marked_text(page)
                assert groups == [(0, heading), (1, paragraph), ("/Header", "Quarterly results"),
                                  ("/Footer", footer)], groups
                parents = nums[2*i+1]
                assert parents == kids[2*i:2*i+2]
                for j, ref in enumerate(parents):
                    run, = ref.get_object()["/K"]
                    assert run["/Pg"].indirect_reference == page.indirect_reference and run["/MCID"] == j
            expected = sorted(("Quarterly results " + heading + " " + paragraph + " " + footer).split())
            words = pages[i].findall(".//{*}word")
            assert sorted(w.text for w in words) == expected
            assert sorted(pdf[i].get_textpage().get_text_bounded().split()) == expected
            image = pdf[i].render(scale=2).to_pil().convert("L")
            for top, bottom in [(0, 70), (70, 330), (330, 400)]:
                assert image.crop((0, top, 640, bottom)).getextrema()[0] < 150
            result.append(([(w.text, w.attrib) for w in words], image.tobytes()))
    return result


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        results = []
        for tagged in (False, True):
            path = Path(temp) / "report.pdf"
            cmd = [sys.argv[1], "render", FIXTURE, "--strict", "--deterministic", "-o", path]
            if tagged:
                cmd.append("--pdfua1-candidate")
            subprocess.run(cmd, check=True)
            data = path.read_bytes()
            subprocess.run(cmd, check=True)
            assert data == path.read_bytes()
            subprocess.run([sys.argv[1], "validate", path, "--iso32000"], check=True)
            print("candidate" if tagged else "normal", hashlib.sha256(data).hexdigest())
            results.append(verify(path, tagged))
        assert results[0] == results[1]
