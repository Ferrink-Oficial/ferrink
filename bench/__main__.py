"""Command line for generating fixtures, measuring performance and checking PDFs."""

import argparse
import cProfile
import csv
from datetime import datetime, timezone
import hashlib
from importlib import metadata
import json
import math
import os
from pathlib import Path
import pstats
import shutil
import statistics
import subprocess
import sys

from .audit import audit_result
from .comparison import comparison_report
from .corpus import generate, load
from .engines import check_pdf, read_html, renderer
from .fidelity import render_manifest, verify
from .plan import batch_order, make_plan, verify_plan
from .performance import machine, open_trial, rate_cost, trial
from .wpt import run_wpt


def positive(value):
    parsed = int(value)
    if parsed < 1:
        raise argparse.ArgumentTypeError("must be a positive integer")
    return parsed


def nonnegative(value):
    parsed = float(value)
    if not math.isfinite(parsed) or parsed < 0:
        raise argparse.ArgumentTypeError("must be finite and nonnegative")
    return parsed


def add_engines(parser):
    parser.add_argument("--engine", action="append", choices=("weasyprint", "chromium", "candidate"),
                        help="Repeat to select engines. Defaults to WeasyPrint and Chromium.")
    parser.add_argument("--chromium", help="Path to a Chromium executable")
    parser.add_argument("--candidate", help="Persistent candidate executable and arguments")
    parser.add_argument("--timeout", type=positive, default=180, help="Timeout in seconds per phase")


def add_corpus(parser):
    parser.add_argument("--corpus", type=Path, default=Path("tests/corpus"))
    parser.add_argument("--case", action="append", help="Repeat to select fixture names")
    parser.add_argument("--tag", action="append", help="Include fixtures with any of these tags")
    parser.add_argument("--output", type=Path, help="New directory for run results")


