"""Semantic checks and differential PDF comparisons with Poppler."""

from collections import Counter
from dataclasses import dataclass
import json
import math
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import unicodedata
import xml.etree.ElementTree as ET

from PIL import Image, ImageChops
import psutil

from .engines import check_pdf, read_html, renderer
from .performance import percentile


def normalize(text):
    return " ".join(unicodedata.normalize("NFKC", text).split())


@dataclass
class Page:
    size: tuple[float, float]
    text: str
    positions: dict


def analyze(path):
    box_data = subprocess.check_output(["pdftotext", "-bbox-layout", str(path), "-"], timeout=60)
    root = ET.fromstring(box_data)
    plain_text = subprocess.check_output(["pdftotext", "-layout", str(path), "-"], timeout=60)
    raw_pages = plain_text.decode("utf-8").split("\f")
    pages = []
    for index, node in enumerate(root.findall(".//{*}page")):
        positions = {}
        occurrences = Counter()
        for word in node.findall(".//{*}word"):
            text = normalize(word.text or "")
            occurrences[text] += 1
            key = (text, occurrences[text])
            positions[key] = float(word.attrib["xMin"]), float(word.attrib["yMin"])
        pages.append(Page(
            (float(node.attrib["width"]), float(node.attrib["height"])),
            normalize(raw_pages[index]),
            positions,
        ))
    return pages


def semantic_errors(fixture, pages):
    errors = []
    count = len(pages)
    if count < fixture.min_pages or (fixture.max_pages is not None and count > fixture.max_pages):
        errors.append(f"Page count {count} outside [{fixture.min_pages}, {fixture.max_pages}]")
    full = " ".join(page.text for page in pages)
    for text in fixture.required_text:
        if normalize(text) not in full:
            errors.append(f"Missing text {text!r}")
    if fixture.ordered_ids:
        id_set = set(fixture.ordered_ids)
        found = [word for word in full.split() if word in id_set]
        if found != list(fixture.ordered_ids):
            errors.append(f"Missing, duplicated or reordered IDs ({len(found)} extracted)")
    for index, page in enumerate(pages, 1):
        if fixture.repeated_text and normalize(fixture.repeated_text) not in page.text:
            errors.append(f"Missing repeated text on page {index}")
        if fixture.page_counter and not re.search(rf"\bPAG {index} / {count}\b", page.text):
            errors.append(f"Invalid page counter on page {index}")
    return errors


def rasters(pdf, directory, dpi):
    prefix = directory / pdf.parent.name
    subprocess.run(["pdftoppm", "-r", str(dpi), "-png", str(pdf), str(prefix)],
                   check=True, timeout=120, stdout=subprocess.DEVNULL)
    return sorted(directory.glob(f"{prefix.name}-*.png"),
                  key=lambda path: int(path.stem.rsplit("-", 1)[1]))


def page_difference(left, right, threshold):
    with Image.open(left) as before, Image.open(right) as after:
        # Poppler can round A4 to rasters one pixel apart. Keep coordinates
        # aligned and pad with the page background instead of scaling content.
        size = max(before.width, after.width), max(before.height, after.height)
        canvases = []
        for image in (before, after):
            canvas = Image.new("RGB", size, "white")
            canvas.paste(image.convert("RGB"), (0, 0))
            canvases.append(canvas)
        red, green, blue = ImageChops.difference(*canvases).split()
        peak = ImageChops.lighter(ImageChops.lighter(red, green), blue)
        return sum(peak.histogram()[threshold + 1:]) / (peak.width * peak.height)


def compare(reference, candidate, reference_pdf, candidate_pdf, dpi, threshold):
    distances = []
    shared = total = 0
    for left, right in zip(reference, candidate):
        common = left.positions.keys() & right.positions.keys()
        shared += len(common)
        total += len(left.positions.keys() | right.positions.keys())
        distances.extend(math.dist(left.positions[key], right.positions[key]) for key in common)
    equal_count = len(reference) == len(candidate)
    equal_size = equal_count and all(
        math.dist(left.size, right.size) <= 1 for left, right in zip(reference, candidate)
    )
    result = {
        "same_page_count": equal_count,
        "same_page_size_within_1pt": equal_size,
        "same_text_by_page": equal_count and [p.text for p in reference] == [p.text for p in candidate],
        "matched_word_positions_ratio": shared / total if total else None,
        "word_position_displacement_p95_pt": percentile(distances, .95) if distances else None,
        "visual_changed_fraction_max": None,
    }
    if equal_count and dpi:
        with tempfile.TemporaryDirectory() as tmp:
            left = rasters(reference_pdf, Path(tmp), dpi)
            right = rasters(candidate_pdf, Path(tmp), dpi)
            if len(left) != len(reference) or len(right) != len(candidate):
                raise ValueError("Poppler raster page count differs from extracted page count")
            result["visual_changed_fraction_max"] = max(
                page_difference(a, b, threshold) for a, b in zip(left, right)
            )
    return result


def render_manifest(engine, chromium, candidate, manifest):
    with renderer(engine, candidate, chromium) as render:
        for source, target in manifest:
            source = Path(source)
            pdf = render(source, read_html(source))
            check_pdf(pdf)
            target = Path(target)
            with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as handle:
                temporary = Path(handle.name)
                try:
                    handle.write(pdf)
                    handle.close()
                    temporary.replace(target)
                finally:
                    temporary.unlink(missing_ok=True)


