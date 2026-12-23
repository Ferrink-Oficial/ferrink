"""Preflight checker for dedicated isolated Linux benchmark runners.

Verifies the host controls described in docs/en/roadmap/validation.md before
running bench/baseline/dedicated-gate-template.json. Does NOT execute the
benchmark or approve the acceptance gate.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import sys

from bench.cgroup import read_cgroup

DEFAULT_TEMPLATE = Path("bench/baseline/dedicated-gate-template.json")


def _read_text(path: Path) -> str | None:
    try:
        return path.read_text().strip()
    except (OSError, UnicodeError):
        return None


def _check_cpu_governor(cpu_root: Path = Path("/sys/devices/system/cpu")) -> dict:
    governors = {}
    if cpu_root.is_dir():
        for entry in sorted(cpu_root.glob("cpu[0-9]*/cpufreq/scaling_governor")):
            val = _read_text(entry)
            if val is not None:
                governors[entry.parent.parent.name] = val
    if not governors:
        return {
            "ok": False,
            "reason": "cpufreq scaling_governor not exposed (virtualized or container CPU)",
            "governors": {},
        }
    non_perf = {cpu: gov for cpu, gov in governors.items() if gov != "performance"}
    return {
        "ok": len(non_perf) == 0,
        "reason": "all CPUs set to performance" if not non_perf else f"non-performance governors: {sorted(set(non_perf.values()))}",
        "governors": governors,
    }


def _check_cpu_affinity() -> dict:
    online = os.cpu_count()
    if not hasattr(os, "sched_getaffinity"):
        return {
            "ok": False,
            "online_cpus": online,
            "affinity_cpus": None,
            "reason": "os.sched_getaffinity unavailable on this platform",
        }
    try:
        affinity = sorted(os.sched_getaffinity(0))
    except OSError as exc:
        return {
            "ok": False,
            "online_cpus": online,
            "affinity_cpus": None,
            "reason": f"sched_getaffinity failed: {exc}",
        }
    pinned = online is not None and 0 < len(affinity) < online
    return {
        "ok": pinned,
        "online_cpus": online,
        "affinity_cpus": affinity,
        "reason": (
            f"pinned to {len(affinity)}/{online} CPUs"
            if pinned
            else f"unpinned ({len(affinity)}/{online} CPUs visible)"
        ),
    }


def _check_loadavg(path: Path = Path("/proc/loadavg")) -> dict:
    text = _read_text(path)
    if not text:
        return {"ok": False, "load_1m": None, "reason": "loadavg unavailable"}
    try:
        load_1m = float(text.split()[0])
    except (IndexError, ValueError):
        return {"ok": False, "load_1m": None, "reason": f"unparseable loadavg: {text!r}"}
    ok = load_1m <= 0.5
    return {
        "ok": ok,
        "load_1m": load_1m,
        "reason": f"idle (1m load {load_1m:.2f} <= 0.50)" if ok else f"noisy/busy host (1m load {load_1m:.2f} > 0.50)",
    }


def _check_cgroup(
    proc_cgroup: Path = Path("/proc/self/cgroup"),
    mountinfo: Path = Path("/proc/self/mountinfo"),
) -> dict:
    info = read_cgroup(proc_cgroup=proc_cgroup, mountinfo=mountinfo)
    cpu_quota = info.get("cpu_quota_cores")
    mem_limit = info.get("memory_limit_bytes")
    has_cpu_quota = cpu_quota is not None and cpu_quota > 0
    has_mem_limit = mem_limit is not None and mem_limit > 0
    ok = has_cpu_quota and has_mem_limit
    missing = []
    if not has_cpu_quota:
        missing.append("finite CPU quota (cpu.max / cfs_quota_us)")
    if not has_mem_limit:
        missing.append("finite memory limit (memory.max / memory.limit_in_bytes)")
    return {
        "ok": ok,
        "reason": "finite CPU and memory cgroup limits observed" if ok else "missing " + ", ".join(missing),
        "cgroup": info,
    }


def _check_tools(candidate_path: Path) -> dict:
    chromium = shutil.which("chromium") or shutil.which("chromium-browser") or shutil.which("google-chrome")
    found = {
        "candidate": str(candidate_path) if candidate_path.is_file() and os.access(candidate_path, os.X_OK) else None,
        "weasyprint": shutil.which("weasyprint"),
        "chromium": chromium,
        "qpdf": shutil.which("qpdf"),
        "pdfinfo": shutil.which("pdfinfo"),
        "pdftoppm": shutil.which("pdftoppm"),
    }
    missing = [name for name, path in found.items() if not path]
    return {
        "ok": len(missing) == 0,
        "reason": "all benchmark/reference tools present" if not missing else f"missing tools: {', '.join(missing)}",
        "tools": found,
    }


def run_preflight(
    template_path: Path = DEFAULT_TEMPLATE,
    candidate_path: Path = Path("target/release/pdf-worker"),
) -> dict:
    checks = {
        "cgroup_isolation": _check_cgroup(),
        "cpu_affinity": _check_cpu_affinity(),
        "cpu_governor": _check_cpu_governor(),
        "host_load": _check_loadavg(),
        "tools": _check_tools(candidate_path),
    }
    failed = [name for name, item in checks.items() if not item["ok"]]
    template = None
    if template_path.is_file():
        template = json.loads(template_path.read_text())
    return {
        "status": "ready_for_dedicated_gate" if not failed else "not_dedicated_runner",
        "gate_approved": False,
        "failed_checks": failed,
        "checks": checks,
        "template_id": template.get("template_id") if template else None,
        "blocks_issues": template.get("blocks_issues", []) if template else [],
        "execution_commands": template.get("execution_commands", []) if template else [],
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--template", type=Path, default=DEFAULT_TEMPLATE)
    parser.add_argument("--candidate", type=Path, default=Path("target/release/pdf-worker"))
    parser.add_argument("--output", type=Path, default=None, help="Optional JSON output path")
    args = parser.parse_args(argv)

    report = run_preflight(template_path=args.template, candidate_path=args.candidate)
    payload = json.dumps(report, indent=2)
    if args.output is not None:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(payload + "\n")
    print(payload)
    return 0 if report["status"] == "ready_for_dedicated_gate" else 1


if __name__ == "__main__":
    sys.exit(main())
