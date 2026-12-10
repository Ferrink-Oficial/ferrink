"""Record isolated render times and semantic audit results for M3 tables."""
import argparse
from collections import defaultdict
from dataclasses import replace
from decimal import Decimal, InvalidOperation
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import tempfile
from xml.sax.saxutils import escape

from pypdf.errors import PyPdfError

import sys as _sys
from pathlib import Path as _Path
_repo_root = _Path(__file__).resolve().parents[1]
if str(_repo_root) not in _sys.path:
    _sys.path.insert(0, str(_repo_root))

from tests.fidelity.invoice import ROOT, PdfReader, corpus, pdfium, weasyprint
from bench.pdf_size import stored_pdf_bytes
from tests.fidelity.table import pdfium_pages, verify_pages


EXAMPLE = ROOT / "target/release/examples/profile_render"
MODES = ("native-cached", "native-uncached", "weasyprint")
SEED = 51687
REPETITIONS = 15
TIMEOUT_SECONDS = 90

# Both programs time file loading plus isolated rendering and exclude PDF writes,
# process startup, and the independent reader audit.
WEASY_RUNNER = """
import sys
import time
from pathlib import Path
from weasyprint import HTML
from weasyprint.text.fonts import FontConfiguration
from weasyprint.urls import FatalURLFetchingError

def deny(url):
    raise FatalURLFetchingError(f"Unexpected external resource: {url}")

fonts = FontConfiguration()
start = time.perf_counter_ns()
pdf = HTML(filename=sys.argv[1], url_fetcher=deny).write_pdf(font_config=fonts)
elapsed = time.perf_counter_ns() - start
Path(sys.argv[2]).write_bytes(pdf)
print(f"total_ns\\t{elapsed}")
"""


def checked_font_manifest():
    path = ROOT / "assets/fonts/MANIFEST.json"
    content = path.read_bytes()
    for entry in json.loads(content)["fonts"]:
        font = path.parent / entry["file"]
        if hashlib.sha256(font.read_bytes()).hexdigest() != entry["sha256"]:
            raise ValueError(f"font asset does not match the manifest: {font.name}")
    return hashlib.sha256(content).hexdigest()


def reference_environment(directory):
    fonts = directory / "fonts.conf"
    fonts.write_text(
        '<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">'
        f'<fontconfig><dir>{escape(str(ROOT / "assets/fonts"))}</dir>'
        f'<cachedir>{escape(str(directory / "font-cache"))}</cachedir></fontconfig>',
        encoding="utf-8",
    )
    return dict(os.environ, FONTCONFIG_FILE=str(fonts), TZ="UTC", LC_ALL="C.UTF-8",
               PYTHONHASHSEED="0", SOURCE_DATE_EPOCH="1767225600")


def parse_metrics(output, native):
    required = {"total_ns"}
    if native:
        required.update({
            "parsing_ns", "normalization_ns", "styles_ns", "layout_ns",
            "fragmentation_ns", "drawing_ns", "serialization_ns", "text_ns",
            "width_requests", "width_cache_hits", "width_shapes",
        })
    metrics = {}
    for line in output.splitlines():
        key, raw = line.split("\t", 1)
        if key in metrics:
            raise ValueError(f"duplicate metric {key}")
        metrics[key] = int(raw)
    if not required.issubset(metrics) or metrics["total_ns"] <= 0 or min(metrics.values()) < 0:
        raise ValueError("invalid or missing rendering measurements")
    if native and (
        metrics["width_requests"] != metrics["width_cache_hits"] + metrics["width_shapes"]
        or metrics["layout_ns"] < metrics["text_ns"]
    ):
        raise ValueError("inconsistent rendering measurements")
    return metrics


def parse_resources(raw):
    """Parse GNU time CPU seconds and peak RSS KiB for the whole process."""
    parts = raw.strip().split("\t")
    if len(parts) != 3:
        raise ValueError("missing process resource measurements")
    try:
        user, system = (Decimal(value) for value in parts[:2])
        rss = int(parts[2])
        if not user.is_finite() or not system.is_finite() or min(user, system, rss) < 0:
            raise ValueError("invalid process resource measurements")
        return {"user_ns": int(user * 1_000_000_000),
                "system_ns": int(system * 1_000_000_000), "peak_rss_bytes": rss * 1024}
    except (InvalidOperation, OverflowError) as error:
        raise ValueError("invalid process resource measurements") from error


def percentile(values, fraction):
    """Linear interpolation at (n - 1) * fraction, including singleton samples."""
    values = sorted(values)
    position = (len(values) - 1) * fraction
    lower = int(position)
    upper = min(lower + 1, len(values) - 1)
    return values[lower] + (values[upper] - values[lower]) * (position - lower)


def attempt(mode, fixture, output, env):
    if mode == "weasyprint":
        command = [sys.executable, "-c", WEASY_RUNNER, str(fixture.html), str(output)]
    else:
        command = [EXAMPLE, mode.removeprefix("native-"), fixture.html, output]
    record = {"mode": mode, "fixture": fixture.name, "rows": len(fixture.ordered_ids)}
    try:
        # GNU time covers startup, PDF writing and child processes, unlike total_ns.
        with tempfile.TemporaryDirectory() as temp:
            resource_file = Path(temp) / "resources"
            command = ["/usr/bin/time", "-f", "%U\t%S\t%M", "-o", str(resource_file),
                       "/usr/bin/timeout", "--kill-after=1", str(TIMEOUT_SECONDS), *command]
            result = subprocess.run(command, env=env, capture_output=True, text=True,
                                    timeout=TIMEOUT_SECONDS + 5)
            if result.returncode == 124:
                record["result"] = "timeout"
                return record
            if result.returncode:
                raise ValueError(f"exit {result.returncode}: {result.stderr.strip()}")
            record["process_resources"] = parse_resources(resource_file.read_text())
        record["metrics"] = parse_metrics(result.stdout, native=mode.startswith("native-"))
        data = output.read_bytes()
        record["pdf_bytes"] = len(data)
        record["pdf_sha256"] = hashlib.sha256(data).hexdigest()
        reader = PdfReader(io.BytesIO(data), strict=True)
        record["pdf_size_breakdown"] = stored_pdf_bytes(reader, len(data))
        text = [page.extract_text() for page in reader.pages]
        other = pdfium_pages(data)
        if len(text) != len(other):
            raise ValueError("PDF readers disagree on the page count")
        record["pages"] = len(text)
        verify_pages(text, fixture)
        verify_pages(other, fixture)
        record["result"] = "semantic-pass"
    except subprocess.TimeoutExpired:
        record.update(result="timeout")
    except (AssertionError, ValueError, KeyError, OSError, PyPdfError, pdfium.PdfiumError) as error:
        record.update(result="failure", error=str(error))
    return record


