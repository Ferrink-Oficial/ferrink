"""Macro resilience validation suite for M6 (sandbox, limits, session protocol, ops, release, determinism)."""

from __future__ import annotations

import argparse
import base64
import faulthandler
import hashlib
import http.server
import io
import json
import os
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path
from typing import Any

from pypdf import PdfReader

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from bench.release import (  # noqa: E402
    generate_manifest,
    generate_sbom,
    run_rollout_exercise,
    verify_manifest,
)
from tests.determinism_privacy_validation import (  # noqa: E402
    verify_local as verify_determinism_privacy,
)

DEFAULT_WORKER = REPO_ROOT / "target" / "release" / "pdf-worker"
DEFAULT_CLI = REPO_ROOT / "target" / "release" / "ferrink"


def _kill_process_group(proc: subprocess.Popen) -> None:
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError, OSError):
        try:
            proc.kill()
        except OSError:
            pass


class PipeReader:
    """Line/exact reader over an unbuffered pipe with an overall deadline.

    Plain ``readline()`` on a worker's stdout blocks forever if the worker
    stops producing output without exiting, which hangs CI until the job
    timeout discards the log. On expiry the worker's process group is
    killed and TimeoutError is raised so the failure is fast and visible.
    """

    def __init__(self, proc: subprocess.Popen, deadline_s: float = 30.0):
        self._proc = proc
        self._fd = proc.stdout.fileno()
        self._buf = bytearray()
        self._deadline = time.monotonic() + deadline_s
        self._eof = False

    def _expire(self):
        _kill_process_group(self._proc)
        raise TimeoutError("timed out waiting for worker output")

    def _fill(self) -> bool:
        if self._eof:
            return False
        remaining = self._deadline - time.monotonic()
        if remaining <= 0:
            self._expire()
        ready, _, _ = select.select([self._fd], [], [], remaining)
        if not ready:
            self._expire()
        chunk = os.read(self._fd, 65536)
        if not chunk:
            self._eof = True
            return False
        self._buf += chunk
        return True

    def readline(self) -> bytes:
        while b"\n" not in self._buf:
            if not self._fill():
                break
        index = self._buf.find(b"\n")
        if index == -1:
            line = bytes(self._buf)
            self._buf.clear()
            return line
        line = bytes(self._buf[: index + 1])
        del self._buf[: index + 1]
        return line

    def read_exact(self, count: int) -> bytes:
        while len(self._buf) < count:
            if not self._fill():
                break
        out = bytes(self._buf[:count])
        del self._buf[:count]
        return out


