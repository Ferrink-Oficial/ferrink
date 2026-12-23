"""Validate the candidate and a control with one header outside marked content."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from pypdf import PdfWriter

binary, output = sys.argv[1:]
fixture = Path(__file__).parent / "fixtures/profiles/ua-margins.html"
with tempfile.TemporaryDirectory() as tmp:
    pdf = Path(tmp) / "report.pdf"
    subprocess.run([binary, "render", fixture, "--strict", "--deterministic",
                    "--pdfua1-candidate", "-o", pdf], check=True)
    for name in ("candidate", "rewritten", "untagged-header"):
        if name != "candidate":
            writer = PdfWriter(clone_from=pdf)
            page = writer.pages[0]
            content = page.get_contents()
            ops = content.operations
            start = next(i for i, (args, op) in enumerate(ops)
                         if op == b"BDC" and args[0] == "/Artifact" and args[1]["/Subtype"] == "/Header")
            end = next(i for i in range(start+1, len(ops)) if ops[i][1] == b"EMC")
            if name == "untagged-header":
                del ops[end]
                del ops[start]
            content.operations = ops
            page.replace_contents(content)
            path = Path(tmp) / f"{name}.pdf"
            writer.write(path)
        else:
            path = pdf
        dest = Path(output) / name
        run = subprocess.run([sys.executable, Path(__file__).with_name("profile_validation.py"),
                              path, "--profile", "ua1", "--output", dest])
        result = json.loads((dest / "report.json").read_text())["profiles"]["ua1"]
        print(name, result["counts"], result["failures"])
        negative = name == "untagged-header"
        assert run.returncode == int(negative)
        assert result["status"] == ("failed" if negative else "passed")
        if negative:
            assert [(r["clause"], r["testNumber"]) for r in result["failures"]] == [("7.1", "3")]