def summarize(attempts):
    groups = defaultdict(list)
    for row in attempts:
        groups[row["fixture"], row["mode"]].append(row)
    summaries = []
    for (fixture, mode), records in sorted(groups.items()):
        metric_samples = defaultdict(list)
        valid = [record for record in records if record["result"] == "semantic-pass"]
        for record in valid:
            for key, value in record["metrics"].items():
                metric_samples[key].append(value)
        summaries.append({
            "fixture": fixture,
            "mode": mode,
            "attempts": len(records),
            "semantic_passes": len(valid),
            "timeouts": sum(record["result"] == "timeout" for record in records),
            "native_or_reference_failures": len(records) - len(valid),
            "median_metrics_of_semantic_passes": {
                key: statistics.median(values) for key, values in sorted(metric_samples.items())
            },
            "total_ns_distribution_of_semantic_passes": (
                {"sample_count": len(valid),
                 "p50": percentile(metric_samples["total_ns"], 0.50),
                 "p95": percentile(metric_samples["total_ns"], 0.95),
                 "p99": percentile(metric_samples["total_ns"], 0.99),
                 "iqr": percentile(metric_samples["total_ns"], 0.75)
                        - percentile(metric_samples["total_ns"], 0.25)} if valid else None
            ),
        })
    return summaries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--repetitions", type=int, default=REPETITIONS)
    args = parser.parse_args()
    if args.repetitions < 1:
        parser.error("--repetitions must be positive")
    if not all(Path(path).is_file() for path in ("/usr/bin/time", "/usr/bin/timeout")):
        parser.error("GNU /usr/bin/time and /usr/bin/timeout are required")
    if not EXAMPLE.is_file():
        parser.error("build profile_render in release mode before running")
    font_digest = checked_font_manifest()
    attempts = []
    randomizer = random.Random(SEED)
    with tempfile.TemporaryDirectory() as temp:
        directory = Path(temp)
        corpus.generate(directory)
        by_name = {fixture.name: fixture for fixture in corpus.load(directory)}
        fixtures = [by_name[name] for name in ("invoice", "table-240", "table-1200")]
        content, ids = corpus.table(2400, varied=True)
        larger = directory / "table-2400.html"
        larger.write_text(corpus.document("Large synthetic table", content), encoding="utf-8")
        fixtures.append(replace(fixtures[-1], name="table-2400", html=larger, ordered_ids=tuple(ids)))

        env = reference_environment(directory)
        hashes = {}
        for round_number in range(1, args.repetitions + 1):
            order = list(fixtures)
            randomizer.shuffle(order)
            for fixture in order:
                hashes[fixture.name] = hashlib.sha256(fixture.html.read_bytes()).hexdigest()
                modes = list(MODES)
                randomizer.shuffle(modes)
                for mode in modes:
                    pdf = directory / f"{fixture.name}-{mode}-{round_number}.pdf"
                    record = attempt(mode, fixture, pdf, env)
                    attempts.append(dict(record, round=round_number))
                    print(f"{round_number} {fixture.name} {mode} {record['result']}", flush=True)

    identical = {}
    for fixture in fixtures:
        native = [row for row in attempts if row["fixture"] == fixture.name
                  and row["mode"].startswith("native-")]
        identical[fixture.name] = all(row["result"] == "semantic-pass" for row in native) and len({
            row.get("pdf_sha256") for row in native
        }) == 1
    report = {
        "method": "isolated serial renders, paired randomized order, full semantic audit outside timing",
        "reference_comparison": "WeasyPrint comparison covers total render time and whole-process resources. No visual equivalence or cost claim.",
        "seed": SEED,
        "repetitions": args.repetitions,
        "resource_measurement": "GNU time: whole cold process including startup and PDF writes; CPU precision 0.01 s; peak RSS in KiB converted to bytes. Not cgroup memory.",
        "distribution_method": "Linear interpolation at (n-1)*p over semantic passes only; failures remain in attempt counts. Small samples do not establish tail latency.",
        "timeout_seconds": TIMEOUT_SECONDS,
        "platform": platform.platform(),
        "available_logical_cpus": len(os.sched_getaffinity(0)),
        "python": sys.version,
        "rust": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "weasyprint": weasyprint.__version__,
        "example_sha256": hashlib.sha256(EXAMPLE.read_bytes()).hexdigest(),
        "font_manifest_sha256": font_digest,
        "input_sha256": hashes,
        "native_cache_preserved_pdf_bytes": identical,
        "summary": summarize(attempts),
        "attempts": attempts,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if not all(identical.values()) or any(row["result"] != "semantic-pass" for row in attempts):
        raise SystemExit("At least one render audit failed. See the benchmark report.")


if __name__ == "__main__":
    main()
