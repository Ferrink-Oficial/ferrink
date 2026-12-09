"""Isolated workers, synchronized load and process-tree resource sampling."""

from collections import deque
from contextlib import ExitStack
from itertools import cycle
import math
import multiprocessing as mp
import os
from pathlib import Path
from queue import Empty
import statistics
import threading
import time
import traceback

import psutil

from .engines import check_pdf, read_html, renderer


def worker(index, engine, candidate, chromium, paths, options, events, start, release):
    try:
        documents = [(path, read_html(path)) for path in paths]
        with ExitStack() as stack:
            render = stack.enter_context(renderer(engine, candidate, chromium))
            began = time.perf_counter()
            check_pdf(render(*documents[0]))
            first_end = time.perf_counter()
            for offset in range(options["warmup"]):
                check_pdf(render(*documents[(offset + 1) % len(documents)]))
            events.put(("ready", index, (first_end, first_end - began)))
            start.wait()
            began = time.perf_counter()
            durations = []
            sizes = []
            jobs = []
            for path, html in cycle(documents):
                started = time.perf_counter()
                artifact = None
                error = None
                try:
                    pdf = render(path, html)
                    check_pdf(pdf)
                except Exception as exc:
                    error = str(exc)
                finished = time.perf_counter()
                if error is None:
                    durations.append(finished - started)
                    sizes.append(len(pdf))
                    if directory := options.get("audit_directory"):
                        artifact = str(Path(directory) / f"{index}-{len(jobs)}.pdf")
                        Path(artifact).write_bytes(pdf)
                elif engine == "candidate":
                    # pdf-worker terminates on failure and leaves stdout closed/desynced;
                    # respawn cleanly so subsequent jobs in a mixed batch do not cascade.
                    stack.close()
                    render = stack.enter_context(renderer(engine, candidate, chromium))
                jobs.append({"source": str(path), "artifact": artifact, "error": error})
                finished = time.perf_counter()
                if len(jobs) >= options["jobs"] and finished - began >= options["seconds"]:
                    break
            events.put(("done", index, (finished, durations, sizes, jobs)))
            release.wait()
    except Exception:
        events.put(("error", index, traceback.format_exc()))


def processes(workers):
    found = {}
    for worker_process in workers:
        if worker_process.pid is None:
            continue
        try:
            root = psutil.Process(worker_process.pid)
            found[root.pid] = root
            found.update((child.pid, child) for child in root.children(recursive=True))
        except psutil.NoSuchProcess:
            continue
    return list(found.values())


def snapshot(workers, measure_memory=True):
    cpu = pss = rss = 0
    for process in processes(workers):
        try:
            if measure_memory:
                usage = process.memory_full_info()
                pss += usage.pss
                rss += usage.rss
            times = process.cpu_times()
            cpu += times.user + times.system + times.children_user + times.children_system
        except (psutil.NoSuchProcess, ProcessLookupError):
            continue
    return cpu, pss / 2**20, rss / 2**20


def collect(events, workers, phase, count, timeout):
    deadline = time.monotonic() + timeout
    values = {}
    while len(values) < count:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError(f"Timeout waiting for phase {phase} ({len(values)}/{count})")
        try:
            kind, index, payload = events.get(timeout=min(remaining, .25))
        except Empty:
            failed = [process for process in workers if process.exitcode is not None]
            if failed:
                raise RuntimeError(f"Worker exited during {phase}: {failed[0].exitcode}")
            continue
        if kind == "error":
            raise RuntimeError(f"Worker {index} failed:\n{payload}")
        if kind != phase or index in values:
            raise RuntimeError(f"Unexpected worker event: {kind} from {index}")
        values[index] = payload
    return values


def percentile(values, quantile):
    ordered = sorted(values)
    return ordered[math.ceil(len(ordered) * quantile) - 1]


def rate_cost(throughput, vcpus, memory_gib, cpu_rate, memory_rate):
    return 1000 * (vcpus * cpu_rate + memory_gib * memory_rate) / throughput


