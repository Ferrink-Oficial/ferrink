"""Cross-platform bit-reproducible determinism and LGPD/GDPR privacy validation."""

from __future__ import annotations

import argparse
import base64
import hashlib
import http.server
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from typing import Any

from pypdf import PdfReader

try:
    import pypdfium2 as pdfium
except ImportError:  # pragma: no cover - optional on minimal resilience runner
    pdfium = None

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_CLI = REPO_ROOT / "target" / "release" / "ferrink"
DEFAULT_WORKER = REPO_ROOT / "target" / "release" / "pdf-worker"

VALID_PNG_1X1_B64 = (
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
)

DETERMINISTIC_FIXTURES: dict[str, bytes] = {
    "text_unicode": (
        "<!doctype html><html lang=\"pt-BR\"><head><title>Determinism Text</title>"
        "<meta name=\"author\" content=\"Ferrink QA\"></head>"
        "<body><h1>Relatório Ação</h1>"
        "<p>Acentos compostos: áéíóúçãõÁÉÍÓÚÇÃÕ — naïve, résumé, café, Ω, π.</p>"
        "</body></html>"
    ).encode("utf-8"),
    "table_spans": (
        "<!doctype html><html><head><style>"
        "@page { size: A4; margin: 15mm; @bottom-center { content: \"Page \" counter(page) \"/\" counter(pages); } }"
        "table { width: 100%; border-collapse: collapse; } th, td { border: 1pt solid #333; padding: 4pt; }"
        "</style></head><body><table><thead><tr><th>Col A</th><th>Col B</th><th>Col C</th></tr></thead>"
        "<tbody><tr><td rowspan=\"2\">Merged</td><td>1</td><td>2</td></tr>"
        "<tr><td>3</td><td>4</td></tr><tr><td colspan=\"3\">Total</td></tr></tbody></table></body></html>"
    ).encode("utf-8"),
    "svg_and_image": (
        "<!doctype html><html><body><h2>Graphics</h2>"
        "<svg width=\"120\" height=\"60\" viewBox=\"0 0 120 60\">"
        "<rect x=\"2\" y=\"2\" width=\"50\" height=\"50\" fill=\"#225588\"/>"
        "<circle cx=\"85\" cy=\"30\" r=\"20\" fill=\"#cc4422\"/>"
        "</svg>"
        f"<img src=\"data:image/png;base64,{VALID_PNG_1X1_B64}\" width=\"16\" height=\"16\"/>"
        "</body></html>"
    ).encode("utf-8"),
    "links_bookmarks": (
        "<!doctype html><html><head><title>Navigation</title></head><body>"
        "<h1 id=\"top\">Chapter 1</h1><p><a href=\"#sec2\">Jump</a> and "
        "<a href=\"https://ferrink.dev\">Site</a></p>"
        "<div style=\"break-before: page\"><h2 id=\"sec2\">Section 2</h2><p>Content.</p></div>"
        "</body></html>"
    ).encode("utf-8"),
}


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _render_via_cli(
    cli_bin: Path,
    html_bytes: bytes,
    *,
    env: dict[str, str] | None = None,
    cwd: Path | None = None,
) -> bytes:
    proc = subprocess.run(
        [str(cli_bin), "render", "-", "-o", "-", "--deterministic"],
        input=html_bytes,
        capture_output=True,
        env=env,
        cwd=str(cwd) if cwd is not None else None,
        timeout=30,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"CLI deterministic render failed ({proc.returncode}): {proc.stderr.decode('utf-8', errors='replace')}"
        )
    return proc.stdout


def _render_via_wasi(wasm_path: Path, wasmtime_bin: str, html_bytes: bytes) -> bytes:
    proc = subprocess.run(
        [wasmtime_bin, "run", "--", str(wasm_path), "render", "-", "-o", "-", "--deterministic"],
        input=html_bytes,
        capture_output=True,
        timeout=60,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"WASI deterministic render failed ({proc.returncode}): {proc.stderr.decode('utf-8', errors='replace')}"
        )
    return proc.stdout