def render_isolated(command, sources, timeout):
    with tempfile.TemporaryFile() as diagnostics, subprocess.Popen(
        command, stdin=subprocess.PIPE, stderr=diagnostics, text=True, start_new_session=True
    ) as child:
        try:
            child.communicate(input=json.dumps(sources), timeout=timeout)
        except (subprocess.TimeoutExpired, KeyboardInterrupt):
            try:
                descendants = psutil.Process(child.pid).children(recursive=True)
            except psutil.NoSuchProcess:
                descendants = []
            for process in reversed(descendants):
                try:
                    process.kill()
                except psutil.NoSuchProcess:
                    pass
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            raise
        if child.returncode:
            size = diagnostics.seek(0, os.SEEK_END)
            diagnostics.seek(max(0, size - 4096))
            detail = diagnostics.read().decode("utf-8", errors="replace").strip()
            raise subprocess.CalledProcessError(child.returncode, command, stderr=detail)


def verify(fixtures, engines, options, output, *, evidence=None):
    """Report every engine/fixture outcome, including isolated failures."""
    if evidence is not None and (not isinstance(evidence, dict) or set(evidence) & {"reference", "options", "results"}):
        raise ValueError("evidence must be a mapping without reserved report keys")
    reference_engine = options["reference"]
    pdfs, render_errors = {}, {}
    for engine in engines:
        directory = output / engine
        directory.mkdir(parents=True, exist_ok=True)
        sources = [(str(fixture.html), str(directory / f"{fixture.name}.pdf")) for fixture in fixtures]
        # A previous run must never be mistaken for this run's output.
        for _, target in sources:
            Path(target).unlink(missing_ok=True)
        command = [sys.executable, "-m", "pdfbench", "_render", engine]
        if options["chromium"]:
            command += ["--chromium", options["chromium"]]
        if options["candidate"]:
            command += ["--candidate", options["candidate"]]
        try:
            render_isolated(command, sources, options["timeout"])
        except (subprocess.TimeoutExpired, subprocess.CalledProcessError, OSError):
            # A worker may fail partway through a batch. Retry only missing
            # outputs individually so later fixtures still receive an outcome.
            pass
        for fixture, source in zip(fixtures, sources):
            target = Path(source[1])
            if not target.is_file():
                try:
                    render_isolated(command, [source], options["timeout"])
                except subprocess.TimeoutExpired:
                    render_errors[engine, fixture.name] = "Render timeout"
                except (subprocess.CalledProcessError, OSError) as error:
                    detail = getattr(error, "stderr", None) or str(error)
                    render_errors[engine, fixture.name] = f"Render error: {detail}"
                else:
                    if not target.is_file():
                        render_errors[engine, fixture.name] = "Render error: output missing"
                if (engine, fixture.name) in render_errors:
                    target.unlink(missing_ok=True)
        pdfs[engine] = {fixture.name: directory / f"{fixture.name}.pdf" for fixture in fixtures}

    report = []
    failed = False
    for fixture in fixtures:
        analyses = {}
        for engine in engines:
            pdf = pdfs[engine][fixture.name]
            error = render_errors.get((engine, fixture.name))
            if error:
                analyses[engine] = (None, [error])
                continue
            try:
                pages = analyze(pdf)
                errors = semantic_errors(fixture, pages)
            except Exception as error:
                analyses[engine] = (None, [f"Analysis error: {error}"])
            else:
                analyses[engine] = (pages, errors)
        reference_pdf = pdfs.get(reference_engine, {}).get(fixture.name)
        reference = analyses.get(reference_engine, (None, []))[0]
        for engine in engines:
            pdf = pdfs[engine][fixture.name]
            pages, errors = analyses[engine]
            differential = None
            if engine != reference_engine:
                if reference is None:
                    errors.append("Missing or unanalyzable reference")
                elif pages is not None:
                    try:
                        differential = compare(reference, pages, reference_pdf, pdf, options["dpi"], options["pixel_delta"])
                        if options["strict"]:
                            if not all(differential[key] for key in (
                                "same_page_count", "same_page_size_within_1pt", "same_text_by_page"
                            )):
                                errors.append("Pagination, page size or page text differs from reference")
                            has_words = any(page.positions for page in reference + pages)
                            coverage = differential["matched_word_positions_ratio"]
                            displacement = differential["word_position_displacement_p95_pt"]
                            if has_words and (coverage is None or not math.isfinite(coverage) or coverage < options.get("min_word_coverage", 1.0)):
                                errors.append("Word position coverage is incomplete")
                            if has_words and (displacement is None or not math.isfinite(displacement)):
                                errors.append("Word position displacement is unavailable")
                            elif displacement is not None and (not math.isfinite(displacement) or displacement > options["max_displacement_pt"]):
                                errors.append("Word positions exceed tolerance")
                            changed = differential["visual_changed_fraction_max"]
                            if options["dpi"] and (changed is None or not math.isfinite(changed)):
                                errors.append("Raster difference is unavailable")
                            elif changed is not None and (not math.isfinite(changed) or changed > options["max_pixel_fraction"]):
                                errors.append("Raster difference exceeds tolerance")
                    except Exception as error:
                        errors.append(f"Analysis error: {error}")
            size = pdf.stat().st_size if pdf.is_file() else None
            report.append(dict(engine=engine, fixture=fixture.name, pages=len(pages) if pages is not None else None,
                               bytes=size, errors=errors, differential=differential))
            failed |= bool(errors)
            count = str(len(pages)) if pages is not None else "?"
            print(f"{engine:12} {fixture.name:16} {count:>3} p.  {', '.join(errors) or 'OK'}", flush=True)
    (output / "fidelity.json").write_text(
        json.dumps({**(evidence or {}), "reference": reference_engine, "options": options, "results": report},
                   ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    return failed
