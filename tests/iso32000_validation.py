"""ISO 32000 structural validation gate (M7, Arlington subset).

Usage:
    python tests/iso32000_validation.py [--output report.json]
                                        [--ferrink PATH]
                                        [--require-qpdf]

Renders corpus fixtures with the release `ferrink` CLI, validates the
outputs with `ferrink validate --iso32000`, cross-checks them with qpdf
(when installed; recorded as not_executed otherwise unless
--require-qpdf is given) and two independent PDF readers (pypdf and
pypdfium2, from requirements.txt), and verifies that mutated copies
(truncated file, wrong xref offset, wrong stream /Length, dangling
/Root reference) are detected with the expected finding codes.

A hand-built document using a FlateDecode xref stream with PNG
predictors is validated as well. Build the release binaries first:

    cargo build --locked --release -p ferrink-cli
"""
import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

from PIL import Image
import pypdf
import pypdfium2 as pdfium
from pypdf import PdfReader

from arlington import REVISION, check

ROOT = Path(__file__).resolve().parents[1]

FIXTURES = [
    ("invoice", "tests/corpus/invoice.html", "tests/corpus"),
    ("table-1200", "tests/corpus/table-1200.html", "tests/corpus"),
    ("svg", "tests/corpus/svg.html", "tests/corpus"),
    (
        "business-letter",
        "tests/corpus/real/business-letter.html",
        "tests/corpus/real",
    ),
    (
        "multipage-invoice",
        "tests/corpus/real/multipage-invoice.html",
        "tests/corpus/real",
    ),
]


def run_validator(ferrink: Path, pdf_path: Path):
    proc = subprocess.run(
        [str(ferrink), "validate", "--iso32000", "--json", str(pdf_path)],
        capture_output=True,
        text=True,
    )
    report = None
    try:
        report = json.loads(proc.stdout)
    except json.JSONDecodeError:
        pass
    return proc.returncode, report, proc.stderr


def finding_codes(report):
    if not report:
        return []
    return [finding["code"] for finding in report["findings"]]


def render_fixture(ferrink: Path, html_path: Path, asset_dir: Path, dest: Path):
    proc = subprocess.run(
        [
            str(ferrink),
            "render",
            str(html_path),
            "--allow-asset-dir",
            str(asset_dir),
            "-o",
            str(dest),
        ],
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"render of {html_path} failed ({proc.returncode}): {proc.stderr}"
        )


def reader_checks(pdf_path: Path):
    reader = PdfReader(str(pdf_path))
    pages = len(reader.pages)
    doc = pdfium.PdfDocument(str(pdf_path))
    try:
        pdfium_pages = len(doc)
        bitmap = doc[0].render(scale=1.0)
        image = bitmap.to_pil().convert("RGB")
        assert isinstance(image, Image.Image)
        assert image.width > 0 and image.height > 0
    finally:
        doc.close()
    assert pages == pdfium_pages, "reader page counts disagree"
    return {"pypdf_pages": pages, "pdfium_pages": pdfium_pages}


def qpdf_check(pdf_path: Path):
    qpdf = shutil.which("qpdf")
    if qpdf is None:
        return {"status": "not_executed"}
    proc = subprocess.run(
        [qpdf, "--check", str(pdf_path)], capture_output=True, text=True
    )
    output = proc.stdout + proc.stderr
    return {
        "status": "executed",
        "exit_code": proc.returncode,
        # qpdf can report damage while still exiting 0; surface it as a
        # gate failure instead of trusting the exit code alone.
        "damaged_reported": "damaged" in output.lower(),
        "output_first_lines": output.splitlines()[:5],
    }