def emit_digests(
    *,
    cli_bin: Path | None = None,
    wasi_wasm: Path | None = None,
    wasmtime_bin: str = "wasmtime",
    target_label: str,
) -> dict[str, Any]:
    if (cli_bin is None) == (wasi_wasm is None):
        raise ValueError("specify exactly one of cli_bin or wasi_wasm")
    if cli_bin is not None:
        cli_bin = cli_bin.resolve()
    if wasi_wasm is not None:
        wasi_wasm = wasi_wasm.resolve()

    fixtures_out: dict[str, dict[str, Any]] = {}
    for name in sorted(DETERMINISTIC_FIXTURES):
        html = DETERMINISTIC_FIXTURES[name]
        if cli_bin is not None:
            pdf = _render_via_cli(cli_bin, html)
        else:
            assert wasi_wasm is not None
            pdf = _render_via_wasi(wasi_wasm, wasmtime_bin, html)
        if not pdf.startswith(b"%PDF-1.7"):
            raise RuntimeError(f"fixture {name} did not produce a PDF-1.7 header")
        if b"/CreationDate" in pdf or b"/ModDate" in pdf:
            raise RuntimeError(f"fixture {name} leaked volatile timestamp in deterministic mode")
        fixtures_out[name] = {"sha256": _sha256(pdf), "bytes": len(pdf)}

    return {
        "schema_version": 1,
        "target": target_label,
        "fixtures": fixtures_out,
    }


def compare_digests(reports: list[dict[str, Any]]) -> dict[str, Any]:
    if len(reports) < 2:
        raise ValueError("compare_digests requires at least 2 digest reports")
    baseline = reports[0]
    base_fixtures = baseline.get("fixtures")
    if not isinstance(base_fixtures, dict) or not base_fixtures:
        raise ValueError("baseline digest report has no fixtures")
    base_keys = sorted(base_fixtures.keys())
    mismatches: list[str] = []

    for report in reports[1:]:
        target = report.get("target", "unknown")
        fixtures = report.get("fixtures")
        if not isinstance(fixtures, dict) or sorted(fixtures.keys()) != base_keys:
            mismatches.append(f"{target}: fixture set mismatch vs {baseline.get('target')}")
            continue
        for name in base_keys:
            if fixtures[name].get("sha256") != base_fixtures[name].get("sha256"):
                mismatches.append(
                    f"{target}/{name}: {fixtures[name].get('sha256')} != "
                    f"{baseline.get('target')}/{name}: {base_fixtures[name].get('sha256')}"
                )
            if fixtures[name].get("bytes") != base_fixtures[name].get("bytes"):
                mismatches.append(
                    f"{target}/{name}: byte length {fixtures[name].get('bytes')} != "
                    f"{base_fixtures[name].get('bytes')}"
                )

    if mismatches:
        raise ValueError("cross-platform deterministic digest mismatch: " + "; ".join(mismatches))

    return {
        "passed": True,
        "targets_compared": [r.get("target", "unknown") for r in reports],
        "fixture_count": len(base_keys),
    }