def trial(engine, paths, concurrency, options):
    ctx = mp.get_context("spawn")
    events = ctx.Queue()
    start = ctx.Event()
    release = ctx.Event()
    workers = []
    launches = {}
    stop = threading.Event()
    samples = deque(maxlen=1)
    failures = []

    def sample_memory():
        peak_pss = peak_rss = 0
        try:
            while not stop.is_set():
                _, pss, rss = snapshot(workers)
                peak_pss = max(peak_pss, pss)
                peak_rss = max(peak_rss, rss)
                samples.append((peak_pss, peak_rss))
                stop.wait(options["sample_ms"] / 1000)
        except Exception as error:
            failures.append(error)

    sampler = threading.Thread(target=sample_memory)
    completed = False
    try:
        for index in range(concurrency):
            # Rotate the assignment for mixed workloads.
            offset = index % len(paths)
            worker_paths = paths[offset:] + paths[:offset]
            process = ctx.Process(target=worker, args=(
                index, engine, options["candidate"], options["chromium"],
                worker_paths, options, events, start, release
            ))
            launches[index] = time.perf_counter()
            process.start()
            workers.append(process)
        warm = collect(events, workers, "ready", concurrency, options["timeout"])
        baseline_cpu, warm_pss, warm_rss = snapshot(workers)
        sampler.start()
        began = time.perf_counter()
        start.set()
        results = collect(events, workers, "done", concurrency, options["timeout"])
        cpu, final_pss, final_rss = snapshot(workers)
        elapsed = max(result[0] for result in results.values()) - began
        latencies = [latency for _, batch, _, _ in results.values() for latency in batch]
        sizes = [size for _, _, batch, _ in results.values() for size in batch]
        jobs = [job for result in results.values() for job in result[3]]
        first_pdf = [end - launches[index] for index, (end, _) in warm.items()]
        first_render = [duration for _, duration in warm.values()]
        throughput = len(sizes) / elapsed
        stop.set()
        sampler.join()
        if failures:
            raise failures[0]
        peak_pss, peak_rss = samples[-1] if samples else (0, 0)
        completed = True
        return {
            "pdfs": len(sizes),
            "attempts": len(jobs),
            "render_failures": len(jobs) - len(sizes),
            "jobs": jobs,
            "elapsed_s": elapsed,
            "pdf_per_s": throughput,
            "cpu_s": cpu - baseline_cpu,
            "cpu_ms_pdf": 1000 * (cpu - baseline_cpu) / len(sizes) if sizes else None,
            "p50_ms": 1000 * percentile(latencies, .50) if latencies else None,
            "p95_ms": 1000 * percentile(latencies, .95) if latencies else None,
            "p99_ms": 1000 * percentile(latencies, .99) if latencies else None,
            "max_ms": 1000 * max(latencies) if latencies else None,
            "warm_pss_mib": warm_pss,
            "warm_rss_mib": warm_rss,
            "peak_pss_mib": max(warm_pss, peak_pss, final_pss),
            "peak_rss_mib": max(warm_rss, peak_rss, final_rss),
            "first_pdf_ms_median": 1000 * statistics.median(first_pdf),
            "first_render_ms_median": 1000 * statistics.median(first_render),
            "pdf_bytes_mean": statistics.mean(sizes) if sizes else None,
            "modeled_usd_per_1000": rate_cost(
                throughput, options["vcpus"], options["memory_gib"],
                options["cpu_rate"], options["memory_rate"]
            ) if throughput else None,
        }
    finally:
        stop.set()
        if sampler.ident is not None:
            sampler.join()
        if completed:
            release.set()
            deadline = time.monotonic() + 5
            for process in workers:
                process.join(max(0, deadline - time.monotonic()))
        remaining = processes(workers)
        for child in reversed(remaining):
            try:
                child.kill()
            except (psutil.NoSuchProcess, ProcessLookupError):
                pass
        for process in workers:
            process.join()
            process.close()
        events.close()


def machine():
    sys = Path("/sys/fs/cgroup")
    info = {}
    for key in ("cpu.max", "memory.max"):
        path = sys / key
        if path.exists():
            info[key] = path.read_text().strip()
    return {
        "cpu_affinity": sorted(os.sched_getaffinity(0)),
        "kernel": os.uname().release,
        "architecture": os.uname().machine,
        "cgroup": info,
    }
