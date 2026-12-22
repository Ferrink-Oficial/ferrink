"""Reproduce PDF/UA-1 evidence with pinned veraPDF and isolated negative controls."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

binary, output = sys.argv[1:]
root = Path(output)
root.mkdir(parents=True)
fixture = Path(__file__).parent / "fixtures/profiles/ua.html"
with tempfile.TemporaryDirectory() as tmp:
    pdf = Path(tmp) / "report.pdf"
    command = [binary, "render", str(fixture), "-o", str(pdf), "--pdfua1-candidate", "--deterministic"]
    subprocess.run(command, check=True)
    data = pdf.read_bytes()
    subprocess.run(command, check=True)
    assert data == pdf.read_bytes()
    for name, content in [
        ("candidate", data),
        ("unmarked", data.replace(b"/Marked true", b"/Marked null", 1)),
        ("no-title-display", data.replace(b"/DisplayDocTitle true", b"/DisplayDocTitle null", 1)),
    ]:
        pdf.write_bytes(content)
        dest = root / name
        result = subprocess.run([sys.executable, str(Path(__file__).with_name("profile_validation.py")),
                                 str(pdf), "--profile", "ua1", "--output", str(dest)])
        record = json.loads((dest / "report.json").read_text())["profiles"]["ua1"]
        print(name, record)
        valid = name == "candidate"
        if result.returncode != int(not valid) or record["status"] != ("passed" if valid else "failed"):
            raise SystemExit(f"Unexpected {name} result")
        if not valid:
            expected = ("6.2", "1") if name == "unmarked" else ("7.1", "10")
            assert [(r["clause"], r["testNumber"]) for r in record["failures"]] == [expected]