def verify_local(cli_bin: Path, worker_bin: Path) -> dict[str, Any]:
    cli_bin = cli_bin.resolve()
    worker_bin = worker_bin.resolve()
    digests: dict[str, str] = {}
    qpdf_bin = shutil.which("qpdf")
    qpdf_checked = False
    pdfium_checked = False

    with tempfile.TemporaryDirectory(prefix="m6_det_") as td:
        tmp = Path(td)
        dir_a = tmp / "cwd_a"
        dir_b = tmp / "cwd_b"
        dir_a.mkdir()
        dir_b.mkdir()

        for name in sorted(DETERMINISTIC_FIXTURES):
            html = DETERMINISTIC_FIXTURES[name]
            env_a = dict(os.environ, TZ="UTC", LC_ALL="C.UTF-8")
            env_b = dict(os.environ, TZ="America/Sao_Paulo", LC_ALL="C")
            env_c = dict(os.environ, TZ="Asia/Tokyo", LC_ALL="C.UTF-8")

            pdf_a = _render_via_cli(cli_bin, html, env=env_a, cwd=dir_a)
            pdf_b = _render_via_cli(cli_bin, html, env=env_b, cwd=dir_b)
            pdf_c = _render_via_cli(cli_bin, html, env=env_c, cwd=dir_a)
            assert pdf_a == pdf_b == pdf_c, f"fixture {name} varied across TZ/LC_ALL/cwd"
            assert b"/CreationDate" not in pdf_a and b"/ModDate" not in pdf_a

            # Verify identical SHA-256 via pdf-worker --session --native --deterministic
            b64 = base64.b64encode(html).decode("ascii")
            req = json.dumps(
                {
                    "type": "render",
                    "job_id": f"det-{name}",
                    "html_base64": b64,
                    "deterministic": True,
                }
            ) + "\n"
            w_proc = subprocess.run(
                [str(worker_bin), "--session", "--native", "--deterministic"],
                input=req.encode("utf-8"),
                capture_output=True,
                timeout=30,
                check=False,
            )
            assert w_proc.returncode == 0, w_proc.stderr.decode("utf-8", errors="replace")
            nl = w_proc.stdout.index(b"\n")
            meta = json.loads(w_proc.stdout[:nl].decode("utf-8"))
            assert meta["status"] == "ok", f"worker failed for {name}: {meta}"
            w_pdf = w_proc.stdout[nl + 1 : nl + 1 + int(meta["pdf_bytes"])]
            assert w_pdf == pdf_a, f"worker SHA-256 mismatch vs CLI for {name}"
            assert meta["sha256"] == _sha256(pdf_a)

            # Structural validation via pypdf, ferrink --iso32000, optional qpdf and pdfium.
            reader = PdfReader(io.BytesIO(pdf_a), strict=True)
            assert len(reader.pages) >= 1
            pdf_path = tmp / f"{name}.pdf"
            pdf_path.write_bytes(pdf_a)

            iso_proc = subprocess.run(
                [str(cli_bin), "validate", str(pdf_path), "--iso32000", "--json"],
                capture_output=True,
                timeout=15,
                check=False,
            )
            assert iso_proc.returncode == 0, f"ISO 32000 failed for {name}: {iso_proc.stderr.decode()}"

            if qpdf_bin:
                q_proc = subprocess.run(
                    [qpdf_bin, "--check", str(pdf_path)],
                    capture_output=True,
                    timeout=15,
                    check=False,
                )
                assert q_proc.returncode == 0, f"qpdf --check failed for {name}: {q_proc.stderr.decode()}"
                qpdf_checked = True

            if pdfium is not None:
                doc = pdfium.PdfDocument(str(pdf_path))
                assert len(doc) >= 1
                page = doc[0]
                text = page.get_textpage().get_text_range()
                assert len(text.strip()) > 0, f"PDFium extracted empty text for {name}"
                bitmap = page.render(scale=1.0).to_pil()
                assert bitmap.width > 0 and bitmap.height > 0
                doc.close()
                pdfium_checked = True

            digests[name] = _sha256(pdf_a)

        # Privacy & offline-by-default check on failing CLI and worker renders.
        hits: list[str] = []

        class CanaryHandler(http.server.BaseHTTPRequestHandler):
            def do_GET(self) -> None:  # noqa: N802
                hits.append(self.path)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b"canary")

            def log_message(self, format: str, *args: Any) -> None:
                return

        server = http.server.HTTPServer(("127.0.0.1", 0), CanaryHandler)
        port = server.server_address[1]
        t = threading.Thread(target=server.serve_forever, daemon=True)
        t.start()
        try:
            canary_email = "alice.privacy@example.com"
            canary_cpf = "123.456.789-01"
            canary_secret = "S3CR3T_TOK_999"
            fail_html = (
                f'<!doctype html><html><body><img src="http://admin:{canary_secret}@127.0.0.1:{port}/p'
                f'?email={canary_email}&cpf={canary_cpf}"/></body></html>'
            ).encode("utf-8")
            diag_path = tmp / "fail-diag.json"
            cli_fail = subprocess.run(
                [str(cli_bin), "render", "-", "-o", str(tmp / "never.pdf"), "--diagnostics-json", str(diag_path)],
                input=fail_html,
                capture_output=True,
                timeout=15,
                check=False,
            )
            assert cli_fail.returncode != 0
            assert len(hits) == 0, f"CLI made unauthorized network request: {hits}"
            err_text = cli_fail.stderr.decode("utf-8", errors="replace")
            diag_text = diag_path.read_text(encoding="utf-8")
            for needle in (canary_email, canary_cpf, canary_secret):
                assert needle not in err_text, f"CLI stderr leaked {needle}"
                assert needle not in diag_text, f"CLI diagnostics JSON leaked {needle}"

            w_fail_req = json.dumps(
                {
                    "type": "render",
                    "job_id": f"job-{canary_email}",
                    "tenant_id": f"tenant-{canary_cpf}",
                    "html_base64": base64.b64encode(fail_html).decode("ascii"),
                }
            ) + "\n"
            w_fail = subprocess.run(
                [str(worker_bin), "--session", "--native", "--log-json"],
                input=w_fail_req.encode("utf-8"),
                capture_output=True,
                timeout=15,
                check=False,
            )
            assert w_fail.returncode == 0
            assert len(hits) == 0, f"worker made unauthorized network request: {hits}"
            w_out = w_fail.stdout.decode("utf-8", errors="replace").strip()
            w_err = w_fail.stderr.decode("utf-8", errors="replace")
            w_frame = json.loads(w_out)
            assert w_frame["status"] == "error"
            assert w_frame["job_id"] == f"job-{canary_email}"
            w_error_json = json.dumps(w_frame["error"])
            for needle in (canary_email, canary_cpf, canary_secret):
                assert needle not in w_error_json, f"worker error payload leaked {needle}"
                assert needle not in w_err, f"worker stderr log leaked {needle}"
        finally:
            server.shutdown()
            server.server_close()

    return {
        "passed": True,
        "fixture_digests": digests,
        "qpdf_checked": qpdf_checked,
        "pdfium_checked": pdfium_checked,
        "network_hits": 0,
        "pii_leaks": 0,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Determinism and privacy validation for M6")
    parser.add_argument("--mode", choices=["emit", "compare", "verify-local"], required=True)
    parser.add_argument("--cli", type=Path, default=DEFAULT_CLI)
    parser.add_argument("--worker", type=Path, default=DEFAULT_WORKER)
    parser.add_argument("--wasi-wasm", type=Path, default=None)
    parser.add_argument("--wasmtime", default="wasmtime")
    parser.add_argument("--target-label", default=sys.platform)
    parser.add_argument("--output", type=Path, default=None)
    parser.add_argument("inputs", nargs="*", type=Path)
    args = parser.parse_args(argv)

    if args.mode == "emit":
        if args.output is None:
            raise SystemExit("--output is required for --mode emit")
        if args.wasi_wasm is not None:
            report = emit_digests(
                wasi_wasm=args.wasi_wasm,
                wasmtime_bin=args.wasmtime,
                target_label=args.target_label,
            )
        else:
            report = emit_digests(cli_bin=args.cli, target_label=args.target_label)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(report, indent=2))
        return 0

    if args.mode == "compare":
        reports = [json.loads(p.read_text(encoding="utf-8")) for p in args.inputs]
        result = compare_digests(reports)
        if args.output is not None:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(result, indent=2))
        return 0

    if args.output is None:
        raise SystemExit("--output is required for --mode verify-local")
    result = verify_local(args.cli, args.worker)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