def build_xref_stream_fixture(extra_objects=None) -> bytes:
    """Minimal one-page document with a predictor-coded xref stream."""
    header = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n"
    bodies = {
        1: b"<< /Type /Catalog /Pages 2 0 R >>",
        2: b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        3: b"<< /Type /Pages /Parent 2 0 R /Kids [4 0 R] /Count 1 "
           b"/MediaBox [0 0 612 792] /Resources << >> >>",
        4: b"<< /Type /Page /Parent 3 0 R >>",
    }
    if extra_objects:
        bodies.update(extra_objects)
    out = bytearray(header)
    offsets = {}
    for obj_id in sorted(bodies):
        offsets[obj_id] = len(out)
        out += b"%d 0 obj\n" % obj_id + bodies[obj_id] + b"\nendobj\n"
    xref_id = len(bodies) + 1
    xref_offset = len(out)
    entries = []
    for obj_id in range(xref_id + 1):
        if obj_id == 0:
            entries.append(bytes([0, 0, 0, 0, 0, 0, 0]))
        elif obj_id == xref_id:
            entries.append(
                bytes([1]) + xref_offset.to_bytes(4, "big") + (0).to_bytes(2, "big")
            )
        else:
            entries.append(
                bytes([1]) + offsets[obj_id].to_bytes(4, "big") + (0).to_bytes(2, "big")
            )
    raw = b"".join(entries)
    width = 7
    predicted = bytearray()
    previous = bytes(width)
    for start in range(0, len(raw), width):
        row = raw[start : start + width]
        predicted.append(2)  # PNG Up filter
        predicted += bytes((cur - prev) & 0xFF for cur, prev in zip(row, previous))
        previous = row
    compressed = zlib.compress(bytes(predicted))
    out += b"%d 0 obj\n" % xref_id
    out += (
        b"<< /Type /XRef /Size %d /Root 1 0 R /W [1 4 2] /Length %d "
        b"/Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >> >>\nstream\n"
        % (xref_id + 1, len(compressed))
    )
    out += compressed
    out += b"\nendstream\nendobj\n"
    out += b"startxref\n%d\n%%%%EOF\n" % xref_offset
    return bytes(out)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output")
    parser.add_argument("--ferrink", default=str(ROOT / "target/release/ferrink"))
    parser.add_argument("--require-qpdf", action="store_true")
    args = parser.parse_args()

    ferrink = Path(args.ferrink)
    if not ferrink.exists():
        raise SystemExit(
            f"ferrink binary not found at {ferrink}; "
            "run: cargo build --locked --release -p ferrink-cli"
        )

    failures = []
    report = {"fixtures": [], "negatives": [], "xref_stream": {}, "qpdf_required": args.require_qpdf}

    versions = ("1.7", "2.0")
    report["arlington_revision"] = REVISION
    report["arlington_negatives"] = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp_dir = Path(tmp)
        # Generated fixtures (invoice/table-1200/svg) are gitignored and
        # absent on a clean checkout; generate them into the temp dir
        # instead of tests/corpus so later CI steps that run
        # `bench corpus` there are unaffected. Tracked real-corpus
        # fixtures are used in place.
        sys.path.insert(0, str(ROOT))
        from bench.corpus import generate

        generated_dir = tmp_dir / "corpus"
        generate(generated_dir)
        rendered = {}
        for name, html_rel, asset_rel in FIXTURES:
            dest = tmp_dir / f"{name}.pdf"
            if html_rel.startswith("tests/corpus/real/"):
                html_path = ROOT / html_rel
                asset_dir = ROOT / asset_rel
            else:
                html_path = generated_dir / Path(html_rel).name
                asset_dir = generated_dir
            render_fixture(ferrink, html_path, asset_dir, dest)
            rendered[name] = dest
            code, validation, stderr = run_validator(ferrink, dest)
            entry = {
                "name": name,
                "validator_exit": code,
                "valid": bool(validation and validation["valid"]),
                "object_count": validation["object_count"] if validation else None,
                "stream_count": validation["stream_count"] if validation else None,
                "page_count": validation["page_count"] if validation else None,
                "findings": validation["findings"] if validation else stderr,
            }
            entry["arlington"] = {}
            for version in versions:
                result = check(dest, version)
                entry["arlington"][version] = result
                if result["errors"] or not result["objects"]["PageObject"]:
                    failures.append(f"{name}: Arlington {version} {result['errors'][:5]}")
            entry["qpdf"] = qpdf_check(dest)
            entry["readers"] = reader_checks(dest)
            if not entry["valid"]:
                failures.append(f"{name}: structural validator rejected native output")
            if entry["qpdf"]["status"] == "executed" and (
                entry["qpdf"]["exit_code"] != 0 or entry["qpdf"].get("damaged_reported")
            ):
                failures.append(f"{name}: qpdf --check failed or reported damage")
            if (
                entry["qpdf"]["status"] == "not_executed"
                and args.require_qpdf
            ):
                failures.append(f"{name}: qpdf not executed but required")
            report["fixtures"].append(entry)

        invoice_bytes = rendered["invoice"].read_bytes()

        # Equal-length mutations leave all xref offsets intact.
        for key, replacement in ((b"/MediaBox", b"/MediaBad"), (b"/Resources", b"/ResourcXs")):
            path = tmp_dir / (key[1:].decode() + ".pdf")
            path.write_bytes(invoice_bytes.replace(key, replacement, 1))
            for version in versions:
                errors = check(path, version)["errors"]
                report["arlington_negatives"].append({
                    "version": version, "mutation": "remove" + key.decode(), "errors": errors,
                })
                if "PageObject" + key.decode() not in errors:
                    failures.append(f"Arlington {version} missed missing {key!r}")

        def negative(name, data, expected_code):
            path = tmp_dir / f"negative-{name}.pdf"
            path.write_bytes(data)
            code, validation, stderr = run_validator(ferrink, path)
            codes = finding_codes(validation)
            detected = code != 0 and (
                expected_code is None or expected_code in codes
            )
            report["negatives"].append(
                {
                    "name": name,
                    "expected_code": expected_code,
                    "validator_exit": code,
                    "codes": codes,
                    "detected": detected,
                    "stderr_first_line": stderr.splitlines()[:1],
                }
            )
            if not detected:
                failures.append(f"negative {name}: mutation was not detected")

        negative("indirect-xref-params", build_xref_stream_fixture().replace(
            b"<< /Predictor 12 /Columns 7 >>", b"1 0 R"), "xref-stream-invalid")
        negative("truncated", invoice_bytes[:-200], None)

        mutated = bytearray(invoice_bytes)
        match = re.search(rb"(?m)^(\d{10}) 00000 n", bytes(mutated))
        assert match, "no in-use xref entry found to corrupt"
        wrong = int(match.group(1)) + 3
        mutated[match.start(1) : match.end(1)] = b"%010d" % wrong
        negative("xref-offset", bytes(mutated), "xref-offset")

        mutated = bytearray(invoice_bytes)
        match = re.search(rb"/Length (\d+)", bytes(mutated))
        assert match, "no stream /Length found to corrupt"
        wrong = int(match.group(1)) + 25
        # Preserve the token width so following xref offsets do not shift
        # (unless the corrupted value itself needs more digits).
        width = len(match.group(1))
        mutated[match.start(1) : match.end(1)] = f"{wrong:0{width}d}".encode()
        negative("stream-length", bytes(mutated), "stream-length-mismatch")

        mutated = invoice_bytes.replace(b"/Root 1 0 R", b"/Root 99 0 R", 1)
        assert mutated != invoice_bytes, "trailer /Root not found to corrupt"
        negative("dangling-root", mutated, "dangling-reference")

        xref_path = tmp_dir / "xref-stream.pdf"
        xref_path.write_bytes(build_xref_stream_fixture())
        code, validation, _stderr = run_validator(ferrink, xref_path)
        report["xref_stream"] = {
            "validator_exit": code,
            "valid": bool(validation and validation["valid"]),
            "page_count": validation["page_count"] if validation else None,
            "findings": validation["findings"] if validation else _stderr,
            "qpdf": qpdf_check(xref_path),
        }
        report["xref_stream"]["arlington"] = {}
        for version in versions:
            result = check(xref_path, version)
            report["xref_stream"]["arlington"][version] = result
            if result["errors"] or result["objects"]["PageTreeNode"] != 1 or result["objects"]["PageObject"] != 1:
                failures.append(f"Arlington {version} intermediate page tree: {result}")
        if not report["xref_stream"]["valid"]:
            failures.append("xref-stream fixture was rejected by the validator")
        qpdf_entry = report["xref_stream"]["qpdf"]
        if qpdf_entry["status"] == "executed" and (
            qpdf_entry["exit_code"] != 0 or qpdf_entry.get("damaged_reported")
        ):
            failures.append("xref-stream fixture: qpdf --check failed or reported damage")
        if qpdf_entry["status"] == "not_executed" and args.require_qpdf:
            failures.append("xref-stream fixture: qpdf not executed but required")

    report["passed"] = not failures
    report["failures"] = failures
    text = json.dumps(report, indent=2)
    if args.output:
        Path(args.output).parent.mkdir(parents=True, exist_ok=True)
        Path(args.output).write_text(text + "\n")
    print(text)
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
