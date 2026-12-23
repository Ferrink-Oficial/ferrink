"""Release engineering tools: CycloneDX SBOM, provenance manifest, verification, and rollout."""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import random
import select
import signal
import subprocess
import sys
import time
import tomllib
from pathlib import Path
from typing import Any


REPO_ROOT = Path(__file__).resolve().parent.parent


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def parse_rust_toolchain(path: Path) -> str:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    return str(data.get("toolchain", {}).get("channel", "unknown"))


def parse_deny_policy(path: Path) -> dict[str, Any]:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    return {
        "allowed_licenses": list(data.get("licenses", {}).get("allow", [])),
        "unknown_registry": data.get("sources", {}).get("unknown-registry", "allow"),
        "unknown_git": data.get("sources", {}).get("unknown-git", "allow"),
    }


def generate_sbom(
    cargo_lock: Path = REPO_ROOT / "Cargo.lock",
    requirements_txt: Path = REPO_ROOT / "requirements.txt",
    rust_toolchain: Path = REPO_ROOT / "rust-toolchain.toml",
    deny_toml: Path = REPO_ROOT / "deny.toml",
    output_path: Path | None = None,
) -> dict[str, Any]:
    """Generates a deterministic CycloneDX 1.5 JSON SBOM from pinned lockfiles."""
    lock_data = tomllib.loads(cargo_lock.read_text(encoding="utf-8"))
    deny_policy = parse_deny_policy(deny_toml)
    toolchain = parse_rust_toolchain(rust_toolchain)

    components: list[dict[str, Any]] = []
    for pkg in sorted(
        lock_data.get("package", []),
        key=lambda p: (str(p.get("name", "")), str(p.get("version", ""))),
    ):
        name = str(pkg["name"])
        version = str(pkg["version"])
        comp: dict[str, Any] = {
            "type": "library",
            "bom-ref": f"pkg:cargo/{name}@{version}",
            "name": name,
            "version": version,
            "purl": f"pkg:cargo/{name}@{version}",
        }
        if "checksum" in pkg:
            comp["hashes"] = [{"alg": "SHA-256", "content": str(pkg["checksum"])}]
        if "source" in pkg:
            comp["externalReferences"] = [{"type": "distribution", "url": str(pkg["source"])}]
        components.append(comp)

    if requirements_txt.exists():
        for raw_line in sorted(requirements_txt.read_text(encoding="utf-8").splitlines()):
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            if "==" in line:
                name, version = line.split("==", 1)
                components.append(
                    {
                        "type": "library",
                        "bom-ref": f"pkg:pypi/{name}@{version}",
                        "name": name,
                        "version": version,
                        "purl": f"pkg:pypi/{name}@{version}",
                    }
                )

    sbom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": "pdf-render",
                "version": "0.1.0",
            },
            "properties": [
                {"name": "rust-toolchain", "value": toolchain},
                {
                    "name": "allowed-licenses",
                    "value": ",".join(deny_policy["allowed_licenses"]),
                },
                {"name": "cargo-lock-sha256", "value": sha256_file(cargo_lock)},
            ],
        },
        "components": components,
    }

    if output_path is not None:
        output_path.parent.mkdir(parents=True, exist_ok=True)
        output_path.write_text(json.dumps(sbom, indent=2) + "\n", encoding="utf-8")
    return sbom


def current_git_commit(repo_root: Path = REPO_ROOT) -> str:
    res = subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=repo_root,
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode == 0:
        return res.stdout.strip()
    return "unknown"


def generate_manifest(
    binary_path: Path,
    sbom_path: Path,
    slo_policy_path: Path = REPO_ROOT / "release" / "slo-policy.json",
    cargo_lock: Path = REPO_ROOT / "Cargo.lock",
    deny_toml: Path = REPO_ROOT / "deny.toml",
    rust_toolchain: Path = REPO_ROOT / "rust-toolchain.toml",
    rollback_target_sha256: str | None = None,
    output_path: Path | None = None,
    repo_root: Path = REPO_ROOT,
) -> dict[str, Any]:
    """Generates a provenance & release manifest binding binary, SBOM, SLOs, and rollback target."""
    if not binary_path.is_file():
        raise FileNotFoundError(f"worker binary not found: {binary_path}")
    if not sbom_path.is_file():
        raise FileNotFoundError(f"SBOM file not found: {sbom_path}")

    binary_sha = sha256_file(binary_path)
    manifest = {
        "schema_version": 1,
        "artifact": {
            "name": "pdf-worker",
            "path": str(binary_path),
            "sha256": binary_sha,
            "size_bytes": binary_path.stat().st_size,
        },
        "provenance": {
            "git_commit": current_git_commit(repo_root),
            "rust_toolchain": parse_rust_toolchain(rust_toolchain),
            "cargo_lock_sha256": sha256_file(cargo_lock),
            "deny_toml_sha256": sha256_file(deny_toml),
            "sbom_sha256": sha256_file(sbom_path),
            "slo_policy_sha256": sha256_file(slo_policy_path),
        },
        "rollback_target": {
            "name": "pdf-worker-previous",
            "sha256": rollback_target_sha256 or binary_sha,
        },
        "dependency_policy": parse_deny_policy(deny_toml),
    }
    if output_path is not None:
        output_path.parent.mkdir(parents=True, exist_ok=True)
        output_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


