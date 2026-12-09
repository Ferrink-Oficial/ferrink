"""WPT print reftest runner and PDFium page-by-page image comparator."""

from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
from importlib import metadata
import json
import math
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import subprocess
import sys

from PIL import Image, ImageChops
import psutil
import pypdfium2 as pdfium

from .engines import check_pdf
from .performance import machine


SUPPORTED_RELATIONS = ("==",)
_CASE_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
_UNSUPPORTED_RE = re.compile(
    r"\[styles:unsupported_feature\]|unsupported_feature|pdf-worker:.*\bunsupported\b",
    re.IGNORECASE,
)


@dataclass(frozen=True)
class WptCase:
    case_id: str
    category: str
    relation: str
    test: Path
    reference: Path
    test_sha256: str
    reference_sha256: str


@dataclass(frozen=True)
class WptManifest:
    source_repo: str
    commit: str
    license: str
    cases: tuple[WptCase, ...]


def _resolve_within(root: Path, relative: str) -> Path:
    base = root.resolve()
    candidate = (base / relative).resolve()
    if not candidate.is_relative_to(base):
        raise ValueError(f"Invalid WPT manifest path outside manifest directory: {relative}")
    if not candidate.is_file():
        raise ValueError(f"Missing WPT manifest file: {relative}")
    return candidate


def _verify_sha256(path: Path, expected: str) -> None:
    actual = hashlib.sha256(path.read_bytes()).hexdigest()
    if actual != expected:
        raise ValueError(f"SHA-256 mismatch for {path.name}: expected {expected}, got {actual}")


def load_manifest(manifest_path: Path) -> WptManifest:
    """Load and validate a pinned WPT print reftest manifest, failing closed on bad paths or hashes."""
    manifest_path = Path(manifest_path)
    raw = json.loads(manifest_path.read_text(encoding="utf-8"))
    root = manifest_path.parent
    cases = []
    seen_ids = set()
    for item in raw.get("cases", []):
        case_id = item["id"]
        if (
            not isinstance(case_id, str)
            or not _CASE_ID_RE.fullmatch(case_id)
            or ".." in case_id
            or case_id in seen_ids
        ):
            raise ValueError(f"Invalid or duplicate WPT case id: {case_id!r}")
        seen_ids.add(case_id)
        relation = item.get("relation", "==")
        if relation not in SUPPORTED_RELATIONS:
            raise ValueError(f"Unsupported WPT relation {relation!r} for {case_id}")
        test_path = _resolve_within(root, item["test"])
        ref_path = _resolve_within(root, item["reference"])
        test_sha = item["test_sha256"]
        ref_sha = item["reference_sha256"]
        _verify_sha256(test_path, test_sha)
        _verify_sha256(ref_path, ref_sha)
        cases.append(
            WptCase(
                case_id=case_id,
                category=item["category"],
                relation=relation,
                test=test_path,
                reference=ref_path,
                test_sha256=test_sha,
                reference_sha256=ref_sha,
            )
        )
    if not cases:
        raise ValueError("WPT manifest contains no cases")
    return WptManifest(
        source_repo=raw["source_repo"],
        commit=raw["commit"],
        license=raw["license"],
        cases=tuple(cases),
    )


def classify_error(engine: str, message: str) -> str:
    """Distinguish explicit candidate unsupported-feature rejections from unexpected errors."""
    if engine == "candidate" and _UNSUPPORTED_RE.search(message):
        return "unsupported"
    return "error"


