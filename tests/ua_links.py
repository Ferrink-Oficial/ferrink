"""Inspect structure and annotated text against the ordinary two-page PDF."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

import pypdfium2 as pdfium
from pypdf import PdfReader
from ua_margins import marked_text

FIXTURE = Path(__file__).parent / "fixtures/profiles/ua-links.html"


def inspect(path, tagged):
    reader = PdfReader(path, strict=True)
    assert reader.page_labels == ["VIII", "IX"]
    assert {k: reader.get_destination_page_number(v) for k, v in reader.named_destinations.items()} == {
        "start": 0, "fares": 1}
    if tagged:
        tree = reader.root_object["/StructTreeRoot"]
        doc = tree["/K"]
        assert doc["/S"] == "/Document"
        blocks = doc["/K"]
        assert [r.get_object()["/S"] for r in blocks] == ["/H1", "/P", "/P", "/H2", "/P"]
        nums = tree["/ParentTree"]["/Nums"]
        assert nums[::2] == list(range(5))
        parents = dict(zip(nums[::2], nums[1::2], strict=True))
    else:
        assert "/StructTreeRoot" not in reader.root_object
    boxes = ET.fromstring(subprocess.check_output(["pdftotext", "-bbox", path, "-"]))
    pages = boxes.findall(".//{*}page")
    result = []
    with pdfium.PdfDocument(path) as pdf:
        assert len(pdf) == len(reader.pages) == len(pages) == 2
        for i, page in enumerate(reader.pages):
            body = [["Travel", "Fares", "Horaires"], ["Tickets", "Overview"]][i]
            expected = body + ["Guide", reader.page_labels[i]]
            words = pages[i].findall(".//{*}word")
            assert sorted(w.text for w in words) == sorted(expected)
            assert sorted(pdf[i].get_textpage().get_text_bounded().split()) == sorted(expected)
            annots = page["/Annots"]
            assert len(annots) == len(body)-1
            if tagged:
                assert page["/Tabs"] == "/S"
                assert marked_text(page, len(annots)) == list(enumerate(body)) + [
                    ("/Header", "Guide"), ("/Footer", reader.page_labels[i])]
                owners = parents[page["/StructParents"]]
                assert len(owners) == len(body)
            rects = []
            for j, label in enumerate(body):
                if j:
                    ref = annots[j-1]
                    annot = ref.get_object()
                    assert annot["/Subtype"] == "/Link"
                    if label == "Horaires":
                        assert annot["/A"]["/S"] == "/URI"
                        assert annot["/A"]["/URI"] == "https://example.com/trains"
                    else:
                        dest = annot["/Dest"]
                        assert dest[0] == reader.pages[1-i].indirect_reference
                        assert dest[1] == "/XYZ" and dest[3] == 165
                    rects.append(tuple(annot["/Rect"]))
                    x1, y1, x2, y2 = rects[-1]
                    word, = [w for w in words if w.text == label]
                    assert abs(x1-float(word.get("xMin"))) < 1
                    assert y1 <= 200-float(word.get("yMin")) <= y2 and x2 > x1
                if not tagged:
                    continue
                block = blocks[3*i+j].get_object()
                assert block["/P"].indirect_reference == doc.indirect_reference
                owner = block
                if j:
                    child, = block["/K"]
                    owner = child.get_object()
                    assert owner["/S"] == "/Link"
                    assert owner["/P"].indirect_reference == block.indirect_reference
                    assert owner.get("/Lang", block["/Lang"]) == ("fr" if label == "Horaires" else "en")
                    assert annot["/Contents"] == label
                    assert parents[annot["/StructParent"]] == child
                    objr, = [k for k in owner["/K"] if k["/Type"] == "/OBJR"]
                    assert objr.raw_get("/Obj") == ref
                assert owners[j] == owner.indirect_reference
                mcr, = [k for k in owner["/K"] if k["/Type"] == "/MCR"]
                assert mcr["/MCID"] == j and mcr.raw_get("/Pg") == page.indirect_reference
            result.append((rects, [w.attrib for w in words], pdf[i].render(scale=2).to_pil().tobytes()))
    return result


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        results = []
        for tagged in (False, True):
            path = Path(tmp) / "links.pdf"
            cmd = [sys.argv[1], "render", FIXTURE, "--strict", "--deterministic", "-o", path]
            if tagged:
                cmd.append("--pdfua1-candidate")
            subprocess.run(cmd, check=True)
            data = path.read_bytes()
            subprocess.run(cmd, check=True)
            assert data == path.read_bytes()
            subprocess.run([sys.argv[1], "validate", path, "--iso32000"], check=True)
            print("candidate" if tagged else "normal", hashlib.sha256(data).hexdigest())
            results.append(inspect(path, tagged))
        assert results[0] == results[1]