def verify_manifest(
    manifest_path: Path,
    binary_path: Path,
    sbom_path: Path,
    slo_policy_path: Path = REPO_ROOT / "release" / "slo-policy.json",
    cargo_lock: Path = REPO_ROOT / "Cargo.lock",
    deny_toml: Path = REPO_ROOT / "deny.toml",
    rust_toolchain: Path = REPO_ROOT / "rust-toolchain.toml",
) -> dict[str, Any]:
    """Verifies release manifest integrity, SLO schema, and dependency policy. Fails closed."""
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    errors: list[str] = []

    if manifest.get("schema_version") != 1:
        errors.append("unsupported manifest schema_version")

    artifact = manifest.get("artifact", {})
    expected_bin_sha = artifact.get("sha256")
    if not binary_path.is_file():
        errors.append(f"missing worker binary: {binary_path}")
    else:
        if sha256_file(binary_path) != expected_bin_sha:
            errors.append("worker binary sha256 mismatch")
        if artifact.get("size_bytes") != binary_path.stat().st_size:
            errors.append("worker binary size_bytes mismatch")

    prov = manifest.get("provenance", {})
    if prov.get("rust_toolchain") != parse_rust_toolchain(rust_toolchain):
        errors.append("provenance rust_toolchain mismatch")
    checks = [
        ("cargo_lock_sha256", cargo_lock),
        ("deny_toml_sha256", deny_toml),
        ("sbom_sha256", sbom_path),
        ("slo_policy_sha256", slo_policy_path),
    ]
    for field, path in checks:
        if not path.is_file():
            errors.append(f"missing provenance file: {path}")
        elif prov.get(field) != sha256_file(path):
            errors.append(f"provenance mismatch for {field}")

    rollback_sha = manifest.get("rollback_target", {}).get("sha256", "")
    is_hex_64 = (
        isinstance(rollback_sha, str)
        and len(rollback_sha) == 64
        and all(c in "0123456789abcdef" for c in rollback_sha.lower())
    )
    if not is_hex_64:
        errors.append("invalid or missing rollback_target.sha256")

    slo = json.loads(slo_policy_path.read_text(encoding="utf-8"))
    for key in ("slos", "limits", "rollout"):
        if key not in slo:
            errors.append(f"SLO policy missing section: {key}")
    if "rollout" in slo and "auto_rollback_on" not in slo["rollout"]:
        errors.append("SLO policy missing rollout.auto_rollback_on")

    expected_dep = parse_deny_policy(deny_toml)
    if manifest.get("dependency_policy") != expected_dep:
        errors.append("manifest dependency_policy does not match deny.toml")
    if expected_dep.get("unknown_registry") != "deny" or expected_dep.get("unknown_git") != "deny":
        errors.append("dependency policy must deny unknown_registry and unknown_git")

    if errors:
        raise ValueError("manifest verification failed: " + "; ".join(errors))
    return {"verified": True, "artifact_sha256": expected_bin_sha, "rollback_sha256": rollback_sha}