def has_bwrap_mount_support() -> bool:
    try:
        result = subprocess.run(
            ["bwrap", "--ro-bind", "/", "/", "--unshare-net", "true"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, timeout=5, check=False,
        )
        return result.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def has_net_ns_support() -> bool:
    for cmd in (
        ["bwrap", "--ro-bind", "/", "/", "--unshare-net", "true"],
        ["unshare", "-r", "-n", "true"],
    ):
        try:
            res = subprocess.run(
                cmd, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, timeout=5, check=False,
            )
            if res.returncode == 0:
                return True
        except (OSError, subprocess.TimeoutExpired):
            continue
    return False


def assert_valid_pdf_bytes(pdf_bytes: bytes) -> int:
    assert pdf_bytes.startswith(b"%PDF-"), "missing %PDF- header"
    reader = PdfReader(io.BytesIO(pdf_bytes))
    assert len(reader.pages) >= 1, "PDF has zero pages"
    return len(reader.pages)


def macro_sandbox_and_isolation(worker_bin: Path, require_net_ns: bool) -> dict[str, Any]:
    net_ns_available = has_net_ns_support()
    mount_ns_available = has_bwrap_mount_support()
    if require_net_ns and not net_ns_available:
        raise RuntimeError("--require-net-ns set, but bwrap/unshare -r -n is unavailable")

    hits: list[str] = []

    class CanaryHandler(http.server.BaseHTTPRequestHandler):
        def do_GET(self) -> None:  # noqa: N802
            hits.append(self.path)
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"ssrf-canary")

        def log_message(self, format: str, *args: Any) -> None:
            return

    server = http.server.HTTPServer(("127.0.0.1", 0), CanaryHandler)
    port = server.server_address[1]
    srv_thread = threading.Thread(target=server.serve_forever, daemon=True)
    srv_thread.start()

    try:
        with tempfile.TemporaryDirectory(prefix="m6_sandbox_") as td:
            tmp = Path(td)
            job_dir = tmp / "job1"
            job_dir.mkdir()
            asset_dir = tmp / "assets"
            asset_dir.mkdir()
            secret_file = tmp / "other_tenant_secret.txt"
            secret_file.write_text("SECRET_TENANT_DATA", encoding="utf-8")

            ok_html = job_dir / "ok.html"
            ok_html.write_text(
                "<!doctype html><html><body><h1>Sandboxed OK</h1></body></html>",
                encoding="utf-8",
            )
            ssrf_html = job_dir / "ssrf.html"
            ssrf_html.write_text(
                f'<!doctype html><html><body><img src="http://127.0.0.1:{port}/leak"/></body></html>',
                encoding="utf-8",
            )

            sandbox_flags = ["--sandbox", "--job-dir", str(job_dir)]
            if net_ns_available:
                sandbox_flags.append("--require-net-ns")
            sandbox_flags.extend(["--allow-ro-path", str(asset_dir), "--"])

            # 1. Valid native render inside sandbox
            req_ok = (json.dumps({"path": str(ok_html)}) + "\n").encode("utf-8")
            env = dict(os.environ)
            env["AZURE_CLIENT_SECRET"] = "must-be-scrubbed"
            res_ok = subprocess.run(
                [str(worker_bin), *sandbox_flags, str(worker_bin), "--native", "--allow-asset-dir", str(asset_dir)],
                input=req_ok,
                capture_output=True,
                env=env,
                timeout=15,
                check=False,
            )
            assert res_ok.returncode == 0, f"sandboxed native ok failed: {res_ok.stderr.decode()}"
            nl = res_ok.stdout.index(b"\n")
            size = int(res_ok.stdout[:nl].decode("ascii"))
            pdf_bytes = res_ok.stdout[nl + 1 : nl + 1 + size]
            pages = assert_valid_pdf_bytes(pdf_bytes)

            # 2. SSRF attempt inside sandbox (native)
            req_ssrf = (json.dumps({"path": str(ssrf_html)}) + "\n").encode("utf-8")
            res_ssrf = subprocess.run(
                [str(worker_bin), *sandbox_flags, str(worker_bin), "--native"],
                input=req_ssrf,
                capture_output=True,
                env=env,
                timeout=15,
                check=False,
            )
            assert res_ssrf.returncode != 0, "native SSRF must fail strict"
            assert len(hits) == 0, f"native SSRF hit canary server: {hits}"

            # 3. Cross-job secret read attempts (native + delegate)
            cross_html = job_dir / "cross.html"
            cross_html.write_text(
                f'<!doctype html><html><body><img src="{secret_file}"/></body></html>',
                encoding="utf-8",
            )
            res_cross_native = subprocess.run(
                [str(worker_bin), *sandbox_flags, str(worker_bin), "--native", "--allow-asset-dir", str(asset_dir)],
                input=(json.dumps({"path": str(cross_html)}) + "\n").encode("utf-8"),
                capture_output=True,
                env=env,
                timeout=15,
                check=False,
            )
            assert res_cross_native.returncode != 0, "native cross-job file read must fail"
            assert b"SECRET_TENANT_DATA" not in res_cross_native.stdout

            if mount_ns_available:
                # Inside bwrap mount namespace, secret_file outside job_dir/asset_dir is invisible.
                cross_del_py = f"open({str(secret_file)!r}, 'rb').read()"
                res_cross_del = subprocess.run(
                    [str(worker_bin), *sandbox_flags, sys.executable, "-c", cross_del_py],
                    input=b"",
                    capture_output=True,
                    env=env,
                    timeout=15,
                    check=False,
                )
                assert res_cross_del.returncode != 0, "sandboxed delegate must not read other job secret"

            # 4. Unconditional env-scrubbing check inside sandbox
            env_probe_py = (
                "import os; "
                "assert os.environ.get('AZURE_CLIENT_SECRET') is None, 'env secret leaked'"
            )
            res_env = subprocess.run(
                [str(worker_bin), *sandbox_flags, sys.executable, "-c", env_probe_py],
                input=b"",
                capture_output=True,
                env=env,
                timeout=15,
                check=False,
            )
            assert res_env.returncode == 0, f"env scrubbing failed: {res_env.stderr.decode()}"

            # 5. Delegate fallback network isolation probe
            if net_ns_available:
                net_probe_py = (
                    "import urllib.request; "
                    f"urllib.request.urlopen('http://127.0.0.1:{port}/delegate', timeout=1)"
                )
                res_del = subprocess.run(
                    [str(worker_bin), *sandbox_flags, sys.executable, "-c", net_probe_py],
                    input=b"",
                    capture_output=True,
                    env=env,
                    timeout=15,
                    check=False,
                )
                assert res_del.returncode != 0, "delegate network access must fail in net ns"
                assert len(hits) == 0, f"canary server received unauthorized hits: {hits}"

            return {
                "passed": True,
                "net_ns_available": net_ns_available,
                "mount_ns_verified": mount_ns_available,
                "canary_hits": len(hits),
                "ok_pdf_pages": pages,
            }
    finally:
        server.shutdown()
        server.server_close()


