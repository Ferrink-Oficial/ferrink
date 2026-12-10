"""Compare every long-table page and its critical regions against WeasyPrint."""
import argparse
from collections import Counter
import hashlib
from importlib.metadata import version
import io
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import ImageChops

import sys as _sys
from pathlib import Path as _Path
_repo_root = _Path(__file__).resolve().parents[1]
if str(_repo_root) not in _sys.path:
    _sys.path.insert(0, str(_repo_root))

from tests.fidelity.invoice import (
    ROOT, PdfReader, corpus, normalize_text, pdfium, raster_diff_fraction,
    render_native, verify_embedded_fonts,
)
from table_benchmark import WEASY_RUNNER, checked_font_manifest, reference_environment
from tests.fidelity.table import ROW_ID, pdfium_pages, verify_pages


THRESHOLDS = ROOT / "tests/table_thresholds.json"


def word_boxes(page):
    """Extract word locations from PDFium's character indices and glyph boxes."""
    result = {}
    counts = Counter()
    chars = []
    boxes = []

    def emit():
        if chars:
            word = normalize_text("".join(chars))
            if word:
                counts[word] += 1
                left, bottom, right, top = zip(*boxes, strict=True)
                result[word, counts[word]] = min(left), min(bottom), max(right), max(top)
            chars.clear()
            boxes.clear()

    text = page.get_textpage()
    try:
        for index in range(text.count_chars()):
            point = pdfium.raw.FPDFText_GetUnicode(text.raw, index)
            character = chr(point) if 0 < point <= 0x10FFFF else " "
            if character.isspace():
                emit()
            else:
                chars.append(character)
                boxes.append(text.get_charbox(index))
        emit()
    finally:
        text.close()
    return result


def raster(page, scale):
    bitmap = page.render(scale=scale)
    try:
        return bitmap.to_pil().convert("RGB")
    finally:
        bitmap.close()


def percentile(values, fraction):
    return sorted(values)[math.ceil(fraction * len(values)) - 1]


def report_page(native, reference, thresholds):
    width, height = reference.get_size()
    sizes = (native.get_size(), reference.get_size())
    dimensions_valid = all(
        abs(actual - expected) <= thresholds["page_size_tolerance_pt"]
        for size in sizes
        for actual, expected in zip(size, thresholds["page_size_pt"], strict=True)
    )
    nboxes, rboxes = word_boxes(native), word_boxes(reference)
    common = nboxes.keys() & rboxes.keys()
    union = nboxes.keys() | rboxes.keys()
    distances = [math.dist((nboxes[key][0], nboxes[key][3]), (rboxes[key][0], rboxes[key][3]))
                 for key in common]
    coverage = len(common) / len(union) if union else 0.0
    p95 = percentile(distances, 0.95) if distances and all(map(math.isfinite, distances)) else None
    header = rboxes["REFERENCIA", 1]
    rows = [box for (word, _), box in rboxes.items() if ROW_ID.fullmatch(word)]
    final = rows[-1]
    footer = rboxes["PAG", 1]
    margin = thresholds["margin_guard_pt"]
    # The reference determines the regions before the candidate raster is inspected.
    header_bottom = height - header[1] + 5
    break_top = height - final[3] - 5
    footer_center = height - (footer[1] + footer[3]) / 2
    regions = {
        "header": (margin, height - header[3] - 5, width - margin, header_bottom),
        "rows": (margin, header_bottom, width - margin, height - margin),
        "break": (margin, break_top, width - margin, height - margin),
        "footer": (240, footer_center - 8, 360, footer_center + 8),
    }
    scale = thresholds["dpi"] / 72
    candidate = raster(native, scale)
    expected = raster(reference, scale)

    def crop(image, box):
        return image.crop(tuple(round(coordinate * scale) for coordinate in box))

    def changed(before, after):
        return raster_diff_fraction(before, after, thresholds["pixel_delta"])

    pixels = changed(candidate, expected)
    critical = {name: changed(crop(candidate, box), crop(expected, box)) for name, box in regions.items()}
    # The guard allows antialiasing and border thickness near the content edges.
    x0, x1, edge = thresholds["footer_bounds_pt"]
    outside = [
        (0, 0, width, margin),
        (0, margin, margin, height - margin),
        (width - margin, margin, width, height - margin),
        (0, height - margin, x0, height),
        (x1, height - margin, width, height),
        (x0, height - edge, x1, height),
    ]
    overflow = any(ImageChops.invert(crop(candidate, box)).getbbox() for box in outside)
    sample = candidate.getpixel((round(350 * scale), round((height - header[3] - 2) * scale)))
    color_valid = all(abs(a - b) <= thresholds["sample_rgb_tolerance"]
                      for a, b in zip(sample, thresholds["header_background_rgb"], strict=True))
    failures = []
    for passed, label in [
        (dimensions_valid, "page dimensions"),
        (coverage >= thresholds["min_matched_word_ratio"], "word coverage"),
        (p95 is not None and p95 <= thresholds["max_word_displacement_p95_pt"], "word displacement"),
        (pixels <= thresholds["max_pixel_fraction"], "full page raster"),
        (not overflow, "ink outside page guard"),
        (color_valid, "header color"),
        *((fraction <= thresholds[f"max_{name}_fraction"], f"{name} raster")
          for name, fraction in critical.items()),
    ]:
        if not passed:
            failures.append(label)
    return {"matched_word_ratio": coverage, "matched_words": len(common),
            "word_displacement_p95_pt": p95, "pixel_fraction": pixels,
            "critical_pixel_fraction": critical, "header_background_rgb": sample,
            "ink_outside_guard": overflow, "failures": failures}