def _run_session_batch(
    worker_cmd: list[str],
    html_samples: list[bytes],
    deadline_s: float = 30.0,
) -> list[dict[str, Any]]:
    """Executes a batch of HTML jobs against a real pdf-worker --session process.

    All reads from the worker are bounded by an overall deadline: if the
    worker stops producing output, its process group is killed and
    TimeoutError is raised instead of blocking forever.
    """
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

    def kill_group() -> None:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError, OSError):
            try:
                proc.kill()
            except OSError:
                pass
        proc.wait()
        for stream in (proc.stdin, proc.stdout, proc.stderr):
            stream.close()

    def fill() -> bool:
        nonlocal eof
        if eof:
            return False
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            kill_group()
            raise TimeoutError("timed out waiting for worker output")
        ready, _, _ = select.select([proc.stdout.fileno()], [], [], remaining)
        if not ready:
            kill_group()
            raise TimeoutError("timed out waiting for worker output")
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
        index = buf.find(b"\n")
        if index == -1:
            line = bytes(buf)
            buf.clear()
            return line
        line = bytes(buf[: index + 1])
        del buf[: index + 1]
        return line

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

    send_frame({"type": "hello", "version": 1, "client": "release-rollout"})
    hello_ack = json.loads(readline().decode("utf-8"))
    if hello_ack.get("type") != "hello_ack":
        raise RuntimeError(f"unexpected hello response: {hello_ack}")

    results: list[dict[str, Any]] = []
    for idx, html in enumerate(html_samples):
        send_frame(
            {
                "type": "render",
                "job_id": f"rollout-{idx}",
                "html_base64": base64.b64encode(html).decode("ascii"),
            }
        )
        raw_line = readline()
        if not raw_line:
            break
        frame = json.loads(raw_line.decode("utf-8"))
        if frame.get("type") == "result":
            valid_pdf = False
            if frame.get("status") == "ok" and frame.get("pdf_bytes"):
                pdf_bytes = read_exact(int(frame["pdf_bytes"]))
                valid_pdf = pdf_bytes.startswith(b"%PDF-") and b"%%EOF" in pdf_bytes[-32:]
            results.append(
                {
                    "job_id": frame.get("job_id"),
                    "status": frame.get("status"),
                    "valid_pdf": valid_pdf,
                    "duration_ms": frame.get("duration_ms", 0),
                }
            )

    send_frame({"type": "shutdown"})
    proc.stdin.close()
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        kill_group()
        proc.wait(timeout=5)
        raise
    return results


def _p95_ms(results: list[dict[str, Any]]) -> float:
    if not results:
        return 0.0
    durations = sorted(float(r.get("duration_ms", 0)) for r in results)
    idx = min(len(durations) - 1, max(0, int(0.95 * (len(durations) - 1))))
    return durations[idx]