def macro_external_limits_and_recovery(worker_bin: Path) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="m6_limits_") as td:
        tmp = Path(td)
        job_dir = tmp / "job_timeout"
        job_dir.mkdir()

        # 1. External wall-clock timeout kills hung delegate
        t0 = time.monotonic()
        res_to = subprocess.run(
            [
                str(worker_bin),
                "--sandbox",
                "--job-dir",
                str(job_dir),
                "--wall-timeout-ms",
                "400",
                "--",
                sys.executable,
                "-c",
                "import time; time.sleep(10)",
            ],
            input=b"",
            capture_output=True,
            timeout=10,
            check=False,
        )
        elapsed = time.monotonic() - t0
        assert res_to.returncode != 0, "timed out worker must return non-zero"
        assert elapsed < 5.0, f"timeout took too long: {elapsed:.2f}s"

        # 2. Excessive memory kill under --sandbox --memory-bytes (128 MiB)
        res_oom = subprocess.run(
            [
                str(worker_bin),
                "--sandbox",
                "--job-dir",
                str(job_dir),
                "--memory-bytes",
                str(128 * 1024 * 1024),
                "--wall-timeout-ms",
                "5000",
                "--",
                sys.executable,
                "-c",
                "x = bytearray(300 * 1024 * 1024)",
            ],
            input=b"",
            capture_output=True,
            timeout=10,
            check=False,
        )
        assert res_oom.returncode != 0, "excessive memory child must fail under --memory-bytes"

        # 3. Session survives SVG <use> bomb, PNG decompression bomb, and colspan/nested-table bomb + recovers
        defs = ['<g id="g0"><rect width="1" height="1"/></g>']
        for i in range(1, 18):
            defs.append(f'<g id="g{i}"><use href="#g{i-1}"/><use href="#g{i-1}"/></g>')
        bomb_html = (
            '<!doctype html><html><body><svg width="20" height="20">'
            f"<defs>{''.join(defs)}</defs><use href=\"#g17\"/></svg></body></html>"
        ).encode("utf-8")

        def _png_chunk(tag: bytes, data: bytes) -> bytes:
            crc = zlib.crc32(tag + data) & 0xFFFFFFFF
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

        png_bomb = (
            b"\x89PNG\r\n\x1a\n"
            + _png_chunk(b"IHDR", struct.pack(">IIBBBBB", 10_000, 10_000, 8, 6, 0, 0, 0))
            + _png_chunk(b"IDAT", zlib.compress(b"\x00"))
            + _png_chunk(b"IEND", b"")
        )
        png_bomb_html = (
            f'<!doctype html><html><body><img src="data:image/png;base64,{base64.b64encode(png_bomb).decode("ascii")}" width="10" height="10"/></body></html>'
        ).encode("utf-8")

        table_bomb_rows = (
            "<tr>" + "".join('<td colspan="1000">x</td>' for _ in range(60)) + "</tr>"
        ) * 4
        table_bomb_html = (
            f"<!doctype html><html><body><table>{table_bomb_rows}</table></body></html>"
        ).encode("utf-8")

        ok_html = b"<!doctype html><html><body><p>Recovered after bombs</p></body></html>"

        reqs = "\n".join(
            [
                json.dumps({"type": "hello", "version": 1}),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "bomb-svg",
                        "html_base64": base64.b64encode(bomb_html).decode("ascii"),
                    }
                ),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "bomb-png",
                        "html_base64": base64.b64encode(png_bomb_html).decode("ascii"),
                    }
                ),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "bomb-table",
                        "html_base64": base64.b64encode(table_bomb_html).decode("ascii"),
                    }
                ),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "after-bombs",
                        "html_base64": base64.b64encode(ok_html).decode("ascii"),
                    }
                ),
                json.dumps({"type": "shutdown"}),
            ]
        ) + "\n"

        proc = subprocess.Popen(
            [str(worker_bin), "--session", "--native"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            start_new_session=True,
        )
        assert proc.stdin and proc.stdout
        proc.stdin.write(reqs.encode("utf-8"))
        proc.stdin.close()

        reader = PipeReader(proc)
        results: dict[str, dict[str, Any]] = {}
        while line := reader.readline():
            frame = json.loads(line.decode("utf-8"))
            if frame.get("type") == "result":
                if frame.get("status") == "ok" and frame.get("pdf_bytes"):
                    pdf = reader.read_exact(int(frame["pdf_bytes"]))
                    assert_valid_pdf_bytes(pdf)
                results[frame["job_id"]] = frame
        assert proc.wait(timeout=15) == 0
        for job_id in ("bomb-svg", "bomb-png", "bomb-table"):
            assert results[job_id]["status"] == "error", f"{job_id} should fail"
            assert results[job_id]["error"]["code"] == "limit_exceeded", results[job_id]
        assert results["after-bombs"]["status"] == "ok"

        return {
            "passed": True,
            "timeout_kill_elapsed_s": round(elapsed, 3),
            "oom_killed": True,
            "bomb_error_codes": {
                k: results[k]["error"]["code"] for k in ("bomb-svg", "bomb-png", "bomb-table")
            },
            "recovered_after_bombs": True,
        }


def macro_session_ordering_and_recovery(worker_bin: Path) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="m6_v2_") as td:
        metrics_path = Path(td) / "metrics.json"
        ok_b64 = base64.b64encode(
            b"<!doctype html><html><body><h1>V2 Macro</h1></body></html>"
        ).decode("ascii")
        bad_b64 = base64.b64encode(
            b'<!doctype html><html><body><div style="display:grid">x</div></body></html>'
        ).decode("ascii")

        lines = [
            json.dumps({"type": "hello", "version": 1, "client": "macro-test"}),
            json.dumps({"type": "ping", "id": "ping-1"}),
            json.dumps({"type": "render", "job_id": "v2-ok-1", "html_base64": ok_b64}),
            json.dumps({"type": "render", "job_id": "v2-err-strict", "html_base64": bad_b64}),
            json.dumps({"type": "render", "job_id": "v2-cancel", "html_base64": ok_b64}),
            json.dumps({"type": "cancel", "job_id": "v2-cancel"}),
            json.dumps({"type": "render", "job_id": "v2-ok-2", "html_base64": ok_b64}),
        ]
        proc = subprocess.Popen(
            [
                str(worker_bin),
                "--session",
                "--native",
                "--log-json",
                "--metrics-file",
                str(metrics_path),
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            start_new_session=True,
        )
        assert proc.stdin and proc.stdout and proc.stderr
        proc.stdin.write(("\n".join(lines) + "\n").encode("utf-8"))
        proc.stdin.close()

        frames: list[dict[str, Any]] = []
        valid_pdfs = 0
        reader = PipeReader(proc)
        while line := reader.readline():
            frame = json.loads(line.decode("utf-8"))
            if frame.get("type") == "result" and frame.get("status") == "ok":
                pdf = reader.read_exact(int(frame["pdf_bytes"]))
                assert_valid_pdf_bytes(pdf)
                valid_pdfs += 1
            frames.append(frame)

        rc = proc.wait(timeout=15)
        assert rc == 0, f"v2 exited with {rc}: {proc.stderr.read().decode()}"
        by_job = {f["job_id"]: f for f in frames if f.get("type") == "result"}
        result_order = [f["job_id"] for f in frames if f.get("type") == "result"]
        assert any(f.get("type") == "hello_ack" for f in frames)
        assert any(f.get("type") == "pong" and f.get("id") == "ping-1" for f in frames)
        assert by_job["v2-ok-1"]["status"] == "ok"
        assert by_job["v2-err-strict"]["status"] == "error"
        assert by_job["v2-err-strict"]["error"]["code"] == "unsupported_feature"
        assert by_job["v2-ok-2"]["status"] == "ok"
        assert result_order.index("v2-ok-1") < result_order.index("v2-err-strict") < result_order.index("v2-ok-2")

        assert metrics_path.is_file()
        metrics = json.loads(metrics_path.read_text(encoding="utf-8"))
        assert metrics["jobs_ok"] >= 2
        assert metrics["jobs_error"] >= 1

        return {
            "passed": True,
            "frames": len(frames),
            "valid_pdfs": valid_pdfs,
            "metrics_jobs_ok": metrics["jobs_ok"],
        }


def macro_operations_crash_and_pii_redaction(worker_bin: Path) -> dict[str, Any]:
    canary_pii = "CANARY-PII-M6-98765"
    canary_email = "ops.canary@example.com"
    canary_cpf = "123.456.789-01"
    canary_tenant = "tenant-secret-acme-98765"
    with tempfile.TemporaryDirectory(prefix="m6_ops_") as td:
        tmp = Path(td)
        html = (
            f"<!doctype html><html><body><p>{canary_pii} {canary_email} {canary_cpf} "
            "Bearer SECRET_TOK</p></body></html>"
        ).encode("utf-8")
        fail_html = (
            f'<!doctype html><html><body><img src="http://user:PASS_CANARY@127.0.0.1:9/x'
            f'?email={canary_email}&cpf={canary_cpf}"/></body></html>'
        ).encode("utf-8")
        b64 = base64.b64encode(html).decode("ascii")
        fail_b64 = base64.b64encode(fail_html).decode("ascii")

        # 1. Verify zero PII / tenant leaks on BOTH success and failure in stderr & stdout
        proc = subprocess.Popen(
            [str(worker_bin), "--session", "--native", "--log-json"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        assert proc.stdin and proc.stdout and proc.stderr
        reqs_pii = "\n".join(
            [
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "pii-ok",
                        "html_base64": b64,
                        "tenant_id": canary_tenant,
                    }
                ),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": f"pii-fail-{canary_email}",
                        "html_base64": fail_b64,
                        "tenant_id": canary_tenant,
                    }
                ),
                json.dumps({"type": "shutdown"}),
            ]
        ) + "\n"
        stdout_bytes, stderr_bytes = proc.communicate(input=reqs_pii.encode("utf-8"), timeout=15)
        assert proc.returncode == 0, f"pii check worker failed: {stderr_bytes.decode('utf-8', errors='replace')}"
        stderr_text = stderr_bytes.decode("utf-8", errors="replace")
        for needle in (canary_pii, canary_email, canary_cpf, canary_tenant, "SECRET_TOK", "PASS_CANARY"):
            assert needle not in stderr_text, f"PII/secret {needle} leaked into stderr logs!"
        # Parse stdout frames, skipping raw PDF payload bytes.
        pos = 0
        saw_ok = False
        saw_err = False
        while pos < len(stdout_bytes):
            nl = stdout_bytes.index(b"\n", pos)
            header_text = stdout_bytes[pos:nl].decode("utf-8")
            frame = json.loads(header_text)
            pos = nl + 1
            if frame.get("status") == "ok" and frame.get("pdf_bytes"):
                pos += int(frame["pdf_bytes"])
                saw_ok = True
            elif frame.get("status") == "error":
                saw_err = True
                for needle in (canary_email, canary_cpf, "PASS_CANARY"):
                    assert needle not in json.dumps(frame.get("error", {})), f"error frame leaked {needle}"
        assert saw_ok and saw_err

        # 2. Real SIGKILL BEFORE write (worker holds exact lock file inside hung delegate)
        ops_dir = tmp / "ops_store"
        src_html = tmp / "hang.html"
        src_html.write_bytes(html)
        hang_delegate = tmp / "hang_delegate.py"
        hang_delegate.write_text("import time\ntime.sleep(30)\n", encoding="utf-8")

        kill_before = subprocess.Popen(
            [
                str(worker_bin),
                "--session",
                "--ops-store",
                str(ops_dir),
                "--delegate",
                sys.executable,
                str(hang_delegate),
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        assert kill_before.stdin
        kill_before.stdin.write(
            (
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "pre-crash",
                        "path": str(src_html),
                        "tenant_id": canary_tenant,
                        "idempotency_key": "idem-sigkill-before",
                    }
                )
                + "\n"
            ).encode("utf-8")
        )
        kill_before.stdin.flush()

        lock_dir = ops_dir / "locks"
        deadline = time.monotonic() + 5.0
        locks: list[Path] = []
        while time.monotonic() < deadline:
            if lock_dir.is_dir():
                locks = list(lock_dir.glob("*.lock"))
                if locks:
                    break
            time.sleep(0.02)
        assert locks, "worker never created lock file before SIGKILL"
        _kill_process_group(kill_before)
        kill_before.wait(timeout=5)
        assert not list((ops_dir / "commits").rglob("*.json")), "no commit should exist before write"

        # 3. Plant uncommitted PDF + stray .tmp alongside stale lock to simulate crash after PDF write
        (ops_dir / "tmp").mkdir(parents=True, exist_ok=True)
        (ops_dir / "tmp" / "stray.pdf.tmp").write_bytes(b"partial")

        # 4. Real SIGKILL AFTER commit before client shutdown, then restart and deliver duplicates
        metrics_json = tmp / "metrics.json"
        metrics_prom = tmp / "metrics.prom"
        kill_after = subprocess.Popen(
            [str(worker_bin), "--session", "--native", "--ops-store", str(ops_dir)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            start_new_session=True,
        )
        assert kill_after.stdin and kill_after.stdout
        kill_after.stdin.write(
            (
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "commit-1",
                        "html_base64": b64,
                        "tenant_id": canary_tenant,
                        "idempotency_key": "idem-macro-1",
                    }
                )
                + "\n"
            ).encode("utf-8")
        )
        kill_after.stdin.flush()
        commit_deadline = time.monotonic() + 5.0
        commits: list[Path] = []
        while time.monotonic() < commit_deadline:
            commits = list((ops_dir / "commits").rglob("*.json"))
            if commits:
                break
            time.sleep(0.02)
        assert commits, "commit manifest was not written"
        _kill_process_group(kill_after)
        kill_after.wait(timeout=5)
        first_manifest = json.loads(commits[0].read_text(encoding="utf-8"))
        assert canary_tenant not in json.dumps(first_manifest), "raw tenant_id leaked in manifest"

        # 5. Restart fresh worker: duplicate hit, mutated-spec conflict, cross-tenant same-key isolation, metrics
        mutated_b64 = base64.b64encode(
            b"<!doctype html><html><body><p>Mutated spec</p></body></html>"
        ).decode("ascii")
        ops_reqs = "\n".join(
            [
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "ops-recover-before-write",
                        "path": str(src_html),
                        "tenant_id": canary_tenant,
                        "idempotency_key": "idem-sigkill-before",
                    }
                ),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "ops-dup-after-kill",
                        "html_base64": b64,
                        "tenant_id": canary_tenant,
                        "idempotency_key": "idem-macro-1",
                    }
                ),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "ops-conflict",
                        "html_base64": mutated_b64,
                        "tenant_id": canary_tenant,
                        "idempotency_key": "idem-macro-1",
                    }
                ),
                json.dumps(
                    {
                        "type": "render",
                        "job_id": "ops-other-tenant",
                        "html_base64": mutated_b64,
                        "tenant_id": "tenant-other-999",
                        "idempotency_key": "idem-macro-1",
                    }
                ),
                json.dumps({"type": "shutdown"}),
            ]
        ) + "\n"

        ops_proc = subprocess.Popen(
            [
                str(worker_bin),
                "--session",
                "--native",
                "--ops-store",
                str(ops_dir),
                "--ops-max-attempts",
                "3",
                "--metrics-file",
                str(metrics_json),
                "--metrics-prometheus-file",
                str(metrics_prom),
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            start_new_session=True,
        )
        assert ops_proc.stdin and ops_proc.stdout
        ops_proc.stdin.write(ops_reqs.encode("utf-8"))
        ops_proc.stdin.close()

        ops_results: dict[str, dict[str, Any]] = {}
        ops_reader = PipeReader(ops_proc)
        while line := ops_reader.readline():
            frame = json.loads(line.decode("utf-8"))
            if frame.get("type") == "result":
                if frame.get("status") == "ok" and frame.get("pdf_bytes"):
                    pdf = ops_reader.read_exact(int(frame["pdf_bytes"]))
                    assert_valid_pdf_bytes(pdf)
                ops_results[frame["job_id"]] = frame

        assert ops_proc.wait(timeout=15) == 0
        assert ops_results["ops-recover-before-write"]["status"] == "ok"
        assert ops_results["ops-dup-after-kill"]["status"] == "ok"
        assert ops_results["ops-dup-after-kill"]["sha256"] == first_manifest["pdf_sha256"]
        assert ops_results["ops-conflict"]["status"] == "error"
        assert ops_results["ops-conflict"]["error"]["code"] == "idempotency_conflict"
        assert ops_results["ops-other-tenant"]["status"] == "ok"
        assert ops_results["ops-other-tenant"]["sha256"] != first_manifest["pdf_sha256"]

        m_json = json.loads(metrics_json.read_text(encoding="utf-8"))
        m_prom = metrics_prom.read_text(encoding="utf-8")
        assert m_json["idempotency_hits_total"] >= 1
        assert m_json["idempotency_conflicts_total"] >= 1
        assert "pdf_worker_idempotency_hits_total 1" in m_prom
        assert "pdf_worker_idempotency_conflicts_total 1" in m_prom

        return {
            "passed": True,
            "pii_leaks": 0,
            "sigkill_before_write_recovered": True,
            "sigkill_after_commit_hit": True,
            "cross_tenant_isolated": True,
            "prometheus_metrics_verified": True,
        }


def macro_release_sbom_provenance_rollout(worker_bin: Path) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="m6_release_") as td:
        tmp = Path(td)
        sbom_path = tmp / "sbom.cdx.json"
        manifest_path = tmp / "release-manifest.json"
        rollout_path = tmp / "rollout-audit.json"

        sbom = generate_sbom(output_path=sbom_path)
        assert sbom["bomFormat"] == "CycloneDX"
        assert len(sbom["components"]) >= 10

        generate_manifest(
            binary_path=worker_bin,
            sbom_path=sbom_path,
            output_path=manifest_path,
        )
        verified = verify_manifest(
            manifest_path=manifest_path,
            binary_path=worker_bin,
            sbom_path=sbom_path,
        )
        assert verified["verified"] is True

        # Negative check: tampered manifest must fail closed
        tampered = json.loads(manifest_path.read_text(encoding="utf-8"))
        tampered["artifact"]["sha256"] = "0" * 64
        tampered_path = tmp / "tampered-manifest.json"
        tampered_path.write_text(json.dumps(tampered), encoding="utf-8")
        try:
            verify_manifest(
                manifest_path=tampered_path,
                binary_path=worker_bin,
                sbom_path=sbom_path,
            )
            raise AssertionError("tampered manifest should have failed verification")
        except ValueError:
            pass

        base = [str(worker_bin), "--session", "--native"]
        faulty = [str(worker_bin), "--session", "--native", "--max-pdf-bytes", "10"]
        audit = run_rollout_exercise(base, base, faulty, output_path=rollout_path)
        assert audit["passed"] is True
        assert audit["fault_injection_rollback"]["rollback_triggered"] is True
        assert audit["fault_injection_rollback"]["recovery_all_valid"] is True

        return {
            "passed": True,
            "sbom_components": len(sbom["components"]),
            "rollout_evidence_sha256": audit["evidence_sha256"],
        }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="M6 macro resilience validation")
    parser.add_argument("--worker", type=Path, default=DEFAULT_WORKER)
    parser.add_argument("--cli", type=Path, default=DEFAULT_CLI)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--require-net-ns", action="store_true")
    parser.add_argument(
        "--sections",
        default="sandbox_isolation,external_limits_recovery,session_ordering,"
        "operations_crash_pii,release_sbom_rollout,determinism_privacy",
        help="Comma-separated subset of sections to run (default: all).",
    )
    args = parser.parse_args(argv)

    if not args.worker.is_file():
        raise FileNotFoundError(f"worker binary not found: {args.worker}")

    # Let the CI timeout wrapper (SIGTERM) dump all thread stacks to the
    # log before exiting, instead of dying silently or core-dumping.
    faulthandler.register(signal.SIGTERM)

    def _section(name, fn):
        print(f"[resilience] {name} ...", flush=True)
        result = fn()
        print(f"[resilience] {name} done", flush=True)
        return result

    section_fns = {
        "sandbox_isolation": lambda: macro_sandbox_and_isolation(
            args.worker, args.require_net_ns
        ),
        "external_limits_recovery": lambda: macro_external_limits_and_recovery(
            args.worker
        ),
        "session_ordering": lambda: macro_session_ordering_and_recovery(
            args.worker
        ),
        "operations_crash_pii": lambda: macro_operations_crash_and_pii_redaction(
            args.worker
        ),
        "release_sbom_rollout": lambda: macro_release_sbom_provenance_rollout(
            args.worker
        ),
        "determinism_privacy": lambda: verify_determinism_privacy(
            args.cli, args.worker
        ),
    }
    selected = [name.strip() for name in args.sections.split(",") if name.strip()]
    unknown = [name for name in selected if name not in section_fns]
    if unknown or not selected:
        raise SystemExit(f"unknown or empty --sections selection: {args.sections!r}")
    if "determinism_privacy" in selected and not args.cli.is_file():
        raise FileNotFoundError(f"CLI binary not found: {args.cli}")

    report = {"schema_version": 1, "worker": str(args.worker)}
    for name in selected:
        report[name] = _section(name, section_fns[name])
    report["passed"] = all(report[name]["passed"] for name in selected)

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
