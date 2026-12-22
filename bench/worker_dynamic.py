"""Run the trusted, versioned JavaScript workload on the three benchmark engines."""
import argparse
import json
from pathlib import Path
import shlex
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="New private directory for corpus and results")
    parser.add_argument("--worker", type=Path, default=Path("target/release/pdf-worker"))
    args = parser.parse_args()
    root = args.output.resolve()
    root.mkdir(mode=0o700, parents=True)
    corpus = root / "corpus"
    bench = [sys.executable, "-m", "bench"]
    subprocess.run([*bench, "corpus", "--extended", "--output", corpus], check=True)
    template = corpus / "scripted-summary.html"
    original = Path(__file__).resolve().parents[1] / "tests/fixtures/dynamic" / template.name
    if template.read_bytes() != original.read_bytes():
        raise ValueError("Generated template differs from the versioned fixture")
    candidate = shlex.join([str(args.worker.resolve(strict=True)), "--native",
                            "--trusted-javascript", str(template)])
    subprocess.run([*bench, "run", "--corpus", corpus, "--case", "scripted-summary",
                    "--engine", "candidate", "--candidate", candidate,
                    "--engine", "chromium", "--engine", "weasyprint",
                    "--workers", "1", "--jobs", "4", "--repeat", "2",
                    "--audit", "--output", root / "results"], check=True)


    rows = json.loads((root / "results/results.json").read_text(encoding="utf-8"))["results"]
    native = [row for row in rows if row["engine"] == "candidate"]
    if len(native) != 2 or any(row.get("audited_valid_pdfs") != 4 or row.get("attempts") != 4
                               for row in native):
        raise SystemExit("Incomplete native workload or invalid output. See results.json.")


if __name__ == "__main__":
    main()
