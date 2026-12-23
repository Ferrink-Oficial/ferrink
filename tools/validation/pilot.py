"""Controlled M6 real-corpus pilot, observability/PII check, and separate fidelity audit.

Exercises all 6 templates in `tests/corpus/real/catalog.json` plus the 4 deterministic
fixtures from `tests/determinism_privacy_validation.py` through real `pdf-worker --session`
subprocesses against `release/slo-policy.json`:

1. Verifies CycloneDX 1.5 SBOM and SHA-256 provenance manifest (+ negative tamper check).
2. Runs shadow mode, staged canary steps (10%, 50%, 100%) on the real-corpus + deterministic
   workload, and fault-injected automatic rollback (`--max-pdf-bytes 10`) with 100% recovery.
3. Verifies sanitized JSON logs (`trace_id`, `span_id`, `job_id`, hashed `tenant_hash`),
   JSON + Prometheus metrics, and zero PII/secret leaks on injected error paths.
4. Separately validates textual (`pypdf` strict + `pypdfium2`), structural
   (`ferrink validate --iso32000 --json` + `qpdf --check`), and visual (WeasyPrint 70.0
   150 DPI pixel diff fraction, delta=16) fidelity — explicitly distinguishing SHA-256
   byte-parity from document fidelity.

Usage:
    python3 tools/validation/pilot.py --output /tmp/pilot-report.json
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import io
import json
import math
import os
import random
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unicodedata
from pathlib import Path
from typing import Any

from PIL import Image, ImageChops
from pypdf import PdfReader
import pypdfium2 as pdfium
import weasyprint

REPO_ROOT = Path(__file__).resolve().parents[2]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from bench.release import (  # noqa: E402
    generate_manifest,
    generate_sbom,
    sha256_file,
    verify_manifest,
)
from tests.determinism_privacy_validation import DETERMINISTIC_FIXTURES  # noqa: E402

DEFAULT_WORKER = REPO_ROOT / "target" / "release" / "pdf-worker"
DEFAULT_CLI = REPO_ROOT / "target" / "release" / "ferrink"
DEFAULT_CATALOG = REPO_ROOT / "tests" / "corpus" / "real" / "catalog.json"
DEFAULT_SLO_POLICY = REPO_ROOT / "release" / "slo-policy.json"
DEFAULT_REAL_DIR = REPO_ROOT / "tests" / "corpus" / "real"
DEFAULT_MAX_VISUAL_DIFF = 0.05


def _normalize_text(text: str) -> str:
    return " ".join(unicodedata.normalize("NFKC", text).split())


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _p95_ms(values: list[float]) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    idx = min(len(ordered) - 1, max(0, math.ceil(0.95 * len(ordered)) - 1))
    return round(ordered[idx], 3)


def _latency_class(category: str) -> str:
    if category in ("long", "invoice"):
        return "long"
    if category in ("graphical", "labels"):
        return "graphical"
    return "short"


def _raster_diff_fraction(img_a: Image.Image, img_b: Image.Image, delta: int = 16) -> float:
    size = max(img_a.width, img_b.width), max(img_a.height, img_b.height)
    ca = Image.new("RGB", size, "white")
    cb = Image.new("RGB", size, "white")
    ca.paste(img_a.convert("RGB"), (0, 0))
    cb.paste(img_b.convert("RGB"), (0, 0))
    r, g, b = ImageChops.difference(ca, cb).split()
    peak = ImageChops.lighter(ImageChops.lighter(r, g), b)
    return sum(peak.histogram()[delta + 1 :]) / (peak.width * peak.height)


def _render_pdf_pages_pil(pdf_bytes: bytes, dpi: int = 150) -> list[Image.Image]:
    scale = dpi / 72.0
    doc = pdfium.PdfDocument(pdf_bytes)
    try:
        return [doc[i].render(scale=scale).to_pil().copy() for i in range(len(doc))]
    finally:
        doc.close()


def _kill_group(proc: subprocess.Popen[bytes]) -> None:
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError, OSError):
        try:
            proc.kill()
        except OSError:
            pass


def run_session_jobs(
    worker_cmd: list[str],
    jobs: list[dict[str, Any]],
    *,
    deadline_s: float = 120.0,
) -> tuple[list[dict[str, Any]], list[bytes | None], str]:
    """Runs a sequence of session render frames against a real `pdf-worker --session` process."""
    proc = subprocess.Popen(
        worker_cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
        start_new_session=True,
    )
    assert proc.stdin is not None and proc.stdout is not None and proc.stderr is not None

    deadline = time.monotonic() + deadline_s
    buf = bytearray()
    eof = False

    def fill() -> bool:
        nonlocal eof
        if eof:
            return False
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            _kill_group(proc)
            raise TimeoutError("timed out waiting for pdf-worker session output")
        ready, _, _ = select.select([proc.stdout.fileno()], [], [], remaining)
        if not ready:
            _kill_group(proc)
            raise TimeoutError("timed out waiting for pdf-worker session output")
        chunk = os.read(proc.stdout.fileno(), 65536)
        if not chunk:
            eof = True
            return False
        buf.extend(chunk)
        return True

    def readline() -> bytes:
        while b"\n" not in buf:
            if not fill():
                break
        idx = buf.find(b"\n")
        if idx == -1:
            out = bytes(buf)
            buf.clear()
            return out
        out = bytes(buf[: idx + 1])
        del buf[: idx + 1]
        return out

    def read_exact(count: int) -> bytes:
        while len(buf) < count:
            if not fill():
                break
        out = bytes(buf[:count])
        del buf[:count]
        return out

    def send_frame(obj: dict[str, Any]) -> None:
        assert proc.stdin is not None
        proc.stdin.write((json.dumps(obj) + "\n").encode("utf-8"))
        proc.stdin.flush()

    send_frame({"type": "hello", "version": 1, "client": "m6-pilot"})
    hello_ack = json.loads(readline().decode("utf-8"))
    if hello_ack.get("type") != "hello_ack":
        _kill_group(proc)
        raise RuntimeError(f"unexpected hello response: {hello_ack}")

    results: list[dict[str, Any]] = []
    pdfs: list[bytes | None] = []
    for job in jobs:
        send_frame(job)
        raw_line = readline()
        if not raw_line:
            break
        frame = json.loads(raw_line.decode("utf-8"))
        pdf_bytes: bytes | None = None
        valid_pdf = False
        if frame.get("type") == "result" and frame.get("status") == "ok" and frame.get("pdf_bytes"):
            pdf_bytes = read_exact(int(frame["pdf_bytes"]))
            valid_pdf = pdf_bytes.startswith(b"%PDF-") and b"%%EOF" in pdf_bytes[-64:]
        frame["_valid_pdf"] = valid_pdf
        results.append(frame)
        pdfs.append(pdf_bytes)

    send_frame({"type": "shutdown"})
    proc.stdin.close()
    stderr_bytes = proc.stderr.read()
    try:
        rc = proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        _kill_group(proc)
        proc.wait(timeout=5)
        raise
    if rc != 0:
        raise RuntimeError(
            f"pdf-worker exited with {rc}: {stderr_bytes.decode('utf-8', errors='replace')}"
        )
    return results, pdfs, stderr_bytes.decode("utf-8", errors="replace")


def verify_rollback_binding(*, manifest_path: Path, expected_manifest_sha: str,
                            candidate: Path, baseline: Path, sbom: Path, policy: Path, checkout: Path = REPO_ROOT) -> None:
    """Revalidate the frozen local manifest and the exact recovery executable."""
    if sha256_file(manifest_path) != expected_manifest_sha:
        raise ValueError("candidate manifest changed")
    verified = verify_manifest(manifest_path=manifest_path, binary_path=candidate,
                               sbom_path=sbom, slo_policy_path=policy, cargo_lock=checkout / "Cargo.lock",
                               deny_toml=checkout / "deny.toml", rust_toolchain=checkout / "rust-toolchain.toml")
    if verified["rollback_sha256"] != sha256_file(baseline):
        raise ValueError("rollback target does not match baseline executable")


def stratified_indices(workload: list[dict[str, Any]], percent: int, minimum: int, rng: random.Random) -> list[int]:
    """Sample without replacement, covering available classes before adding more."""
    groups: dict[str, list[int]] = {}
    for i, item in enumerate(workload):
        groups.setdefault(item["latency_class"], []).append(i)
    for indices in groups.values():
        rng.shuffle(indices)
    target = min(len(workload), max(minimum, (len(workload) * percent + 99) // 100, len(groups)))
    chosen: list[int] = []
    while len(chosen) < target:
        for name in sorted(groups):
            if groups[name] and len(chosen) < target:
                chosen.append(groups[name].pop())
    return chosen


def evaluate_canary_step(
    *,
    percent: int,
    candidate_results: list[dict[str, Any]],
    baseline_p95_ms: float,
    slo_policy: dict[str, Any],
    candidate_class_durations_ms: dict[str, list[float]] | None = None,
) -> dict[str, Any]:
    """Evaluates a single canary step against frozen SLO and rollback thresholds."""
    slos = slo_policy["slos"]
    rollout = slo_policy["rollout"]
    rollback_rules = rollout["auto_rollback_on"]
    min_samples = int(rollout["min_samples_per_step"])
    max_error_rate = float(rollback_rules["error_rate_above"])
    max_invalid = int(rollback_rules["invalid_pdf_count_above"])
    max_p95_ratio = float(rollback_rules["p95_regression_ratio_above"])
    min_valid_rate = float(slos["min_valid_pdf_rate"])
    max_slo_error_rate = float(slos["max_error_rate"])
    class_ceilings = slos["max_p95_latency_ms"]

    total = len(candidate_results)
    invalid_count = sum(
        1 for r in candidate_results if r.get("status") != "ok" or not r.get("_valid_pdf", False)
    )
    valid_count = total - invalid_count
    valid_rate = valid_count / max(1, total)
    error_rate = invalid_count / max(1, total)
    cand_p95 = _p95_ms([float(r.get("duration_ms", 0.0)) for r in candidate_results])
    p95_ratio = cand_p95 / max(1.0, baseline_p95_ms)

    class_checks: dict[str, dict[str, Any]] = {}
    class_ok = True
    if candidate_class_durations_ms:
        for cls_name, durations in sorted(candidate_class_durations_ms.items()):
            ceiling = float(class_ceilings.get(cls_name, class_ceilings["long"]))
            measured = _p95_ms(durations)
            ok = measured <= ceiling
            if not ok:
                class_ok = False
            class_checks[cls_name] = {
                "samples": len(durations),
                "p95_ms": measured,
                "ceiling_ms": ceiling,
                "passed": ok,
            }

    breaches: list[str] = []
    if total < min_samples:
        breaches.append(f"insufficient_samples:{total}<{min_samples}")
    if valid_rate < min_valid_rate:
        breaches.append(f"valid_pdf_rate:{valid_rate:.4f}<{min_valid_rate}")
    if error_rate > max_slo_error_rate:
        breaches.append(f"slo_error_rate:{error_rate:.4f}>{max_slo_error_rate}")
    if error_rate > max_error_rate:
        breaches.append(f"rollback_error_rate:{error_rate:.4f}>{max_error_rate}")
    if invalid_count > max_invalid:
        breaches.append(f"invalid_pdf_count:{invalid_count}>{max_invalid}")
    if p95_ratio > max_p95_ratio:
        breaches.append(f"p95_regression_ratio:{p95_ratio:.3f}>{max_p95_ratio}")
    missing = sorted(set(class_ceilings) - {k for k, v in (candidate_class_durations_ms or {}).items() if v})
    if missing:
        breaches.append("missing_latency_classes:" + ",".join(missing))
    if set(candidate_class_durations_ms or {}) - set(class_ceilings):
        breaches.append("unknown_latency_classes")
    if candidate_class_durations_ms and sum(len(v) for v in candidate_class_durations_ms.values()) != total:
        breaches.append("latency_sample_count_mismatch")
    if not class_ok:
        breaches.append("class_p95_ceiling_exceeded")

    return {
        "percent": percent,
        "candidate_jobs": total,
        "valid_pdf_count": valid_count,
        "invalid_pdf_count": invalid_count,
        "valid_pdf_rate": round(valid_rate, 6),
        "error_rate": round(error_rate, 6),
        "candidate_p95_ms": cand_p95,
        "baseline_p95_ms": round(baseline_p95_ms, 3),
        "p95_ratio": round(p95_ratio, 3),
        "class_p95_checks": class_checks,
        "rollback_triggered": len(breaches) > 0,
        "breaches": breaches,
        "slo_passed": len(breaches) == 0,
    }


def evaluate_rollback(
    *,
    faulty_results: list[dict[str, Any]],
    recovery_results: list[dict[str, Any]],
    slo_policy: dict[str, Any],
) -> dict[str, Any]:
    rollback_rules = slo_policy["rollout"]["auto_rollback_on"]
    max_error_rate = float(rollback_rules["error_rate_above"])
    max_invalid = int(rollback_rules["invalid_pdf_count_above"])

    faulty_invalid = sum(
        1 for r in faulty_results if r.get("status") != "ok" or not r.get("_valid_pdf", False)
    )
    faulty_error_rate = faulty_invalid / max(1, len(faulty_results))
    rollback_triggered = bool(faulty_results) and (
        faulty_error_rate > max_error_rate or faulty_invalid > max_invalid
    )
    recovery_valid = sum(
        1 for r in recovery_results if r.get("status") == "ok" and r.get("_valid_pdf", False)
    )
    recovery_all_valid = bool(recovery_results) and recovery_valid == len(recovery_results)
    return {
        "faulty_jobs": len(faulty_results),
        "faulty_invalid_count": faulty_invalid,
        "faulty_error_rate": round(faulty_error_rate, 6),
        "rollback_triggered": rollback_triggered,
        "recovery_jobs": len(recovery_results),
        "recovery_valid_count": recovery_valid,
        "recovery_all_valid": recovery_all_valid,
        "passed": rollback_triggered and recovery_all_valid,
    }


def _build_workload(catalog: dict[str, Any], real_dir: Path) -> list[dict[str, Any]]:
    workload: list[dict[str, Any]] = []
    for tpl in catalog["templates"]:
        html_path = (real_dir / tpl["html"]).resolve()
        workload.append(
            {
                "id": f"real:{tpl['name']}",
                "source": "real-corpus",
                "name": tpl["name"],
                "category": tpl["category"],
                "latency_class": _latency_class(tpl["category"]),
                "template": tpl,
                "html_path": html_path,
                "html_bytes": html_path.read_bytes(),
                "frame": {
                    "type": "render",
                    "job_id": f"pilot-real-{tpl['name']}",
                    "path": str(html_path),
                    "tenant_id": f"tenant-pilot-{tpl['category']}",
                    "deterministic": True,
                },
            }
        )
    for name in sorted(DETERMINISTIC_FIXTURES):
        html_bytes = DETERMINISTIC_FIXTURES[name]
        workload.append(
            {
                "id": f"det:{name}",
                "source": "deterministic-fixture",
                "name": name,
                "category": "deterministic",
                "latency_class": "short",
                "template": None,
                "html_path": None,
                "html_bytes": html_bytes,
                "frame": {
                    "type": "render",
                    "job_id": f"pilot-det-{name}",
                    "html_base64": base64.b64encode(html_bytes).decode("ascii"),
                    "tenant_id": "tenant-pilot-det",
                    "deterministic": True,
                },
            }
        )
    return workload


def _verify_structural(cli_bin: Path, qpdf_bin: str | None, pdf_path: Path) -> dict[str, Any]:
    iso_proc = subprocess.run(
        [str(cli_bin), "validate", str(pdf_path), "--iso32000", "--json"],
        capture_output=True,
        timeout=30,
        check=False,
    )
    iso_passed = iso_proc.returncode == 0
    iso_summary: dict[str, Any] = {}
    if iso_proc.stdout:
        try:
            iso_summary = json.loads(iso_proc.stdout.decode("utf-8", errors="replace"))
        except json.JSONDecodeError:
            iso_summary = {}

    qpdf_passed: bool | None = None
    if qpdf_bin:
        q_proc = subprocess.run(
            [qpdf_bin, "--check", str(pdf_path)],
            capture_output=True,
            timeout=30,
            check=False,
        )
        qpdf_passed = q_proc.returncode == 0

    return {
        "iso32000_cli_passed": iso_passed,
        "iso32000_error_count": len(iso_summary.get("errors", []))
        if isinstance(iso_summary.get("errors"), list)
        else (0 if iso_passed else 1),
        "qpdf_checked": qpdf_bin is not None,
        "qpdf_passed": qpdf_passed,
        "passed": iso_passed and (qpdf_passed is True),
    }


def _verify_textual(pdf_bytes: bytes, template: dict[str, Any] | None) -> dict[str, Any]:
    reader = PdfReader(io.BytesIO(pdf_bytes), strict=True)
    pypdf_pages = len(reader.pages)
    pypdf_text = _normalize_text("\n".join((p.extract_text() or "") for p in reader.pages))

    doc = pdfium.PdfDocument(pdf_bytes)
    try:
        pdfium_pages = len(doc)
        pdfium_text = _normalize_text(
            "\n".join(doc[i].get_textpage().get_text_range() for i in range(len(doc)))
        )
    finally:
        doc.close()

    missing_pypdf: list[str] = []
    missing_pdfium: list[str] = []
    ordered_ids_ok = True
    page_bounds_ok = pypdf_pages >= 1 and pypdf_pages == pdfium_pages

    if template is not None:
        page_bounds_ok = page_bounds_ok and (
            template["min_pages"] <= pypdf_pages <= template["max_pages"]
        )
        for snippet in template.get("required_text", []):
            norm_s = _normalize_text(snippet)
            if norm_s not in pypdf_text:
                missing_pypdf.append(snippet)
            if norm_s not in pdfium_text:
                missing_pdfium.append(snippet)
        ordered_ids = template.get("ordered_ids", [])
        if ordered_ids:
            pos = 0
            for token in ordered_ids:
                idx = pypdf_text.find(token, pos)
                if idx == -1:
                    ordered_ids_ok = False
                    break
                pos = idx + len(token)

    non_empty = len(pypdf_text) > 0 and len(pdfium_text) > 0
    return {
        "pypdf_pages": pypdf_pages,
        "pdfium_pages": pdfium_pages,
        "pypdf_text_chars": len(pypdf_text),
        "pdfium_text_chars": len(pdfium_text),
        "page_bounds_ok": page_bounds_ok,
        "missing_required_text_pypdf": missing_pypdf,
        "missing_required_text_pdfium": missing_pdfium,
        "ordered_ids_ok": ordered_ids_ok,
        "passed": non_empty
        and page_bounds_ok
        and not missing_pypdf
        and not missing_pdfium
        and ordered_ids_ok,
    }


def _verify_visual_vs_weasyprint(
    ferrink_pdf: bytes,
    html_bytes: bytes,
    *,
    dpi: int = 150,
    delta: int = 16,
    max_visual_diff: float = DEFAULT_MAX_VISUAL_DIFF,
) -> dict[str, Any]:
    weasy_pdf = weasyprint.HTML(string=html_bytes.decode("utf-8")).write_pdf()
    f_imgs = _render_pdf_pages_pil(ferrink_pdf, dpi=dpi)
    w_imgs = _render_pdf_pages_pil(weasy_pdf, dpi=dpi)
    page_count_match = len(f_imgs) == len(w_imgs)
    diffs: list[float] = []
    for i in range(max(len(f_imgs), len(w_imgs))):
        if i < len(f_imgs) and i < len(w_imgs):
            diffs.append(round(_raster_diff_fraction(f_imgs[i], w_imgs[i], delta=delta), 6))
        else:
            diffs.append(1.0)
    max_diff = max(diffs) if diffs else 1.0
    return {
        "reference": f"weasyprint-{weasyprint.__version__}",
        "dpi": dpi,
        "pixel_delta": delta,
        "max_allowed_diff_fraction": max_visual_diff,
        "ferrink_pages": len(f_imgs),
        "reference_pages": len(w_imgs),
        "page_count_match": page_count_match,
        "per_page_diff_fraction": diffs,
        "max_page_diff_fraction": max_diff,
        "passed": page_count_match and max_diff <= max_visual_diff,
    }


def _checkout_commit(checkout: Path) -> str:
    """Require a clean checkout; metadata is local evidence, not signed provenance."""
    checkout = checkout.resolve()
    root = subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=checkout,
                          check=True, capture_output=True, text=True).stdout.strip()
    if Path(root).resolve() != checkout:
        raise ValueError("checkout must be a git worktree root")
    status = subprocess.run(["git", "status", "--porcelain", "--untracked-files=all"],
                            cwd=checkout, check=True, capture_output=True, text=True).stdout
    if status:
        raise ValueError(f"checkout is not clean: {checkout}")
    return subprocess.run(["git", "rev-parse", "HEAD"], cwd=checkout,
                          check=True, capture_output=True, text=True).stdout.strip()


def build_local_worker(checkout: Path, output: Path) -> None:
    """Build once from a clean checkout and capture its own local metadata."""
    checkout, output = checkout.resolve(), output.resolve()
    if output == checkout or checkout in output.parents:
        raise ValueError("build output must be outside checkout")
    commit = _checkout_commit(checkout)
    if output.exists():
        raise FileExistsError(f"build output already exists: {output}")
    env = os.environ.copy()
    env.pop("CARGO_TARGET_DIR", None)
    # An empty target directory prevents reused or tampered build artifacts.
    with tempfile.TemporaryDirectory(prefix="pilot-build-") as target:
        subprocess.run(["cargo", "build", "--locked", "--release", "-p", "ferrink-worker",
                        "--target-dir", target], cwd=checkout, env=env, check=True)
        if _checkout_commit(checkout) != commit:
            raise ValueError("checkout changed during build")
        output.mkdir(parents=True)
        worker = output / "worker"
        shutil.copy2(Path(target) / "release" / "pdf-worker", worker)
    sbom = output / "sbom.cdx.json"
    generate_sbom(cargo_lock=checkout / "Cargo.lock", requirements_txt=checkout / "requirements.txt",
                  rust_toolchain=checkout / "rust-toolchain.toml", deny_toml=checkout / "deny.toml",
                  output_path=sbom)
    generate_manifest(binary_path=worker, sbom_path=sbom,
                      slo_policy_path=checkout / "release" / "slo-policy.json",
                      cargo_lock=checkout / "Cargo.lock", deny_toml=checkout / "deny.toml",
                      rust_toolchain=checkout / "rust-toolchain.toml", repo_root=checkout,
                      output_path=output / "manifest.json")
    (output / "build.json").write_text(json.dumps({"schema_version": 1, "checkout": str(checkout),
        "commit": commit, "manifest_sha256": sha256_file(output / "manifest.json"),
        "sbom_sha256": sha256_file(sbom)}, indent=2) + "\n", encoding="utf-8")
    verify_local_build(output, worker)


def verify_local_build(bundle: Path, worker: Path) -> dict[str, Any]:
    """Check the local bundle against its clean checkout and exact executable."""
    bundle = bundle.resolve()
    meta = json.loads((bundle / "build.json").read_text(encoding="utf-8"))
    if meta.get("schema_version") != 1:
        raise ValueError("unsupported build metadata schema")
    checkout = Path(meta["checkout"]).resolve()
    commit = _checkout_commit(checkout)
    if commit != meta.get("commit"):
        raise ValueError("build checkout commit mismatch")
    manifest_path, sbom = bundle / "manifest.json", bundle / "sbom.cdx.json"
    if sha256_file(manifest_path) != meta.get("manifest_sha256") or sha256_file(sbom) != meta.get("sbom_sha256"):
        raise ValueError("build manifest or SBOM changed")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    if manifest.get("provenance", {}).get("git_commit") != commit:
        raise ValueError("manifest commit mismatch")
    # Verify SBOM content against the actual checkout, not only the self-declared hash.
    expected = generate_sbom(cargo_lock=checkout / "Cargo.lock", requirements_txt=checkout / "requirements.txt",
                             rust_toolchain=checkout / "rust-toolchain.toml", deny_toml=checkout / "deny.toml")
    if json.loads(sbom.read_text(encoding="utf-8")) != expected:
        raise ValueError("SBOM does not match checkout")
    if manifest.get("artifact", {}).get("name") != "pdf-worker":
        raise ValueError("unexpected build artifact")
    verified = verify_manifest(manifest_path=manifest_path, binary_path=worker, sbom_path=sbom,
                    slo_policy_path=checkout / "release" / "slo-policy.json",
                    cargo_lock=checkout / "Cargo.lock", deny_toml=checkout / "deny.toml",
                    rust_toolchain=checkout / "rust-toolchain.toml")
    if sha256_file(bundle / "worker") != sha256_file(worker):
        raise ValueError("bundle worker mismatch")
    if verified["rollback_sha256"] != sha256_file(worker):
        raise ValueError("build manifest self rollback mismatch")
    return {"commit": commit, "binary_sha256": sha256_file(worker),
            "manifest_sha256": sha256_file(manifest_path), "sbom_sha256": sha256_file(sbom),
            "slo_policy_sha256": sha256_file(checkout / "release" / "slo-policy.json"),
            "build_metadata_sha256": sha256_file(bundle / "build.json")}


def run_pilot(
    *,
    worker_bin: Path = DEFAULT_WORKER,
    baseline_worker_bin: Path | None = None,
    candidate_build: Path | None = None,
    baseline_build: Path | None = None,
    candidate_build_sha256: str | None = None,
    baseline_build_sha256: str | None = None,
    cli_bin: Path = DEFAULT_CLI,
    catalog_path: Path = DEFAULT_CATALOG,
    real_dir: Path = DEFAULT_REAL_DIR,
    slo_policy_path: Path = DEFAULT_SLO_POLICY,
    seed: int = 42,
) -> dict[str, Any]:
    worker_bin = worker_bin.resolve()
    baseline_worker_bin = (baseline_worker_bin or worker_bin).resolve()
    if not baseline_worker_bin.is_file():
        raise FileNotFoundError(f"baseline worker binary not found: {baseline_worker_bin}")
    cli_bin = cli_bin.resolve()
    catalog_path = catalog_path.resolve()
    real_dir = real_dir.resolve()
    slo_policy_path = slo_policy_path.resolve()
    if not worker_bin.is_file():
        raise FileNotFoundError(f"worker binary not found: {worker_bin}")
    if not cli_bin.is_file():
        raise FileNotFoundError(f"CLI binary not found: {cli_bin}")

    distinct = sha256_file(worker_bin) != sha256_file(baseline_worker_bin)
    if distinct and (candidate_build is None or baseline_build is None):
        raise ValueError("distinct workers require --candidate-build and --baseline-build")
    inputs = (candidate_build, baseline_build, candidate_build_sha256, baseline_build_sha256)
    if any(v is not None for v in inputs) and not all(inputs):
        raise ValueError("both build bundles and their independently retained SHA-256 pins are required")
    build_evidence = None
    if candidate_build is not None and baseline_build is not None:
        for bundle, pin in ((candidate_build, candidate_build_sha256), (baseline_build, baseline_build_sha256)):
            if sha256_file(bundle / "build.json") != pin:
                raise ValueError("build metadata does not match the supplied SHA-256")
        build_evidence = {"candidate": verify_local_build(candidate_build, worker_bin),
                          "baseline": verify_local_build(baseline_build, baseline_worker_bin)}
        if (build_evidence["candidate"]["build_metadata_sha256"] != candidate_build_sha256 or
                build_evidence["baseline"]["build_metadata_sha256"] != baseline_build_sha256):
            raise ValueError("build metadata changed during verification")
        for role in ("candidate", "baseline"):
            if build_evidence[role]["slo_policy_sha256"] != sha256_file(slo_policy_path):
                raise ValueError(f"{role} build SLO policy differs from pilot policy")

    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    slo_policy = json.loads(slo_policy_path.read_text(encoding="utf-8"))
    qpdf_bin = shutil.which("qpdf")
    workload = _build_workload(catalog, real_dir)

    with tempfile.TemporaryDirectory(prefix="pilot_") as td:
        tmp = Path(td)

        # 1. Release engineering: CycloneDX 1.5 SBOM + SHA-256 provenance manifest + tamper test
        sbom_path = tmp / "sbom.cdx.json"
        manifest_path = tmp / "release-manifest.json"
        candidate_checkout = (Path(json.loads((candidate_build / "build.json").read_text(encoding="utf-8"))["checkout"]).resolve()
                              if candidate_build is not None else REPO_ROOT)
        sbom = generate_sbom(cargo_lock=candidate_checkout / "Cargo.lock",
                             requirements_txt=candidate_checkout / "requirements.txt",
                             rust_toolchain=candidate_checkout / "rust-toolchain.toml",
                             deny_toml=candidate_checkout / "deny.toml", output_path=sbom_path)
        # Run private copies throughout, including the candidate's canary and fault sessions.
        candidate_snapshot = tmp / "candidate-worker"
        shutil.copy2(worker_bin, candidate_snapshot)
        if sha256_file(candidate_snapshot) != sha256_file(worker_bin):
            raise ValueError("candidate changed while making local snapshot")
        worker_bin = candidate_snapshot
        baseline_snapshot = tmp / "baseline-worker"
        baseline_digest = sha256_file(baseline_worker_bin)
        shutil.copy2(baseline_worker_bin, baseline_snapshot)
        if sha256_file(baseline_snapshot) != baseline_digest:
            raise ValueError("baseline changed while making local snapshot")
        if not build_evidence and sha256_file(worker_bin) != baseline_digest:
            raise ValueError("workers changed after same-binary selection")
        manifest = generate_manifest(
            binary_path=worker_bin,
            rollback_target_sha256=baseline_digest,
            sbom_path=sbom_path,
            slo_policy_path=slo_policy_path,
            output_path=manifest_path,
            cargo_lock=candidate_checkout / "Cargo.lock", deny_toml=candidate_checkout / "deny.toml",
            rust_toolchain=candidate_checkout / "rust-toolchain.toml", repo_root=candidate_checkout,
        )
        if build_evidence and manifest["provenance"]["git_commit"] != build_evidence["candidate"]["commit"]:
            raise ValueError("operational manifest does not identify the candidate checkout")
        manifest_verified = verify_manifest(
            manifest_path=manifest_path,
            binary_path=worker_bin,
            sbom_path=sbom_path,
            slo_policy_path=slo_policy_path,
            cargo_lock=candidate_checkout / "Cargo.lock", deny_toml=candidate_checkout / "deny.toml",
            rust_toolchain=candidate_checkout / "rust-toolchain.toml",
        )
        tampered = json.loads(manifest_path.read_text(encoding="utf-8"))
        tampered["artifact"]["sha256"] = "f" * 64
        tampered_path = tmp / "tampered-manifest.json"
        tampered_path.write_text(json.dumps(tampered), encoding="utf-8")
        tamper_rejected = False
        try:
            verify_manifest(
                manifest_path=tampered_path,
                binary_path=worker_bin,
                sbom_path=sbom_path,
                slo_policy_path=slo_policy_path,
                cargo_lock=candidate_checkout / "Cargo.lock", deny_toml=candidate_checkout / "deny.toml",
                rust_toolchain=candidate_checkout / "rust-toolchain.toml",
            )
        except ValueError:
            tamper_rejected = True

        manifest_digest = sha256_file(manifest_path)
        verify_rollback_binding(manifest_path=manifest_path, expected_manifest_sha=manifest_digest,
                                candidate=worker_bin, baseline=baseline_snapshot, sbom=sbom_path, policy=slo_policy_path, checkout=candidate_checkout)
        if build_evidence is not None:
            assert baseline_build is not None
            baseline_manifest = json.loads((baseline_build / "manifest.json").read_text(encoding="utf-8"))
            verify_local_build(baseline_build, baseline_snapshot)
            baseline_verified = {"verified": True}
        else:
            baseline_manifest_path = tmp / "baseline-manifest.json"
            baseline_manifest = generate_manifest(binary_path=baseline_snapshot, sbom_path=sbom_path,
                slo_policy_path=slo_policy_path, output_path=baseline_manifest_path)
            baseline_verified = verify_manifest(manifest_path=baseline_manifest_path,
                binary_path=baseline_snapshot, sbom_path=sbom_path, slo_policy_path=slo_policy_path)

        def verify_builds() -> None:
            if build_evidence is not None:
                assert candidate_build is not None and baseline_build is not None
                if (verify_local_build(candidate_build, worker_bin) != build_evidence["candidate"] or
                    verify_local_build(baseline_build, baseline_snapshot) != build_evidence["baseline"]):
                    raise ValueError("build evidence changed during pilot")

        verify_builds()

        # Use the same measured population for both versions.
        input_hashes = {item["id"]: _sha256(item["html_bytes"]) for item in workload}

        # 2. Shadow mode + observability + PII redaction check on real-corpus + deterministic workload
        shadow_metrics_json = tmp / "shadow-metrics.json"
        shadow_metrics_prom = tmp / "shadow-metrics.prom"
        base_cmd = [
            str(baseline_snapshot),
            "--session",
            "--native",
            "--allow-asset-dir",
            str(real_dir),
            "--deterministic",
            "--log-json",
            "--metrics-file",
            str(shadow_metrics_json),
            "--metrics-prometheus-file",
            str(shadow_metrics_prom),
        ]
        shadow_frames = [dict(item["frame"]) for item in workload]
        shadow_base_res, shadow_base_pdfs, shadow_base_err = run_session_jobs(
            base_cmd, shadow_frames
        )
        shadow_cand_cmd = [
            str(worker_bin),
            "--session",
            "--native",
            "--allow-asset-dir",
            str(real_dir),
            "--deterministic",
            "--log-json",
        ]
        shadow_cand_res, shadow_cand_pdfs, shadow_cand_err = run_session_jobs(
            shadow_cand_cmd, shadow_frames
        )

        # Verify byte-parity between shadow baseline and candidate runs on deterministic mode
        byte_parity_mismatches: list[str] = []
        for item, p_a, p_b in zip(workload, shadow_base_pdfs, shadow_cand_pdfs):
            if p_a is None or p_b is None or p_a != p_b:
                byte_parity_mismatches.append(item["id"])

        shadow_all_valid = all(
            r.get("status") == "ok" and r.get("_valid_pdf", False) for r in shadow_base_res
        ) and all(r.get("status") == "ok" and r.get("_valid_pdf", False) for r in shadow_cand_res)
        baseline_p95 = max(
            1.0, _p95_ms([float(r.get("duration_ms", 0.0)) for r in shadow_base_res])
        )

        # Verify sanitized JSON logs and metrics
        log_entries: list[dict[str, Any]] = []
        for raw_line in shadow_base_err.splitlines():
            line = raw_line.strip()
            if not line:
                continue
            try:
                entry = json.loads(line)
                if isinstance(entry, dict):
                    log_entries.append(entry)
            except json.JSONDecodeError:
                continue
        required_log_fields_ok = bool(log_entries) and all(
            k in entry for entry in log_entries for k in ("trace_id", "span_id", "job_id")
        )
        tenant_hashes_present = bool(log_entries) and all(
            "tenant_hash" in entry for entry in log_entries
        )
        raw_tenants_leaked = [
            item["frame"]["tenant_id"]
            for item in workload
            if item["frame"]["tenant_id"] in shadow_base_err
        ]
        metrics_json = json.loads(shadow_metrics_json.read_text(encoding="utf-8"))
        metrics_prom = shadow_metrics_prom.read_text(encoding="utf-8")
        metrics_ok = (
            int(metrics_json.get("jobs_ok", 0)) >= len(workload)
            and 'pdf_worker_jobs_total{status="ok"}' in metrics_prom
            and "pdf_worker_pdf_bytes_total" in metrics_prom
        )

        # 3. PII/secret redaction probe on failing paths (must actually error/diagnose)
        canary_email = "pilot.pii@example.com"
        canary_cpf = "123.456.789-01"
        canary_token = "SECRET_PILOT_TOKEN_999"
        canary_tenant = "tenant-secret-raw-42"
        pii_html = (
            f'<!doctype html><html><body>'
            f'<img src="https://admin:{canary_token}@invalid.local/asset?email={canary_email}&cpf={canary_cpf}"/>'
            f"</body></html>"
        ).encode("utf-8")
        pii_jobs = [
            {
                "type": "render",
                "job_id": "pii-probe-1",
                "html_base64": base64.b64encode(pii_html).decode("ascii"),
                "tenant_id": canary_tenant,
                "deterministic": True,
            },
            {
                "type": "render",
                "job_id": "pii-probe-2",
                "path": f"/nonexistent/{canary_email}/{canary_cpf}/secret.html",
                "tenant_id": canary_tenant,
                "deterministic": True,
            },
        ]
        pii_res, _, pii_stderr = run_session_jobs(shadow_cand_cmd, pii_jobs)
        pii_probe_statuses = {
            str(r.get("job_id")): {
                "status": r.get("status"),
                "error_code": (r.get("error") or {}).get("code") if isinstance(r.get("error"), dict) else None,
                "diagnostics_count": len(r.get("diagnostics", [])) if isinstance(r.get("diagnostics"), list) else 0,
            }
            for r in pii_res
        }
        p1 = pii_probe_statuses.get("pii-probe-1", {})
        p2 = pii_probe_statuses.get("pii-probe-2", {})
        pii_probes_triggered = (
            len(pii_res) == 2
            and (p1.get("status") == "error" or int(p1.get("diagnostics_count", 0)) > 0)
            and p2.get("status") == "error"
        )
        pii_leaks: list[str] = []
        combined_pii_output = pii_stderr + "\n" + json.dumps(pii_res)
        for needle in (canary_email, canary_cpf, canary_token, canary_tenant):
            if needle in combined_pii_output:
                pii_leaks.append(needle)

        # 4. Staged canary steps (10%, 50%, 100%) on the real-corpus + deterministic workload
        canary_steps = [int(p) for p in slo_policy["rollout"]["canary_steps_percent"]]
        min_samples = int(slo_policy["rollout"]["min_samples_per_step"])
        rng = random.Random(seed)
        canary_reports: list[dict[str, Any]] = []
        worker_run_cmd = [
            str(worker_bin),
            "--session",
            "--native",
            "--allow-asset-dir",
            str(real_dir),
            "--deterministic",
        ]
        for pct in canary_steps:
            if pct >= 100:
                selected_idx = list(range(len(workload)))
            else:
                selected_idx = stratified_indices(workload, pct, min_samples, rng)
            step_jobs = [dict(workload[i]["frame"], job_id=f"canary-{pct}-{workload[i]['name']}") for i in selected_idx]
            step_res, _, _ = run_session_jobs(worker_run_cmd, step_jobs)
            class_durations: dict[str, list[float]] = {}
            for idx, r in zip(selected_idx, step_res):
                cls_name = workload[idx]["latency_class"]
                class_durations.setdefault(cls_name, []).append(float(r.get("duration_ms", 0.0)))
            paired_baseline_p95_ms = max(
                1.0,
                _p95_ms([float(shadow_base_res[i].get("duration_ms", 0.0)) for i in selected_idx]),
            )
            step_report = evaluate_canary_step(
                    percent=pct,
                    candidate_results=step_res,
                    baseline_p95_ms=paired_baseline_p95_ms,
                    slo_policy=slo_policy,
                    candidate_class_durations_ms=class_durations,
                )
            step_report.update({"population_size": len(workload), "sample_size": len(selected_idx),
                "effective_percent": 100.0 * len(selected_idx) / len(workload) if workload else 0.0,
                "sampling_note": "Local sample, not a traffic allocation; minimum sample and class coverage can exceed the requested percentage."})
            canary_reports.append(step_report)

        # 5. Fault injection + automatic rollback + 100% recovery (structurally checked) on rollback target
        faulty_cmd = [
            str(worker_bin),
            "--session",
            "--native",
            "--allow-asset-dir",
            str(real_dir),
            "--deterministic",
            "--max-pdf-bytes",
            "10",
        ]
        fault_res, _, _ = run_session_jobs(faulty_cmd, shadow_frames)
        rollback_report = evaluate_rollback(
            faulty_results=fault_res,
            recovery_results=[],
            slo_policy=slo_policy,
        )
        recovery_res: list[dict[str, Any]] = []
        recovery_structural_ok = False
        if rollback_report["rollback_triggered"]:
            verify_rollback_binding(manifest_path=manifest_path, expected_manifest_sha=manifest_digest,
                                    candidate=worker_bin, baseline=baseline_snapshot, sbom=sbom_path, policy=slo_policy_path, checkout=candidate_checkout)
            verify_builds()
            recovery_res, recovery_pdfs, _ = run_session_jobs(base_cmd, shadow_frames)
            verify_builds()
            verify_rollback_binding(manifest_path=manifest_path, expected_manifest_sha=manifest_digest,
                                    candidate=worker_bin, baseline=baseline_snapshot, sbom=sbom_path, policy=slo_policy_path, checkout=candidate_checkout)
            structural_checks: list[bool] = []
            for item, r_pdf in zip(workload, recovery_pdfs):
                if r_pdf is None:
                    structural_checks.append(False)
                    continue
                r_path = tmp / f"recovery_{item['id'].replace(':', '_')}.pdf"
                r_path.write_bytes(r_pdf)
                structural_checks.append(_verify_structural(cli_bin, qpdf_bin, r_path)["passed"])
            recovery_structural_ok = bool(structural_checks) and all(structural_checks)
            rollback_report = evaluate_rollback(
                faulty_results=fault_res,
                recovery_results=recovery_res,
                slo_policy=slo_policy,
            )
            rollback_report["recovery_structurally_valid"] = recovery_structural_ok
            rollback_report["passed"] = rollback_report["passed"] and recovery_structural_ok

        # 6. Separate textual, structural, and visual fidelity verification (NOT conflated with SHA-256)
        real_fidelity: list[dict[str, Any]] = []
        deterministic_fidelity: list[dict[str, Any]] = []
        for item, pdf_bytes in zip(workload, shadow_base_pdfs):
            assert pdf_bytes is not None
            pdf_path = tmp / f"{item['id'].replace(':', '_')}.pdf"
            pdf_path.write_bytes(pdf_bytes)
            structural = _verify_structural(cli_bin, qpdf_bin, pdf_path)
            textual = _verify_textual(pdf_bytes, item["template"])
            record: dict[str, Any] = {
                "id": item["id"],
                "sha256": _sha256(pdf_bytes),
                "pdf_bytes": len(pdf_bytes),
                "volatile_dates_absent": b"/CreationDate" not in pdf_bytes
                and b"/ModDate" not in pdf_bytes,
                "structural": structural,
                "textual": textual,
            }
            if item["source"] == "deterministic-fixture":
                visual = _verify_visual_vs_weasyprint(pdf_bytes, item["html_bytes"])
                record["visual"] = visual
                record["passed"] = (
                    record["volatile_dates_absent"]
                    and structural["passed"]
                    and textual["passed"]
                    and visual["passed"]
                )
                deterministic_fidelity.append(record)
            else:
                record["passed"] = (
                    record["volatile_dates_absent"]
                    and structural["passed"]
                    and textual["passed"]
                )
                real_fidelity.append(record)

        verify_builds()
        if any(item["html_path"] and sha256_file(item["html_path"]) != input_hashes[item["id"]]
               for item in workload):
            raise ValueError("pilot input changed during execution")

    all_passed = (
        manifest_verified["verified"]
        and baseline_verified["verified"]
        and tamper_rejected
        and shadow_all_valid
        and not byte_parity_mismatches
        and required_log_fields_ok
        and tenant_hashes_present
        and not raw_tenants_leaked
        and metrics_ok
        and pii_probes_triggered
        and not pii_leaks
        and all(c["slo_passed"] for c in canary_reports)
        and rollback_report["passed"]
        and all(r["passed"] for r in real_fidelity)
        and all(r["passed"] for r in deterministic_fidelity)
    )

    report: dict[str, Any] = {
        "schema_version": 1,
        "pilot_id": "m6-controlled-real-corpus-pilot",
        "timestamp_unix": int(time.time()),
        "seed": seed,
        "slo_policy_id": slo_policy["policy_id"],
        "slo_policy_sha256": sha256_file(slo_policy_path),
        "catalog_sha256": sha256_file(catalog_path),
        "input_sha256": input_hashes,
        "local_build_evidence": build_evidence,
        "provenance_mode": "pinned_local_builds" if build_evidence else "unattested_same_binary",
        "validation_cli_sha256": sha256_file(cli_bin),
        "candidate_release_provenance": manifest["provenance"] if build_evidence else None,
        "worker_sha256": manifest["artifact"]["sha256"],
        "baseline_worker_sha256": baseline_manifest["artifact"]["sha256"],
        "candidate_manifest_sha256": manifest_digest,
        "rollback_target_sha256": manifest["rollback_target"]["sha256"],
        "rollback_binding_checked_before_and_after_recovery": rollback_report["rollback_triggered"],
        "binary_comparison": "same_binary" if manifest["artifact"]["sha256"] == baseline_manifest["artifact"]["sha256"] else "distinct_binaries",
        "deployment_gate_passed": False,
        "workload_summary": {
            "total_documents": len(workload),
            "real_corpus_templates": len(catalog["templates"]),
            "deterministic_fixtures": len(DETERMINISTIC_FIXTURES),
            "note": "Local controlled Linux pilot exercising real catalog templates and deterministic fixtures; Azure cloud deployment remains an optional scenario when a target subscription exists.",
            "pilot_scope_notes": [
                "Local exercise only; identical binary hashes do not demonstrate a version rollout. Distinct binaries do not establish a deployment gate.",
                "Requested percentages select local samples, not traffic. Minimum sample and stratification may increase the effective fraction.",
                "Real-corpus visual/link/bookmark/image/SVG/metadata checks are enforced separately by tests/real_document_validation.py (recorded in tests/evidence/real-document-evals.json).",
            ],
        },
        "supply_chain": {
            "sbom_format": sbom["bomFormat"],
            "sbom_spec_version": sbom["specVersion"],
            "sbom_components": len(sbom["components"]),
            "manifest_verified": manifest_verified["verified"],
            "baseline_manifest_verified": baseline_verified["verified"],
            "tampered_manifest_rejected": tamper_rejected,
            "passed": manifest_verified["verified"] and tamper_rejected,
        },
        "shadow": {
            "jobs": len(workload),
            "all_valid_pdfs": shadow_all_valid,
            "full_baseline_p95_ms": round(baseline_p95, 3),
            "byte_parity_mismatches": byte_parity_mismatches,
            "passed": shadow_all_valid and not byte_parity_mismatches,
        },
        "canary_steps": canary_reports,
        "fault_injection_rollback": rollback_report,
        "observability_and_privacy": {
            "json_log_entries": len(log_entries),
            "required_log_fields_ok": required_log_fields_ok,
            "tenant_hashes_present": tenant_hashes_present,
            "raw_tenants_leaked": raw_tenants_leaked,
            "metrics_json_jobs_ok": int(metrics_json.get("jobs_ok", 0)),
            "metrics_json_pdf_bytes_total": int(metrics_json.get("pdf_bytes_total", 0)),
            "metrics_prometheus_verified": metrics_ok,
            "pii_probes_triggered": pii_probes_triggered,
            "pii_probe_statuses": pii_probe_statuses,
            "pii_probe_leaks": pii_leaks,
            "passed": required_log_fields_ok
            and tenant_hashes_present
            and not raw_tenants_leaked
            and metrics_ok
            and pii_probes_triggered
            and not pii_leaks,
        },
        "separate_fidelity_verification": {
            "byte_parity_vs_fidelity_note": (
                "SHA-256 byte-parity proves bit-reproducibility across runs/targets only. "
                "In this pilot report, all 6 real-corpus templates and all 4 deterministic fixtures are audited "
                "for strict pypdf + pypdfium2 text extraction and ferrink ISO 32000 + mandatory qpdf structural validity; "
                "WeasyPrint 150 DPI visual comparison (max_allowed_diff_fraction=0.05, pixel_delta=16) is run here on "
                "the 4 deterministic fixtures. Full real-corpus visual, link, bookmark, image, SVG, and metadata checks "
                "are enforced separately by tests/real_document_validation.py (tests/evidence/real-document-evals.json)."
            ),
            "real_corpus_templates": real_fidelity,
            "deterministic_fixtures": deterministic_fidelity,
            "passed": all(r["passed"] for r in real_fidelity)
            and all(r["passed"] for r in deterministic_fidelity),
        },
        "passed": all_passed,
    }
    digest_payload = json.dumps(report, sort_keys=True).encode("utf-8")
    report["evidence_sha256"] = _sha256(digest_payload)
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Controlled M6 real-corpus pilot")
    parser.add_argument("--worker", type=Path, default=DEFAULT_WORKER)
    parser.add_argument("--build-checkout", type=Path)
    parser.add_argument("--build-output", type=Path)
    parser.add_argument("--candidate-build", type=Path)
    parser.add_argument("--candidate-build-sha256")
    parser.add_argument("--baseline-build-sha256")
    parser.add_argument("--baseline-build", type=Path)
    parser.add_argument("--baseline-worker", type=Path, help="Baseline and recovery worker; defaults to candidate")
    parser.add_argument("--cli", type=Path, default=DEFAULT_CLI)
    parser.add_argument("--catalog", type=Path, default=DEFAULT_CATALOG)
    parser.add_argument("--slo-policy", type=Path, default=DEFAULT_SLO_POLICY)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)

    if args.build_checkout or args.build_output:
        if not args.build_checkout or not args.build_output:
            parser.error("--build-checkout and --build-output are required together")
        build_local_worker(args.build_checkout, args.build_output)
        print(sha256_file(args.build_output / "build.json"))
        return 0
    if not args.output:
        parser.error("--output is required for a pilot")
    report = run_pilot(
        worker_bin=args.worker,
        baseline_worker_bin=args.baseline_worker,
        candidate_build=args.candidate_build,
        baseline_build=args.baseline_build,
        candidate_build_sha256=args.candidate_build_sha256,
        baseline_build_sha256=args.baseline_build_sha256,
        cli_bin=args.cli,
        catalog_path=args.catalog,
        real_dir=args.catalog.parent,
        slo_policy_path=args.slo_policy,
        seed=args.seed,
    )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"passed": report["passed"], "output": str(args.output), "evidence_sha256": report["evidence_sha256"]}, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
