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
import shlex
import contextlib
import io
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


def _check_template(path: Path) -> tuple[dict, dict | None]:
    """Check the gate template's shape and parse its declared commands without executing them."""
    try:
        template = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(template, dict) or type(template.get("schema_version")) is not int or template["schema_version"] != 1:
            raise ValueError("expected a schema version 1 object")
        for field in ("template_id", "status"):
            if not isinstance(template.get(field), str) or not template[field].strip():
                raise ValueError(f"missing or invalid {field}")
        issues = template.get("blocks_issues")
        if not isinstance(issues, list) or not issues or not all(isinstance(v, str) and v.strip() for v in issues):
            raise ValueError("blocks_issues must be a nonempty list of strings")
        for field in ("acceptance_criteria", "required_workload_dimensions", "population"):
            if not isinstance(template.get(field), dict) or not template[field]:
                raise ValueError(f"missing or invalid {field}")
        required = {
            "acceptance_criteria": {"cost_ratio_upper_bound", "p95_ratio_upper_bound", "confidence", "resamples", "seed", "audit_mode", "audit_sampling_rule", "require_both_compatible_references", "references", "candidate", "exclude_failures_from_denominator"},
            "required_workload_dimensions": {"workload_classes", "load_modes", "temperatures", "concurrency_workers"},
            "population": {"static_cases", "dynamic_cases_pending_m8", "extended_static_optional"},
        }
        for field, keys in required.items():
            if not keys <= template[field].keys():
                raise ValueError(f"incomplete {field}")
        for field in ("required_workload_dimensions", "population"):
            if any(not isinstance(template[field][key], list) or not template[field][key] for key in required[field]):
                raise ValueError(f"invalid lists in {field}")
        criteria = template["acceptance_criteria"]
        if (any(type(criteria[k]) not in (int, float) or not 0 < criteria[k] <= 1 for k in ("cost_ratio_upper_bound", "p95_ratio_upper_bound", "confidence"))
            or type(criteria["resamples"]) is not int or criteria["resamples"] < 1
            or type(criteria["seed"]) is not int
            or criteria["audit_mode"] != "full" or criteria["require_both_compatible_references"] is not True
            or criteria["exclude_failures_from_denominator"] is not False
            or criteria["references"] != ["weasyprint", "chromium"]
            or not isinstance(criteria["candidate"], str) or not criteria["candidate"].strip()
            or not isinstance(criteria["audit_sampling_rule"], str) or not criteria["audit_sampling_rule"].strip()):
            raise ValueError("invalid acceptance criteria")
        commands = template.get("execution_commands")
        if not isinstance(commands, list) or not commands or not all(isinstance(c, str) and c.strip() for c in commands):
            raise ValueError("execution_commands must be a nonempty list of strings")
        from bench.__main__ import parse
        stages = []
        parsed_commands = []
        for command in commands:
            words = shlex.split(command)
            if len(words) < 4 or words[:3] not in (["python3", "-m", "bench"], ["python", "-m", "bench"]):
                raise ValueError("commands must invoke python -m bench")
            with contextlib.redirect_stderr(io.StringIO()):
                try:
                    _, args = parse(words[3:])
                except SystemExit as exc:
                    raise ValueError("invalid benchmark command") from exc
            required_flags = {
                "corpus": {"--extended", "--real-catalog", "--output"},
                "verify": {"--strict", "--evidence", "--engine", "--output"},
                "run": {"--audit", "--cost-policy", "--fidelity-contract", "--engine", "--output"},
                "ledger": {"--usage", "--fidelity-report", "--output"},
                "select-reference": {"--output"}, "readiness": {"--output"}, "archive": {"--output"},
            }
            if not required_flags.get(args.command, {"<unsupported>"}) <= set(words):
                raise ValueError("benchmark command missing required gate options")
            options = [word.split("=", 1)[0] for word in words[3:] if word.startswith("--")]
            for option in set(options) - {"--engine", "--fidelity-report", "--case", "--tag"}:
                if options.count(option) > 1:
                    raise ValueError(f"duplicate option {option}")
            if args.command in ("verify", "run"):
                expected = {criteria["candidate"], *criteria["references"]}
                if not args.engine or len(args.engine) != len(expected) or set(args.engine) != expected:
                    raise ValueError("candidate and all required reference engines must appear exactly once")
                if not args.candidate:
                    raise ValueError("candidate executable is required")
            stages.append(args.command)
            parsed_commands.append(args)
        if len(commands) != 8:
            raise ValueError("expected eight benchmark stages")
        if "--write-plan" not in shlex.split(commands[2]) or "--plan" not in shlex.split(commands[3]):
            raise ValueError("benchmark plan creation and replay are required")
        if stages != ["corpus", "verify", "run", "run", "ledger", "select-reference", "readiness", "archive"]:
            raise ValueError("missing or unordered benchmark stages")
        verify, plan, run = parsed_commands[1:4]
        if not verify.strict or not verify.evidence or not plan.audit or not run.audit:
            raise ValueError("strict fidelity and full audit are required")
        if verify.reference not in criteria["references"]:
            raise ValueError("verify reference is not a required reference")
        if verify.candidate != plan.candidate or plan.candidate != run.candidate:
            raise ValueError("candidate executable differs between stages")
        if set(plan.workers) != set(template["required_workload_dimensions"]["concurrency_workers"]):
            raise ValueError("run workers do not match required concurrency")
        plan_values = vars(plan).copy()
        run_values = vars(run).copy()
        plan_file = plan_values.pop("write_plan")
        run_file = run_values.pop("plan")
        plan_values.pop("plan")
        run_values.pop("write_plan")
        if plan_file != run_file or plan_values != run_values:
            raise ValueError("plan creation and execution options conflict")
        return {"ok": True, "reason": "template structure and commands parsed; gate remains unapproved"}, template
    except (OSError, UnicodeError, ValueError, TypeError) as exc:
        return {"ok": False, "reason": f"invalid template: {exc}"}, None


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
    checks["template"], template = _check_template(template_path)
    failed = [name for name, item in checks.items() if not item["ok"]]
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
