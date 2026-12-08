"""Independent smoke check: PYTHONPATH=/path/to/deps python tests/native_pdf_validation.py.

Requires pypdf 7.3.1 and reportlab 5.1.3; build pdf-worker first.
"""
import io
import json
from pathlib import Path
import subprocess
import tempfile

import pypdf
import reportlab
from pypdf import PdfReader
from pypdf.errors import PdfReadError
from reportlab.pdfbase.pdfmetrics import stringWidth

root = Path(__file__).resolve().parents[1]
worker = str(root / "target/release/pdf-worker")
exact_line = "W" + "i" * 127 + " " + "a" * 39
over_line = exact_line + "i"
assert abs(stringWidth(exact_line, "Helvetica", 10) - 511.0) < 1e-6
assert stringWidth(over_line, "Helvetica", 10) > 511.0

with tempfile.TemporaryDirectory() as directory:
    source = Path(directory) / "fixture.html"
    tokens = [f"ITEM{i:04d}" for i in range(700)]
    source.write_text(
        "<p>ação WWW iii</p>"
        f"<p>{exact_line}</p>"
        f"<p>{over_line}</p>"
        "<p>" + "i" * 110 + "</p>"
        "<p>" + "W" * 110 + "</p>"
        "<p>" + "ç" * 220 + "</p>"
        "<p>" + " ".join(tokens) + "</p>",
        encoding="utf-8",
    )
    result = subprocess.run(
        [worker, "--native"],
        input=(json.dumps({"path": str(source)}) + "\n").encode(),
        stdout=subprocess.PIPE, check=True,
    ).stdout
    size, pdf = result.split(b"\n", 1)
    assert int(size) == len(pdf)
    reader = PdfReader(io.BytesIO(pdf), strict=True)
    assert len(reader.pages) > 1
    text = " ".join(page.extract_text() for page in reader.pages)
    assert "ação WWW iii" in text
    all_lines = [line for page in reader.pages for line in page.extract_text().splitlines()]
    assert exact_line in all_lines
    assert over_line not in all_lines
    assert "a" * 39 + "i" in all_lines
    assert "i" * 110 in all_lines
    assert [len(line) for line in all_lines if line and set(line) == {"W"}] == [54, 54, 2]
    assert [len(line) for line in all_lines if line and set(line) == {"ç"}] == [102, 102, 16]
    assert [word for word in text.split() if word.startswith("ITEM")] == tokens
    for page in reader.pages:
        for line in page.extract_text().splitlines():
            assert stringWidth(line, "Helvetica", 10) <= 511.0 + 1e-6
    try:
        PdfReader(io.BytesIO(pdf[: len(pdf) // 2]), strict=True)
    except PdfReadError:
        pass
    else:
        raise AssertionError("truncated PDF accepted")

    for name, bad_html in [
        ("nul.html", "<p>a\x00b</p>"),
        ("ctrl.html", "<p>a\x01b</p>"),
        ("non_win1252.html", "<p>مرحبا</p>"),
    ]:
        bad_path = Path(directory) / name
        bad_path.write_text(bad_html, encoding="utf-8")
        bad_res = subprocess.run(
            [worker, "--native"],
            input=(json.dumps({"path": str(bad_path)}) + "\n").encode(),
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )
        assert bad_res.returncode != 0, f"worker unexpectedly accepted {name}"

    print(f"pypdf {pypdf.__version__}, reportlab {reportlab.Version}: {len(reader.pages)} pages; text, boundary width, truncated PDF and worker rejections checked")