def parse(argv=None):
    parser = argparse.ArgumentParser(prog="python -m bench")
    commands = parser.add_subparsers(dest="command", required=True)
    init = commands.add_parser("corpus", help="Generate the deterministic HTML corpus")
    init.add_argument("--output", type=Path, default=Path("tests/corpus"))
    init.add_argument("--extended", action="store_true", help="Include additional scale and coverage fixtures")
    init.add_argument("--real-catalog", type=Path, help="Include a versioned real-document catalog")
    run = commands.add_parser("run", help="Measure warm throughput, resources and first render")
    add_engines(run)
    add_corpus(run)
    planning = run.add_mutually_exclusive_group()
    planning.add_argument("--write-plan", type=Path, help="Freeze the benchmark inputs and exit")
    planning.add_argument("--plan", type=Path, help="Require a matching frozen benchmark plan")
    run.add_argument("--cost-policy", type=Path, help="JSON rates and units to embed in the frozen plan")
    run.add_argument("--fidelity-contract", type=Path, help="JSON fidelity expectations to embed in the plan")
    run.add_argument("--native-stage-timings", action="store_true",
                     help="Decode the native worker profile protocol for each measured candidate job")
    run.add_argument("--fallback-engine", choices=("weasyprint", "chromium", "candidate"),
                     help="Optional secondary renderer used when the primary render fails")
    run.add_argument("--fallback-candidate", help="Persistent candidate executable for --fallback-engine candidate")
    run.add_argument("--audit", action="store_true",
                     help="Save each timed PDF and independently validate its semantics after the batch")
    run.add_argument("--workers", type=positive, nargs="+", default=[1, 2, 4],
                     help="Process concurrency levels")
    run.add_argument("--cpus", type=positive, help="Limit CPU affinity to N available logical CPUs")
    run.add_argument("--jobs", type=positive, default=20, help="Minimum renders per worker in closed load, or total scheduled arrivals in open load")
    run.add_argument("--seconds", type=nonnegative, default=0, help="Minimum measured seconds per worker")
    run.add_argument("--arrival-rate", type=nonnegative,
                     help="Enable open load and set the Poisson rate or ramp acceleration")
    run.add_argument("--arrival-pattern", choices=("poisson", "burst", "ramp"), default="poisson")
    run.add_argument("--temperature", choices=("warm", "cold"), default="warm",
                     help="Start measuring before process startup in cold mode")
    run.add_argument("--warmup", type=int, choices=range(0, 11), default=2)
    run.add_argument("--repeat", type=positive, default=3)
    run.add_argument("--sample-ms", type=positive, default=50)
    run.add_argument("--seed", type=int, default=31)
    run.add_argument("--mixed", action="store_true", help="Also run a round-robin mix of selected fixtures")
    run.add_argument("--mixed-only", action="store_true", help="Run only the round-robin mix")
    run.add_argument("--cpu-rate", type=nonnegative, default=.000024, help="USD per allocated vCPU-second")
    run.add_argument("--memory-rate", type=nonnegative, default=.0000025, help="USD per allocated GiB-second")
    run.add_argument("--vcpus", type=nonnegative, help="Allocated vCPU for modeled cost")
    run.add_argument("--memory-gib", type=nonnegative, default=1, help="Allocated GiB for modeled cost")

    ledger = commands.add_parser("ledger", help="Join frozen run results with batch charges and fidelity coverage")
    ledger.add_argument("results", type=Path)
    ledger.add_argument("costs", type=Path)
    ledger.add_argument("coverage", type=Path, nargs="?", help="Manual coverage for diagnostic ledgers")
    ledger.add_argument("--usage", action="store_true", help="Read measured quantities using the frozen rate policy")
    ledger.add_argument("--fidelity-report", action="append", default=[], metavar="ID=JSON",
                        help="Strict fidelity report keyed by its frozen expectation ID")
    ledger.add_argument("--output", type=Path, required=True)

    campaign = commands.add_parser("campaign", help="Compare a predeclared weighted set of frozen workloads")
    campaign.add_argument("manifest", type=Path)
    campaign.add_argument("ledgers", type=Path, nargs="*")
    campaign.add_argument("--output", type=Path)

    selection = commands.add_parser("select-reference", help="Select the lowest-cost compatible campaign reference")
    selection.add_argument("manifest", type=Path)
    selection.add_argument("ledgers", type=Path, nargs="*")
    selection.add_argument("--output", type=Path)

    readiness = commands.add_parser("readiness", help="Inventory evidence for the M5 workload dimensions")
    readiness.add_argument("manifest", type=Path)
    readiness.add_argument("ledgers", type=Path, nargs="*")
    readiness.add_argument("--output", type=Path)

    archive = commands.add_parser("archive", help="Create or verify a SHA-256 index of an evidence directory")
    archive.add_argument("directory", type=Path)
    archive_mode = archive.add_mutually_exclusive_group(required=True)
    archive_mode.add_argument("--output", type=Path, help="Write index JSON outside the archived directory")
    archive_mode.add_argument("--verify", type=Path, help="Verify directory against an existing index JSON")

    compare = commands.add_parser("compare", help="Compare paired audited runs with an explicit cost ledger")
    compare.add_argument("ledger", type=Path, help="JSON with records and coverage")
    compare.add_argument("--output", type=Path)
    compare.add_argument("--seed", type=int, required=True)
    compare.add_argument("--resamples", type=positive, required=True)
    compare.add_argument("--confidence", type=nonnegative, required=True)

    fidelity = commands.add_parser("verify", help="Check semantics, pagination and visual differences")
    add_engines(fidelity)
    add_corpus(fidelity)
    fidelity.add_argument("--reference", default="weasyprint", choices=("weasyprint", "chromium", "candidate"))
    fidelity.add_argument("--dpi", type=int, default=72, help="Raster DPI. Use zero to skip rasters.")
    fidelity.add_argument("--pixel-delta", type=int, default=24, help="Maximum channel delta ignored (0–255)")
    fidelity.add_argument("--evidence", action="store_true", help="Record corpus and engine fingerprints")
    fidelity.add_argument("--min-word-coverage", type=nonnegative, default=1.0)
    fidelity.add_argument("--strict", action="store_true", help="Enforce differential tolerances")
    fidelity.add_argument("--max-displacement-pt", type=nonnegative, default=1)
    fidelity.add_argument("--max-pixel-fraction", type=nonnegative, default=.02)

    profile = commands.add_parser("profile", help="Profile full WeasyPrint render calls with cProfile")
    add_corpus(profile)
    profile.add_argument("--jobs", type=positive, default=3)

    wpt = commands.add_parser("wpt", help="Run pinned WPT print reftests and compare page by page")
    add_engines(wpt)
    wpt.add_argument("--manifest", type=Path, default=Path("tests/wpt/manifest.json"),
                     help="Path to the pinned WPT print reftest manifest")
    wpt.add_argument("--case", action="append", help="Repeat to select WPT case IDs")
    wpt.add_argument("--category", action="append", help="Repeat to filter WPT categories")
    wpt.add_argument("--dpi", type=positive, default=72, help="Raster DPI for PDFium comparison")
    wpt.add_argument("--pixel-delta", type=int, default=24, help="Maximum channel delta ignored (0-255)")
    wpt.add_argument("--max-pixel-fraction", type=nonnegative, default=0.005,
                     help="Maximum changed pixel fraction allowed per page")
    wpt.add_argument("--output", type=Path, help="New directory for WPT results")

    internal = commands.add_parser("_render", help=argparse.SUPPRESS)
    internal.add_argument("engine")
    internal.add_argument("--chromium")
    internal.add_argument("--candidate")
    return parser, parser.parse_args(argv)