def run_rollout_exercise(
    baseline_cmd: list[str],
    candidate_cmd: list[str],
    faulty_candidate_cmd: list[str],
    slo_policy_path: Path = REPO_ROOT / "release" / "slo-policy.json",
    output_path: Path | None = None,
    seed: int = 42,
) -> dict[str, Any]:
    """Runs shadow, canary, and fault-injected automatic rollback against real worker processes."""
    slo = json.loads(slo_policy_path.read_text(encoding="utf-8"))
    rollout_cfg = slo["rollout"]
    canary_steps = [int(p) for p in rollout_cfg["canary_steps_percent"]]
    min_samples = int(rollout_cfg["min_samples_per_step"])
    rollback_rules = rollout_cfg["auto_rollback_on"]
    max_error_rate = float(rollback_rules["error_rate_above"])
    max_invalid = int(rollback_rules["invalid_pdf_count_above"])
    max_p95_ratio = float(rollback_rules["p95_regression_ratio_above"])

    total_samples = max(10, min_samples * 2)
    samples = [
        f"<!doctype html><html><body><h1>Doc {i}</h1><p>Rollout sample {i}</p></body></html>".encode(
            "utf-8"
        )
        for i in range(total_samples)
    ]

    # Phase 1: Shadow mode (both execute; baseline serves, candidate observed).
    shadow_base = _run_session_batch(baseline_cmd, samples)
    shadow_cand = _run_session_batch(candidate_cmd, samples)
    shadow_ok = all(r["status"] == "ok" and r["valid_pdf"] for r in shadow_base) and all(
        r["status"] == "ok" and r["valid_pdf"] for r in shadow_cand
    )
    baseline_p95 = max(1.0, _p95_ms(shadow_base))

    # Phase 2: Canary steps from slo-policy.json, enforcing min_samples_per_step and all rollback rules.
    rng = random.Random(seed)
    canary_phases: list[dict[str, Any]] = []
    for pct in canary_steps:
        if pct >= 100:
            cand_indices = list(range(len(samples)))
        else:
            cand_indices = [i for i in range(len(samples)) if rng.randint(1, 100) <= pct]
            while len(cand_indices) < min_samples and len(cand_indices) < len(samples):
                for i in range(len(samples)):
                    if i not in cand_indices:
                        cand_indices.append(i)
                        if len(cand_indices) >= min_samples:
                            break
        base_indices = [i for i in range(len(samples)) if i not in cand_indices]
        cand_res = _run_session_batch(candidate_cmd, [samples[i] for i in cand_indices])
        base_res = _run_session_batch(baseline_cmd, [samples[i] for i in base_indices]) if base_indices else []
        invalid_count = sum(1 for r in cand_res if r["status"] != "ok" or not r["valid_pdf"])
        error_rate = invalid_count / max(1, len(cand_res))
        cand_p95 = _p95_ms(cand_res)
        p95_ratio = cand_p95 / baseline_p95
        slo_passed = (
            len(cand_res) >= min_samples
            and error_rate <= max_error_rate
            and invalid_count <= max_invalid
            and p95_ratio <= max_p95_ratio
        )
        canary_phases.append(
            {
                "percent": pct,
                "candidate_jobs": len(cand_res),
                "baseline_jobs": len(base_res),
                "candidate_error_rate": error_rate,
                "invalid_pdf_count": invalid_count,
                "candidate_p95_ms": cand_p95,
                "p95_ratio": round(p95_ratio, 3),
                "slo_passed": slo_passed,
            }
        )

    # Phase 3: Fault injection -> automatic rollback -> recovery on baseline.
    fault_res = _run_session_batch(faulty_candidate_cmd, samples)
    fault_invalid = sum(1 for r in fault_res if r["status"] != "ok" or not r["valid_pdf"])
    fault_error_rate = fault_invalid / max(1, len(fault_res))
    rollback_triggered = (fault_error_rate > max_error_rate) or (fault_invalid > max_invalid)

    recovery_res = _run_session_batch(baseline_cmd, samples) if rollback_triggered else []
    recovery_ok = bool(recovery_res) and all(
        r["status"] == "ok" and r["valid_pdf"] for r in recovery_res
    )

    audit = {
        "schema_version": 1,
        "timestamp_unix": int(time.time()),
        "seed": seed,
        "slo_policy_id": slo["policy_id"],
        "shadow": {
            "jobs": len(samples),
            "baseline_all_valid": all(r["valid_pdf"] for r in shadow_base),
            "candidate_all_valid": all(r["valid_pdf"] for r in shadow_cand),
            "passed": shadow_ok,
        },
        "canary": canary_phases,
        "fault_injection_rollback": {
            "faulty_jobs": len(fault_res),
            "fault_error_rate": fault_error_rate,
            "rollback_triggered": rollback_triggered,
            "recovery_jobs": len(recovery_res),
            "recovery_all_valid": recovery_ok,
        },
        "passed": shadow_ok
        and all(p["slo_passed"] for p in canary_phases)
        and rollback_triggered
        and recovery_ok,
    }
    audit_bytes = json.dumps(audit, sort_keys=True).encode("utf-8")
    audit["evidence_sha256"] = hashlib.sha256(audit_bytes).hexdigest()

    if output_path is not None:
        output_path.parent.mkdir(parents=True, exist_ok=True)
        output_path.write_text(json.dumps(audit, indent=2) + "\n", encoding="utf-8")
    return audit


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="pdf-render release engineering tools")
    sub = parser.add_subparsers(dest="command", required=True)

    p_sbom = sub.add_parser("generate-sbom")
    p_sbom.add_argument("--output", type=Path, required=True)

    p_man = sub.add_parser("generate-manifest")
    p_man.add_argument("--binary", type=Path, required=True)
    p_man.add_argument("--sbom", type=Path, required=True)
    p_man.add_argument("--output", type=Path, required=True)
    p_man.add_argument("--rollback-sha256", type=str, default=None)

    p_ver = sub.add_parser("verify-manifest")
    p_ver.add_argument("--manifest", type=Path, required=True)
    p_ver.add_argument("--binary", type=Path, required=True)
    p_ver.add_argument("--sbom", type=Path, required=True)

    p_roll = sub.add_parser("rollout")
    p_roll.add_argument("--binary", type=Path, required=True)
    p_roll.add_argument("--output", type=Path, required=True)

    args = parser.parse_args(argv)
    if args.command == "generate-sbom":
        generate_sbom(output_path=args.output)
        return 0
    if args.command == "generate-manifest":
        generate_manifest(
            binary_path=args.binary,
            sbom_path=args.sbom,
            rollback_target_sha256=args.rollback_sha256,
            output_path=args.output,
        )
        return 0
    if args.command == "verify-manifest":
        res = verify_manifest(
            manifest_path=args.manifest,
            binary_path=args.binary,
            sbom_path=args.sbom,
        )
        print(json.dumps(res, indent=2))
        return 0
    if args.command == "rollout":
        base = [str(args.binary), "--session", "--native"]
        # Fault-injected candidate runs with max-pdf-bytes=10 so every render fails SLOs cleanly.
        faulty = [str(args.binary), "--session", "--native", "--max-pdf-bytes", "10"]
        audit = run_rollout_exercise(base, base, faulty, output_path=args.output)
        return 0 if audit["passed"] else 1
    return 2


if __name__ == "__main__":
    sys.exit(main())
