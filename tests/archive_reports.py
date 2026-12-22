"""Collect exact-profile evidence for two candidates and two isolated violations."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile


binary, profile, output = sys.argv[1:]
directory = Path(output)
directory.mkdir(parents=True)
fixture = Path(__file__).parent / "fixtures/profiles/archive.html"
with tempfile.TemporaryDirectory() as tmp:
    pdf = Path(tmp) / "archive.pdf"
    command = [binary, "render", str(fixture), "-o", str(pdf), "--pdfa3b-candidate", profile]
    subprocess.run(command, check=True)
    dated = pdf.read_bytes()
    subprocess.run(command + ["--deterministic"], check=True)
    data = pdf.read_bytes()
    subprocess.run(command + ["--deterministic"], check=True)
    assert data == pdf.read_bytes()
    for name, content, valid in [
        ("dated", dated, True), ("deterministic", data, True),
        ("wrong-part", data.replace(b"<pdfaid:part>3", b"<pdfaid:part>2", 1), False),
        ("nonprinting", data.replace(b"/Link /F 4", b"/Link /F 0", 1), False),
    ]:
        pdf.write_bytes(content)
        dest = directory / name
        result = subprocess.run([sys.executable, str(Path(__file__).with_name("profile_validation.py")),
                                 str(pdf), "--profile", "3b", "--output", str(dest)])
        record = json.loads((dest / "report.json").read_text())["profiles"]["3b"]
        print(name, record)
        if result.returncode != int(not valid) or record["status"] != ("passed" if valid else "failed"):
            raise SystemExit(f"Unexpected {name} result")
        if not valid:
            clause = {"wrong-part": "6.6.4", "nonprinting": "6.3.2"}[name]
            if [(r["clause"], r["testNumber"]) for r in record["failures"]] != [(clause, "2")]:
                raise SystemExit(f"Unexpected violation in {name}")