def select(args):
    fixtures = load(args.corpus)
    known = {fixture.name for fixture in fixtures}
    requested = set(args.case or [])
    unknown = requested - known
    if unknown:
        raise ValueError(f"Unknown case(s): {', '.join(sorted(unknown))}")
    tags = set(args.tag or [])
    selected = [fixture for fixture in fixtures if (not requested or fixture.name in requested)
                and (not tags or tags.intersection(fixture.tags))]
    if not selected:
        raise ValueError("No fixtures match the selection")
    return selected


def output_dir(args):
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    output = (args.output or Path("runs") / f"{args.command}-{stamp}").resolve()
    output.mkdir(parents=True)
    return output


def cpu_allocation(args, info):
    allocation = len(info["cpu_affinity"])
    quota = info["cgroup"]["cpu_quota_cores"]
    if quota is not None:
        allocation = min(allocation, quota)
    return args.vcpus if args.vcpus is not None else allocation


def provenance(args, fixtures, info):
    versions = {name: metadata.version(name) for name in ("WeasyPrint", "playwright", "psutil", "Pillow")}
    executable = args.chromium or shutil.which("chromium") or shutil.which("google-chrome")
    if executable and "chromium" in args.engine:
        versions["Chromium"] = subprocess.check_output([executable, "--version"], text=True, timeout=10).strip()
    return {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "machine": info,
        "versions": versions,
        "python": sys.version.split()[0],
        "corpus": [
            {"name": fixture.name, "tags": fixture.tags,
             "html_sha256": hashlib.sha256(fixture.html.read_bytes()).hexdigest()}
            for fixture in fixtures
        ],
    }