def compare_fixture(native, reference, fixture, thresholds):
    native_reader = PdfReader(io.BytesIO(native), strict=True)
    reference_reader = PdfReader(io.BytesIO(reference), strict=True)
    assert verify_embedded_fonts(native_reader) >= len(native_reader.pages)
    for data, reader in ((native, native_reader), (reference, reference_reader)):
        verify_pages([page.extract_text() for page in reader.pages], fixture)
        verify_pages(pdfium_pages(data), fixture)
    metrics = []
    with pdfium.PdfDocument(native) as n, pdfium.PdfDocument(reference) as r:
        assert len(n) == len(r) == thresholds["fixtures"][fixture.name]["pages"]
        for index in range(len(n)):
            a, b = n[index], r[index]
            try:
                metrics.append(dict(report_page(a, b, thresholds), page=index + 1))
            finally:
                a.close()
                b.close()
    return metrics


def visual_negative(fixture, reference, thresholds):
    source = fixture.html.read_text(encoding="utf-8")
    original = "#e6edf6"
    assert source.count(original) == 1
    modified = fixture.html.with_name(f"{fixture.name}-bad-header.html")
    modified.write_text(source.replace(original, "#ffffff"), encoding="utf-8")
    with pdfium.PdfDocument(render_native(modified)) as n, pdfium.PdfDocument(reference) as r:
        a, b = n[0], r[0]
        try:
            failures = report_page(a, b, thresholds)["failures"]
        finally:
            a.close()
            b.close()
    assert "header color" in failures and "header raster" in failures
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    thresholds = json.loads(THRESHOLDS.read_text())
    assert version("weasyprint") == thresholds["reference_version"]
    assert version("pypdfium2") == thresholds["pdfium_package_version"]
    assert version("pypdf") == thresholds["pypdf_version"]
    assert checked_font_manifest() == thresholds["font_manifest_sha256"]
    report = {"thresholds_sha256": hashlib.sha256(THRESHOLDS.read_bytes()).hexdigest(), "fixtures": {}}
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        corpus.generate(directory)
        env = reference_environment(directory)
        for fixture in corpus.load(directory):
            if fixture.name not in thresholds["fixtures"]:
                continue
            config = thresholds["fixtures"][fixture.name]
            html_hash = hashlib.sha256(fixture.html.read_bytes()).hexdigest()
            assert html_hash == config["html_sha256"]
            native = render_native(fixture.html)
            (args.output / f"{fixture.name}-native.pdf").write_bytes(native)
            ref_path = args.output / f"{fixture.name}-reference.pdf"
            subprocess.run([sys.executable, "-c", WEASY_RUNNER, fixture.html, ref_path],
                           env=env, check=True, capture_output=True, timeout=90)
            reference = ref_path.read_bytes()
            pages = compare_fixture(native, reference, fixture, thresholds)
            report["fixtures"][fixture.name] = {
                "html_sha256": html_hash,
                "reference_sha256": hashlib.sha256(reference).hexdigest(),
                "native_sha256": hashlib.sha256(native).hexdigest(),
                "pages_compared": len(pages), "pages": pages,
                "header_color_mutation_caught": visual_negative(fixture, reference, thresholds),
            }
    assert report["fixtures"].keys() == thresholds["fixtures"].keys()
    (args.output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    failed = [(name, row["page"], row["failures"]) for name, result in report["fixtures"].items()
              for row in result["pages"] if row["failures"]]
    if failed:
        raise SystemExit(f"{len(failed)} pages failed the long-table fidelity gate. First failures: {failed[:5]}")
    print(f"Compared {sum(row['pages_compared'] for row in report['fixtures'].values())} long-table pages")


if __name__ == "__main__":
    main()