def render_candidate_once(candidate_cmd: str, html_path: Path, timeout: int) -> tuple[bytes | None, str | None]:
    """Run a single request against the candidate worker and capture stderr diagnostics on failure."""
    request = json.dumps({"path": str(html_path.resolve())}).encode("utf-8") + b"\n"
    try:
        completed = subprocess.run(
            shlex.split(candidate_cmd),
            input=request,
            capture_output=True,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return None, f"Timed out after {timeout}s"

    stderr_text = completed.stderr.decode("utf-8", errors="replace").strip()
    stdout = completed.stdout
    newline = stdout.find(b"\n")
    if newline <= 0:
        detail = stderr_text or f"exit code {completed.returncode} with invalid response header"
        return None, detail

    header = stdout[:newline].strip()
    if not header.isdigit():
        detail = stderr_text or f"Invalid candidate response header: {header!r}"
        return None, detail

    size = int(header)
    if not 5 <= size <= 256 * 1024 * 1024:
        detail = stderr_text or f"Invalid candidate response size: {size}"
        return None, detail

    pdf = stdout[newline + 1 : newline + 1 + size]
    if len(pdf) != size:
        detail = stderr_text or "Candidate returned an incomplete PDF"
        return None, detail

    try:
        check_pdf(pdf)
    except Exception as exc:
        detail = stderr_text or str(exc)
        return None, detail

    if completed.returncode != 0:
        detail = stderr_text or f"Candidate exited with status {completed.returncode}"
        return None, detail

    return pdf, None


def _kill_process_group(child: subprocess.Popen) -> None:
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


def render_isolated_one(
    engine: str,
    chromium_path: str | None,
    html_path: Path,
    target_path: Path,
    timeout: int,
) -> tuple[bytes | None, str | None]:
    """Render one HTML fixture in an isolated subprocess enforcing timeout."""
    command = [sys.executable, "-m", "pdfbench", "_render", engine]
    if chromium_path:
        command += ["--chromium", chromium_path]
    payload = json.dumps([[str(html_path), str(target_path)]])
    with subprocess.Popen(
        command,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=True,
    ) as child:
        try:
            _, stderr_text = child.communicate(input=payload, timeout=timeout)
        except subprocess.TimeoutExpired:
            _kill_process_group(child)
            child.communicate()
            return None, f"Timed out after {timeout}s"
        if child.returncode != 0:
            detail = (stderr_text or "").strip() or f"exit code {child.returncode}"
            return None, detail
    if not target_path.is_file():
        return None, "renderer exited without producing output PDF"
    pdf = target_path.read_bytes()
    try:
        check_pdf(pdf)
    except Exception as exc:
        return None, str(exc)
    return pdf, None


def _raster_difference(left: Image.Image, right: Image.Image, pixel_delta: int) -> float:
    size = max(left.width, right.width), max(left.height, right.height)
    canvases = []
    for image in (left, right):
        canvas = Image.new("RGB", size, "white")
        canvas.paste(image, (0, 0))
        canvases.append(canvas)
    red, green, blue = ImageChops.difference(*canvases).split()
    peak = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return sum(peak.histogram()[pixel_delta + 1 :]) / (peak.width * peak.height)


def compare_pdfs_pdfium(
    test_pdf: bytes,
    ref_pdf: bytes,
    dpi: int,
    pixel_delta: int,
    max_pixel_fraction: float,
    relation: str = "==",
) -> dict:
    """Compare two PDFs page-by-page using PDFium page geometry and rasterized pixel deltas."""
    if relation not in SUPPORTED_RELATIONS:
        raise ValueError(f"Unsupported WPT relation: {relation}")

    scale = dpi / 72.0
    test_doc = pdfium.PdfDocument(test_pdf)
    ref_doc = pdfium.PdfDocument(ref_pdf)
    try:
        test_pages = len(test_doc)
        ref_pages = len(ref_doc)
        same_page_count = test_pages == ref_pages
        same_page_size = same_page_count
        page_diffs = []
        if same_page_count:
            for index in range(test_pages):
                test_page = test_doc[index]
                ref_page = ref_doc[index]
                try:
                    t_size = test_page.get_size()
                    r_size = ref_page.get_size()
                    if math.dist(t_size, r_size) > 1.0:
                        same_page_size = False
                    test_bitmap = test_page.render(scale=scale)
                    ref_bitmap = ref_page.render(scale=scale)
                    try:
                        test_img = test_bitmap.to_pil().convert("RGB")
                        ref_img = ref_bitmap.to_pil().convert("RGB")
                    finally:
                        test_bitmap.close()
                        ref_bitmap.close()
                    page_diffs.append(_raster_difference(test_img, ref_img, pixel_delta))
                finally:
                    test_page.close()
                    ref_page.close()
    finally:
        test_doc.close()
        ref_doc.close()

    max_diff = max(page_diffs) if page_diffs else None
    matched = (
        same_page_count
        and test_pages > 0
        and same_page_size
        and max_diff is not None
        and max_diff <= max_pixel_fraction
    )
    return {
        "test_pages": test_pages,
        "ref_pages": ref_pages,
        "same_page_count": same_page_count,
        "same_page_size_within_1pt": same_page_size,
        "max_changed_pixel_fraction": max_diff,
        "page_diffs": page_diffs,
        "matched": matched,
    }


def _select_cases(manifest: WptManifest, options: dict) -> list[WptCase]:
    requested_cases = set(options.get("case") or [])
    known_cases = {case.case_id for case in manifest.cases}
    unknown_cases = requested_cases - known_cases
    if unknown_cases:
        raise ValueError(f"Unknown WPT case(s): {', '.join(sorted(unknown_cases))}")
    requested_categories = set(options.get("category") or [])
    selected = [
        case
        for case in manifest.cases
        if (not requested_cases or case.case_id in requested_cases)
        and (not requested_categories or case.category in requested_categories)
    ]
    if not selected:
        raise ValueError("No WPT cases match the selection")
    return selected


def _write_summary(output: Path, manifest: WptManifest, summary: dict, results: list[dict]) -> None:
    lines = [
        "# WPT Print Reftest Report",
        "",
        f"- Source: `{manifest.source_repo}` (`{manifest.commit}`)",
        f"- License: `{manifest.license}`",
        "",
        "## Summary by engine",
        "",
        "| Engine | Total | Pass | Visual Diff | Unsupported | Error |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for engine, counts in summary.items():
        lines.append(
            f"| {engine} | {counts['total']} | {counts['pass']} | "
            f"{counts['visual_diff']} | {counts['unsupported']} | {counts['error']} |"
        )
    lines.extend([
        "",
        "## Per-case results",
        "",
        "| Case | Category | Engine | Status | Pages (test/ref) | Max pixel diff | Reason |",
        "|---|---|---|---|---|---:|---|",
    ])
    for row in results:
        pages = (
            f"{row['test_pages']}/{row['ref_pages']}"
            if row["test_pages"] is not None and row["ref_pages"] is not None
            else "-"
        )
        diff = (
            f"{row['max_changed_pixel_fraction']:.4f}"
            if row["max_changed_pixel_fraction"] is not None
            else "-"
        )
        reason = " ".join((row["reason"] or "").split()).replace("|", "\\|")
        lines.append(
            f"| {row['id']} | {row['category']} | {row['engine']} | {row['status']} | "
            f"{pages} | {diff} | {reason} |"
        )
    (output / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


def _safe_artifact_path(engine_dir: Path, filename: str) -> Path:
    base = engine_dir.resolve()
    target = (base / filename).resolve()
    if not target.is_relative_to(base):
        raise ValueError(f"Output path escapes engine directory: {filename}")
    return target


def run_wpt(manifest_path: Path, engines: list[str], options: dict, output: Path) -> bool:
    """Execute pinned WPT print reftests and emit wpt-results.json and summary.md."""
    manifest = load_manifest(manifest_path)
    cases = _select_cases(manifest, options)
    output = Path(output)
    output.mkdir(parents=True, exist_ok=True)

    dpi = options.get("dpi", 72)
    pixel_delta = options.get("pixel_delta", 24)
    max_pixel_fraction = options.get("max_pixel_fraction", 0.005)
    timeout = options.get("timeout", 180)
    candidate_cmd = options.get("candidate")
    chromium_path = options.get("chromium")

    results = []
    summary = {}
    has_unexpected_error = False

    for engine in engines:
        engine_dir = output / engine
        engine_dir.mkdir(parents=True, exist_ok=True)
        counts = {"total": len(cases), "pass": 0, "visual_diff": 0, "unsupported": 0, "error": 0}

        for case in cases:
            test_path = _safe_artifact_path(engine_dir, f"{case.case_id}-test.pdf")
            ref_path = _safe_artifact_path(engine_dir, f"{case.case_id}-ref.pdf")
            test_pdf = ref_pdf = None
            err = None

            if engine == "candidate":
                test_pdf, test_err = render_candidate_once(candidate_cmd, case.test, timeout)
                if test_err is not None:
                    err = f"test render failed: {test_err}"
                else:
                    ref_pdf, ref_err = render_candidate_once(candidate_cmd, case.reference, timeout)
                    if ref_err is not None:
                        err = f"reference render failed: {ref_err}"
                if test_pdf is not None:
                    test_path.write_bytes(test_pdf)
                if ref_pdf is not None:
                    ref_path.write_bytes(ref_pdf)
            else:
                test_pdf, test_err = render_isolated_one(engine, chromium_path, case.test, test_path, timeout)
                if test_err is not None:
                    err = f"test render failed: {test_err}"
                else:
                    ref_pdf, ref_err = render_isolated_one(engine, chromium_path, case.reference, ref_path, timeout)
                    if ref_err is not None:
                        err = f"reference render failed: {ref_err}"

            row = _record_case(
                case, engine, test_pdf, ref_pdf, err,
                dpi, pixel_delta, max_pixel_fraction,
            )
            counts[row["status"]] += 1
            if row["status"] == "error":
                has_unexpected_error = True
            results.append(row)

        summary[engine] = counts

    versions = {}
    for pkg in ("WeasyPrint", "playwright", "Pillow", "pypdf", "pypdfium2", "psutil"):
        try:
            versions[pkg] = metadata.version(pkg)
        except metadata.PackageNotFoundError:
            pass
    executable = chromium_path or shutil.which("chromium") or shutil.which("google-chrome")
    if executable and "chromium" in engines:
        versions["Chromium"] = subprocess.check_output([executable, "--version"], text=True, timeout=10).strip()

    payload = {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "machine": machine(),
        "python": sys.version.split()[0],
        "wpt_repo": manifest.source_repo,
        "wpt_commit": manifest.commit,
        "license": manifest.license,
        "versions": versions,
        "options": {
            "engines": list(engines),
            "candidate": candidate_cmd,
            "chromium": chromium_path,
            "case": options.get("case"),
            "category": options.get("category"),
            "dpi": dpi,
            "pixel_delta": pixel_delta,
            "max_pixel_fraction": max_pixel_fraction,
            "timeout": timeout,
        },
        "summary": summary,
        "results": results,
    }
    (output / "wpt-results.json").write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    _write_summary(output, manifest, summary, results)
    return has_unexpected_error


def _record_case(
    case: WptCase,
    engine: str,
    test_pdf: bytes | None,
    ref_pdf: bytes | None,
    err: str | None,
    dpi: int,
    pixel_delta: int,
    max_pixel_fraction: float,
) -> dict:
    base = {
        "id": case.case_id,
        "category": case.category,
        "engine": engine,
        "relation": case.relation,
        "test_sha256": case.test_sha256,
        "reference_sha256": case.reference_sha256,
    }
    if err is not None:
        status = classify_error(engine, err)
        return {
            **base,
            "status": status,
            "reason": err,
            "test_pages": None,
            "ref_pages": None,
            "same_page_count": None,
            "same_page_size_within_1pt": None,
            "max_changed_pixel_fraction": None,
            "page_diffs": [],
        }

    try:
        comparison = compare_pdfs_pdfium(
            test_pdf, ref_pdf, dpi, pixel_delta, max_pixel_fraction, case.relation
        )
    except Exception as exc:
        return {
            **base,
            "status": "error",
            "reason": f"comparison failed: {exc}",
            "test_pages": None,
            "ref_pages": None,
            "same_page_count": None,
            "same_page_size_within_1pt": None,
            "max_changed_pixel_fraction": None,
            "page_diffs": [],
        }

    if comparison["matched"]:
        status = "pass"
        reason = None
    else:
        status = "visual_diff"
        if not comparison["same_page_count"]:
            reason = f"page count mismatch ({comparison['test_pages']} vs {comparison['ref_pages']})"
        elif comparison["test_pages"] == 0:
            reason = "0-page PDF"
        elif not comparison["same_page_size_within_1pt"]:
            reason = "page size mismatch (> 1pt)"
        else:
            reason = (
                f"max pixel diff {comparison['max_changed_pixel_fraction']:.4f} "
                f"exceeds {max_pixel_fraction:.4f}"
            )

    return {
        **base,
        "status": status,
        "reason": reason,
        **comparison,
    }