def write_report(output, records, context):
    (output / "results.json").write_text(
        json.dumps({**context, "results": records}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    with (output / "results.csv").open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(dict.fromkeys(key for row in records for key in row if key != "jobs")), extrasaction="ignore", lineterminator="\n")
        writer.writeheader()
        writer.writerows(records)
    groups = {}
    for row in records:
        key = row["case"], row["engine"], row["workers"]
        groups.setdefault(key, []).append(row)
    has_audit = any("audited_valid_pdfs" in row for row in records)
    has_failures = any(row.get("batch_error") or row.get("timed_out") or row.get("render_failures", 0)
                       for row in records)
    lines = [
        "# HTML to PDF Benchmark", "",
        "Throughput, latency, CPU and cost below are medians across repetitions.",
        "PSS is the largest sampled peak across repetitions.",
    ]
    if has_audit or has_failures:
        lines.append("Failed batch repetitions count as 0.0 PDF/s in throughput medians.")
    lines.append("")
    if has_audit:
        lines.extend([
            "| Document | Engine | Workers | Repetitions | PDF/s | Valid PDF/s | Render Failures | Audit Failures | Batch Errors | p95 ms | CPU ms/PDF | Peak PSS MiB | Valid USD/1,000 |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
        ])
    elif has_failures:
        lines.extend([
            "| Document | Engine | Workers | Repetitions | PDF/s | Render Failures | Batch Errors | p95 ms | CPU ms/PDF | Peak PSS MiB | USD/1,000 |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
        ])
    else:
        lines.extend([
            "| Document | Engine | Workers | Repetitions | PDF/s | p95 ms | CPU ms/PDF | Peak PSS MiB | USD/1,000 |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|",
        ])
    for (case, engine, workers), rows in sorted(groups.items()):
        speed_values = [
            0.0 if row.get("batch_error") else row["pdf_per_s"]
            for row in rows
            if row.get("batch_error") or row.get("pdf_per_s") is not None
        ]
        speed = statistics.median(speed_values) if speed_values else float("nan")
        p95, cpu, cost = (
            statistics.median(values) if (values := [row[key] for row in rows if row.get(key) is not None]) else float("nan")
            for key in ("p95_ms", "cpu_ms_pdf", "modeled_usd_per_1000")
        )
        peak = max((row.get("peak_pss_mib", 0) for row in rows), default=0)
        render_failures = sum(row.get("render_failures", 0) for row in rows)
        batch_errors = sum(1 for row in rows if row.get("batch_error"))
        if has_audit:
            valid_values = [
                0.0 if row.get("batch_error") else row["valid_pdf_per_s"]
                for row in rows
                if row.get("batch_error") or row.get("valid_pdf_per_s") is not None
            ]
            valid_speed = statistics.median(valid_values) if valid_values else float("nan")
            valid_cost = (
                statistics.median(values)
                if (values := [row["modeled_usd_per_1000_valid"] for row in rows if row.get("modeled_usd_per_1000_valid") is not None])
                else float("nan")
            )
            audit_failures = sum(row.get("audit_failures", 0) for row in rows)
            lines.append(
                f"| {case} | {engine} | {workers} | {len(rows)} | {speed:.2f} | {valid_speed:.2f} "
                f"| {render_failures} | {audit_failures} | {batch_errors} | {p95:.1f} | {cpu:.1f} | {peak:.1f} | {valid_cost:.6f} |"
            )
        elif has_failures:
            lines.append(
                f"| {case} | {engine} | {workers} | {len(rows)} | {speed:.2f} "
                f"| {render_failures} | {batch_errors} | {p95:.1f} | {cpu:.1f} | {peak:.1f} | {cost:.6f} |"
            )
        else:
            lines.append(f"| {case} | {engine} | {workers} | {len(rows)} | {speed:.2f} | {p95:.1f} "
                         f"| {cpu:.1f} | {peak:.1f} | {cost:.6f} |")
    (output / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


def audit_jobs(result, fixtures, settings):
    audit = audit_result(result, fixtures)
    if result["attempts"] != audit["attempts"]:
        raise ValueError("Audit job count differs from reported attempts")
    result["audit"] = audit
    valid = audit["valid"]
    result["audited_valid_pdfs"] = valid
    result["audit_failures"] = result["pdfs"] - valid
    result["valid_pdf_per_s"] = valid / result["elapsed_s"]
    result["modeled_usd_per_1000_valid"] = rate_cost(
        result["valid_pdf_per_s"], settings["vcpus"], settings["memory_gib"],
        settings["cpu_rate"], settings["memory_rate"],
    ) if valid else None


def run(args, fixtures, output):
    if (args.fidelity_contract or args.cost_policy) and not (args.plan or args.write_plan):
        raise ValueError("Fidelity and cost policies require --write-plan or --plan")
    if args.native_stage_timings and "candidate" not in args.engine:
        raise ValueError("--native-stage-timings requires the candidate engine")
    if args.fallback_engine == "candidate" and not args.fallback_candidate:
        raise ValueError("--fallback-candidate is required when --fallback-engine is candidate")
    if args.fallback_candidate and args.fallback_engine != "candidate":
        raise ValueError("--fallback-candidate requires --fallback-engine candidate")
    if args.arrival_rate is not None:
        if args.arrival_rate == 0 or args.seconds:
            raise ValueError("Open workloads require a positive arrival rate and a fixed --jobs count")
    elif args.arrival_pattern != "poisson":
        raise ValueError("--arrival-pattern requires --arrival-rate")
    execute_trial = trial if args.arrival_rate is None else open_trial
    if args.cpus:
        cores = sorted(os.sched_getaffinity(0))
        if args.cpus > len(cores):
            raise ValueError(f"--cpus exceeds affinity limit ({len(cores)})")
        os.sched_setaffinity(0, cores[:args.cpus])
    info = machine()
    args.vcpus = cpu_allocation(args, info)
    options = vars(args).copy()
    parameters = {key: value for key, value in options.items()
                  if key not in {"plan", "write_plan", "fidelity_contract", "cost_policy", "output", "corpus"}}
    context = {**provenance(args, fixtures, info), "parameters": parameters}
    scenarios = {} if args.mixed_only else {fixture.name: [fixture.html] for fixture in fixtures}
    if args.mixed or args.mixed_only:
        mixed_name = "(mixed)"
        scenarios[mixed_name] = [fixture.html for fixture in fixtures]
    batches = list(batch_order(scenarios, args.engine, args.workers, args.repeat, args.seed))
    if args.arrival_rate is not None and any(args.jobs < len(paths) for paths in scenarios.values()):
        raise ValueError("Open workload must schedule at least one arrival for every selected fixture")
    if args.plan or args.write_plan:
        from .provenance import collect_provenance

        commands = {"candidate": args.candidate, "chromium": args.chromium}
        fingerprints = collect_provenance(args.corpus, {engine: commands.get(engine) for engine in args.engine})
        cases = {name: [str(path.relative_to(args.corpus.resolve())) for path in paths]
                 for name, paths in scenarios.items()}
        fingerprints["resource_limits"] = {
            key: info["cgroup"][key] for key in ("cpu_quota_cores", "memory_limit_bytes")
        }
        plan = make_plan(context["parameters"], cases, batches, fingerprints)
        plan["fixture_tags"] = {fixture.html.relative_to(args.corpus.resolve()).as_posix(): list(fixture.tags)
                                for fixture in fixtures}
        if args.cost_policy:
            from .cost_policy import validate_policy

            plan["cost_policy"] = json.loads(args.cost_policy.read_text(encoding="utf-8"))
            validate_policy(plan["cost_policy"])
        if args.fidelity_contract:
            from .coverage import derive_coverage

            plan["fidelity_expectations"] = json.loads(args.fidelity_contract.read_text(encoding="utf-8"))
            derive_coverage(plan, {})
        if args.write_plan:
            with args.write_plan.open("x", encoding="utf-8") as handle:
                json.dump(plan, handle, indent=2, allow_nan=False)
                handle.write("\n")
            return
        context["plan_sha256"] = verify_plan(args.plan, plan)
        context["plan"] = plan
    records = []
    for case, engine, workers, repeat in batches:
        paths = scenarios[case]
        settings = {**options,
                    "seed": args.seed + repeat - 1,
                    "jobs": args.jobs if args.arrival_rate is not None else max(args.jobs, len(paths))}
        if args.audit:
            directory = (output / "audited-pdfs" / f"batch-{len(records) + 1}").resolve()
            directory.mkdir(parents=True)
            settings["audit_directory"] = str(directory)
        try:
            result = execute_trial(engine, paths, workers, settings)
        except (RuntimeError, TimeoutError) as error:
            records.append(dict(case=case, engine=engine, workers=workers, repeat=repeat,
                                batch_error=str(error), workload_seed=settings["seed"]))
            write_report(output, records, context)
            print(f"{case} {engine} workers={workers}: {error}", file=sys.stderr, flush=True)
            continue
        if args.audit:
            audit_jobs(result, fixtures, settings)
        row = dict(case=case, engine=engine, workers=workers, repeat=repeat,
                   workload_seed=settings["seed"], **result)
        records.append(row)
        write_report(output, records, context)
        p95 = "unavailable" if row["p95_ms"] is None else f"{row['p95_ms']:.1f} ms"
        print(f"{case:16} {engine:12} workers={workers} repeat={repeat} "
              f"{row['pdf_per_s']:8.2f} PDFs/s p95={p95}", flush=True)


def profile(args, fixtures, output):
    with renderer("weasyprint") as render:
        for fixture in fixtures:
            html = read_html(fixture.html)
            check_pdf(render(fixture.html, html))
            profiler = cProfile.Profile()
            for _ in range(args.jobs):
                check_pdf(profiler.runcall(render, fixture.html, html))
            profiler.dump_stats(output / f"{fixture.name}.prof")
            with (output / f"{fixture.name}.txt").open("w", encoding="utf-8") as report:
                stats = pstats.Stats(profiler, stream=report)
                stats.sort_stats("tottime").print_stats(35)
                stats.sort_stats("cumulative").print_stats(35)
            print(f"Profile: {fixture.name}", flush=True)


def main():
    parser, args = parse()
    try:
        if args.command == "_render":
            render_manifest(args.engine, args.chromium, args.candidate, json.load(sys.stdin))
            return 0
        if args.command == "corpus":
            if args.output.exists() and (
                (args.output / "manifest.json").exists()
                or any(entry.name != "real" for entry in args.output.iterdir())
            ):
                raise ValueError(f"Corpus directory already exists: {args.output}")
            generate(args.output, extended=args.extended, real_catalog=args.real_catalog)
            print(f"Corpus: {args.output.resolve()}")
            return 0
        if args.command == "ledger":
            from .ledger import build_ledger

            results = json.loads(args.results.read_text(encoding="utf-8"))
            charges = json.loads(args.costs.read_text(encoding="utf-8"))
            if not isinstance(results, dict) or not isinstance(results.get("plan"), dict):
                raise ValueError("Results must include a frozen plan")
            has_policy = "cost_policy" in results["plan"]
            if args.usage != has_policy:
                raise ValueError("A frozen cost policy requires --usage, and --usage requires a frozen cost policy")
            if args.usage:
                from .cost_policy import derive_costs, validate_policy

                policy = results["plan"]["cost_policy"]
                validate_policy(policy)
                if not isinstance(charges, list) or any(
                    not isinstance(row, dict) or "costs" in row for row in charges
                ):
                    raise ValueError("Usage must be an array of batch records")
                charges = [{**row, "costs": derive_costs(policy, row.get("usage"))} for row in charges]
            reports = None
            if "fidelity_expectations" in results["plan"]:
                if args.coverage:
                    raise ValueError("Frozen fidelity expectations require reports, not manual coverage")
                from .coverage import derive_coverage

                reports = {}
                for item in args.fidelity_report:
                    ident, separator, filename = item.partition("=")
                    if not separator or not ident or not filename or ident in reports:
                        raise ValueError("Each fidelity report requires a distinct ID=JSON")
                    reports[ident] = json.loads(Path(filename).read_text(encoding="utf-8"))
                coverage = derive_coverage(results["plan"], reports)
            else:
                if args.fidelity_report or not args.coverage:
                    raise ValueError("Supply manual coverage or freeze fidelity expectations")
                coverage = json.loads(args.coverage.read_text(encoding="utf-8"))
            report = build_ledger(results, charges, coverage)
            if reports is not None:
                report["fidelity_reports"] = reports
            if args.usage:
                report["cost_policy"] = policy
                report["usage"] = [{key: value for key, value in row.items() if key != "costs"}
                                   for row in charges]
            args.output.parent.mkdir(parents=True, exist_ok=True)
            with args.output.open("x", encoding="utf-8") as handle:
                json.dump(report, handle, indent=2, allow_nan=False)
                handle.write("\n")
            return 0
        if args.command in {"campaign", "select-reference", "readiness"}:
            from .campaign import campaign_report
            from .readiness import readiness_report
            from .reference_selection import select_reference

            manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
            ledgers = [json.loads(path.read_text(encoding="utf-8")) for path in args.ledgers]
            report_builder = {"campaign": campaign_report, "select-reference": select_reference,
                              "readiness": readiness_report}[args.command]
            report = report_builder(manifest, ledgers)
            output = output_dir(args)
            (output / f"{args.command}.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n",
                                                 encoding="utf-8")
            print(f"Output: {output}", flush=True)
            return 0
        if args.command == "archive":
            from .archive import create_index, verify_index

            if args.verify:
                verify_index(args.directory, json.loads(args.verify.read_text(encoding="utf-8")))
                print(f"Verified: {args.directory}", flush=True)
                return 0
            root = args.directory.resolve(strict=True)
            destination = args.output.resolve()
            if destination == root or destination.is_relative_to(root):
                raise ValueError("Index file must be stored outside the archived directory")
            index = create_index(args.directory)
            args.output.parent.mkdir(parents=True, exist_ok=True)
            with args.output.open("x", encoding="utf-8") as handle:
                json.dump(index, handle, indent=2, allow_nan=False)
                handle.write("\n")
            print(f"Index: {args.output}", flush=True)
            return 0
        if args.command == "compare":
            ledger = json.loads(args.ledger.read_text(encoding="utf-8"))
            report = comparison_report(
                ledger["records"], candidate="candidate", references=("weasyprint", "chromium"),
                coverage=ledger["coverage"], seed=args.seed, resamples=args.resamples,
                confidence=args.confidence,
            )
            if "plan_sha256" in ledger:
                report["plan_sha256"] = ledger["plan_sha256"]
            output = output_dir(args)
            (output / "comparison.json").write_text(json.dumps(report, indent=2, allow_nan=False) + "\n",
                                                   encoding="utf-8")
            print(f"Output: {output}", flush=True)
            return 0
        if args.command == "wpt":
            args.engine = list(dict.fromkeys(args.engine or ["weasyprint", "chromium"]))
            if not 0 <= args.pixel_delta <= 255 or args.max_pixel_fraction > 1:
                raise ValueError("Invalid visual tolerance")
            if "candidate" in args.engine and not args.candidate:
                raise ValueError("--candidate is required when selecting the candidate engine")
            output = output_dir(args)
            print(f"Output: {output}", flush=True)
            options = {key: value for key, value in vars(args).items() if not isinstance(value, Path)}
            return int(run_wpt(args.manifest, args.engine, options, output))
        fixtures = select(args)
        if args.command != "profile":
            args.engine = list(dict.fromkeys(args.engine or ["weasyprint", "chromium"]))
            if args.command == "verify":
                if args.reference not in args.engine:
                    args.engine.insert(0, args.reference)
                if (args.dpi < 0 or not 0 <= args.pixel_delta <= 255 or args.max_pixel_fraction > 1
                        or not 0 < args.min_word_coverage <= 1):
                    raise ValueError("Invalid visual tolerance or DPI")
                tools = ["pdftotext"] + (["pdftoppm"] if args.dpi else [])
                for tool in tools:
                    if not shutil.which(tool):
                        raise ValueError(f"Missing Poppler executable: {tool}")
            if "candidate" in args.engine and not args.candidate:
                raise ValueError("--candidate is required when selecting the candidate engine")
        if args.command == "run" and args.write_plan:
            run(args, fixtures, None)
            print(f"Plan: {args.write_plan.resolve()}", flush=True)
            return 0
        output = output_dir(args)
        print(f"Output: {output}", flush=True)
        if args.command == "run":
            run(args, fixtures, output)
        elif args.command == "verify":
            options = {key: value for key, value in vars(args).items() if not isinstance(value, Path)}
            evidence = None
            if args.evidence:
                from .provenance import collect_provenance

                commands = {"candidate": args.candidate, "chromium": args.chromium}
                evidence = {
                    "fingerprints": collect_provenance(args.corpus, {engine: commands.get(engine)
                                                                      for engine in args.engine}),
                    "fixtures": {fixture.name: str(fixture.html.relative_to(args.corpus.resolve()))
                                 for fixture in fixtures},
                }
            return int(verify(fixtures, args.engine, options, output, evidence=evidence))
        elif args.command == "profile":
            profile(args, fixtures, output)
    except (ValueError, KeyError, RuntimeError, OSError, TimeoutError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Error: {error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
