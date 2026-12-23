"""Validate the candidate and a control with a link incorrectly tagged as a span."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from pypdf import PdfWriter
from pypdf.generic import NameObject

binary, output = sys.argv[1:]
fixture = Path(__file__).parent / "fixtures/profiles/ua-links.html"
with tempfile.TemporaryDirectory() as tmp:
    pdf = Path(tmp) / "report.pdf"
    subprocess.run([binary, "render", fixture, "--strict", "--deterministic",
                    "--pdfua1-candidate", "-o", pdf], check=True)
    for name in ("candidate", "rewritten", "wrong-role"):
        if name != "candidate":
            writer = PdfWriter(clone_from=pdf)
            link = writer.root_object["/StructTreeRoot"]["/K"]["/K"][1].get_object()["/K"][0].get_object()
            assert link["/S"] == "/Link"
            if name == "wrong-role":
                link[NameObject("/S")] = NameObject("/Span")
            path = Path(tmp) / f"{name}.pdf"
            writer.write(path)
        else:
            path = pdf
        dest = Path(output) / name
        run = subprocess.run([sys.executable, Path(__file__).with_name("profile_validation.py"),
                              path, "--profile", "ua1", "--output", dest])
        result = json.loads((dest / "report.json").read_text())["profiles"]["ua1"]
        print(name, result["counts"], result["failures"])
        negative = name == "wrong-role"
        assert run.returncode == int(negative)
        assert result["status"] == ("failed" if negative else "passed")
        if negative:
            assert [(r["clause"], r["testNumber"]) for r in result["failures"]] == [("7.18.5", "1")]
