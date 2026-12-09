"""Isolated workers, synchronized load and process-tree resource sampling."""

from collections import deque
from contextlib import ExitStack
from itertools import cycle
import math
import multiprocessing as mp
import os
from pathlib import Path
from queue import Empty
from random import Random
import statistics
import threading
import time
import traceback

import psutil

from .cgroup import read_cgroup
from .engines import check_pdf, read_html, renderer


def benchmark_renderer(stack, engine, candidate, chromium, options):
    profiled = engine == "candidate" and options.get("native_stage_timings", False)
    renderer_options = {"profile": True} if profiled else {}
    render = stack.enter_context(renderer(engine, candidate, chromium, **renderer_options))

    candidate_failed = False

    def checked_render(path, html):
        nonlocal render, candidate_failed
        if candidate_failed:
            checked_render.restarts += 1
            stack.close()
            render = stack.enter_context(renderer(engine, candidate, chromium, **renderer_options))
            candidate_failed = False
        previous = getattr(render, "restarts", 0)
        try:
            result = render(path, html)
            pdf, profile = result if profiled else (result, None)
            check_pdf(pdf)
            return pdf, profile
        except Exception:
            candidate_failed = engine == "candidate"
            raise
        finally:
            checked_render.restarts += getattr(render, "restarts", 0) - previous

    checked_render.restarts = 0
    return checked_render


def execute_render(render, fallback_render, path, html):
    """Run primary renderer, falling back once on failure when configured."""
    try:
        pdf, profile = render(path, html)
        return pdf, profile, None, False, None
    except Exception as exc:
        primary_error = f"{type(exc).__name__}: {exc}"
        if fallback_render is None:
            return None, None, primary_error, False, primary_error
        try:
            pdf, _ = fallback_render(path, html)
            return pdf, None, None, True, primary_error
        except Exception as fallback_exc:
            return None, None, f"Fallback failed: {type(fallback_exc).__name__}: {fallback_exc}", True, primary_error


def worker(index, engine, candidate, chromium, paths, options, events, start, release):
    try:
        documents = [(path, read_html(path)) for path in paths]
        fallback_engine = options.get("fallback_engine")
        with ExitStack() as stack, ExitStack() as fallback_stack:
            render = benchmark_renderer(stack, engine, candidate, chromium, options)
            fallback_render = (
                benchmark_renderer(fallback_stack, fallback_engine, options.get("fallback_candidate"),
                                   chromium, {"native_stage_timings": False})
                if fallback_engine else None
            )
            ready_at = time.perf_counter()
            if options.get("temperature", "warm") == "cold":
                events.put(("initialized", index, ready_at))
            if options.get("temperature", "warm") != "cold":
                began = time.perf_counter()
                render(*documents[0])
                first_end = time.perf_counter()
                for offset in range(options["warmup"]):
                    render(*documents[(offset + 1) % len(documents)])
                events.put(("ready", index, (first_end, first_end - began)))
                start.wait()
            began = options.get("cold_origin", time.perf_counter())
            job_count = 0
            for path, html in cycle(documents):
                started = time.perf_counter()
                artifact = None
                events.put(("started", index, {"worker": index, "job_id": f"{index}-{job_count}",
                    "attempt": 1, "phase": "measured", "source": str(path), "artifact": None,
                    "error": "outcome unknown", "primary_error": None, "fallback": False,
                    "fallback_engine": None, "status": "started_unknown", "native_profile": None,
                    "arrival_s": started - began, "start_s": started - began, "end_s": None,
                    "queue_ms": 0.0, "service_ms": None, "pdf_bytes": 0, "renderer_restarts": None}))
                restarts_before = render.restarts + (fallback_render.restarts if fallback_render else 0)
                pdf, profile, error, fallback_used, primary_error = execute_render(render, fallback_render, path, html)
                finished = time.perf_counter()
                if error is None:
                    if directory := options.get("audit_directory"):
                        artifact = str(Path(directory) / f"{index}-{job_count}.pdf")
                        Path(artifact).write_bytes(pdf)
                restarts_after = render.restarts + (fallback_render.restarts if fallback_render else 0)
                events.put(("job", index, {"job_id": f"{index}-{job_count}", "attempt": 1,
                             "phase": "measured", "source": str(path),
                             "artifact": artifact, "error": error, "primary_error": primary_error,
                             "fallback": fallback_used,
                             "fallback_engine": fallback_engine if fallback_used else None,
                             "status": "completed" if error is None else "failed", "native_profile": profile,
                             "arrival_s": started - began, "start_s": started - began,
                             "end_s": finished - began, "queue_ms": 0.0,
                             "service_ms": (finished - started) * 1000,
                             "pdf_bytes": len(pdf) if error is None else 0,
                             "renderer_restarts": restarts_after - restarts_before}))
                job_count += 1
                finished = time.perf_counter()
                if job_count >= options["jobs"] and finished - began >= options["seconds"]:
                    break
            events.put(("done", index, finished))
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


def cgroup_cpu_seconds(before, after):
    """Return cumulative CPU delta for the same visible cgroup, when available."""
    keys = ("cpu_usage_path", "cpu_usage_version")
    if any(before.get(key) is None or before[key] != after.get(key) for key in keys):
        return None
    initial, final = before.get("cpu_usage_ns"), after.get("cpu_usage_ns")
    if initial is None or final is None or final < initial:
        return None
    return (final - initial) / 1_000_000_000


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


def collect_closed(events, workers, count, timeout):
    """Collect observed jobs until all workers finish or the phase times out."""
    deadline = time.monotonic() + max(timeout, 0)
    results, jobs, initialized = {}, {}, {}
    while len(results) < count:
        remaining = deadline - time.monotonic()
        try:
            kind, index, payload = (events.get_nowait() if remaining <= 0
                                    else events.get(timeout=min(remaining, .25)))
        except Empty:
            if remaining <= 0:
                return results, list(jobs.values()), initialized, "timeout"
            failed = [process for process in workers if process.exitcode is not None]
            if failed:
                return results, list(jobs.values()), initialized, f"Worker exited during done: {failed[0].exitcode}"
            continue
        if kind == "error":
            return results, list(jobs.values()), initialized, f"Worker {index} failed:\n{payload}"
        if kind in ("started", "job"):
            jobs[payload["job_id"]] = payload
        elif kind == "initialized" and index not in initialized:
            initialized[index] = payload
        elif kind == "done" and index not in results:
            results[index] = payload
        else:
            raise RuntimeError(f"Unexpected worker event: {kind} from {index}")
    return results, list(jobs.values()), initialized, None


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
        cold = options.get("temperature", "warm") == "cold"
        if cold:
            cgroup_start = read_cgroup()
            options = {**options, "cold_origin": time.perf_counter()}
            sampler.start()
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
        if cold:
            baseline_cpu, warm_pss, warm_rss = 0, None, None
            began = options["cold_origin"]
            remaining = options["timeout"] - (time.perf_counter() - began)
            results, jobs, initialized, failure = collect_closed(events, workers, concurrency, remaining)
            warm = {index: (ready, None) for index, ready in initialized.items()}
        else:
            warm = collect(events, workers, "ready", concurrency, options["timeout"])
            baseline_cpu, warm_pss, warm_rss = snapshot(workers)
            cgroup_start = read_cgroup()
            sampler.start()
            began = time.perf_counter()
            start.set()
            results, jobs, initialized, failure = collect_closed(events, workers, concurrency, options["timeout"])
        timed_out = failure == "timeout"
        cgroup_end = read_cgroup()
        cpu, final_pss, final_rss = snapshot(workers)
        process_cpu = cpu - baseline_cpu if cpu >= baseline_cpu else None
        elapsed = time.perf_counter() - began if failure else max(results.values()) - began
        latencies = [job["service_ms"] / 1000 for job in jobs if job["error"] is None]
        sizes = [job["pdf_bytes"] for job in jobs if job["error"] is None]
        if cold:
            first_jobs = {index: next((job for job in jobs if job["job_id"].startswith(f"{index}-") and job["error"] is None), None)
                          for index in range(concurrency)}
            first_pdf = [began + job["end_s"] - launches[index] for index, job in first_jobs.items() if job]
            first_render = [job["service_ms"] / 1000 for job in first_jobs.values() if job]
        else:
            first_pdf = [end - launches[index] for index, (end, _) in warm.items()]
            first_render = [duration for _, duration in warm.values()]
        throughput = len(sizes) / elapsed
        stop.set()
        sampler.join()
        if failures:
            raise failures[0]
        peak_pss, peak_rss = samples[-1] if samples else (0, 0)
        completed = not failure
        return {
            "timed_out": timed_out,
            "batch_error": (("Timeout waiting for phase done" if timed_out else failure) + "; unobserved work is unknown") if failure else None,
            "unobserved_workers": concurrency - len(results) if failure else 0,
            "unknown_outcomes": sum(job["status"] == "started_unknown" for job in jobs),
            "pdfs": len(sizes),
            "attempts": len(jobs),
            "render_failures": len(jobs) - len(sizes),
            "fallbacks": sum(job.get("fallback", False) for job in jobs),
            "observed_renderer_restarts": sum(job["renderer_restarts"] or 0 for job in jobs),
            "jobs": jobs,
            "elapsed_s": elapsed,
            "pdf_per_s": throughput,
            "cpu_s": process_cpu,
            "cpu_ms_pdf": 1000 * process_cpu / len(sizes) if sizes and process_cpu is not None else None,
            "cgroup_cpu_s": cgroup_cpu_seconds(cgroup_start, cgroup_end),
            "cgroup_memory": cgroup_end,
            "p50_ms": 1000 * percentile(latencies, .50) if latencies else None,
            "p95_ms": 1000 * percentile(latencies, .95) if latencies else None,
            "p99_ms": 1000 * percentile(latencies, .99) if latencies else None,
            "max_ms": 1000 * max(latencies) if latencies else None,
            "warm_pss_mib": warm_pss,
            "warm_rss_mib": warm_rss,
            "peak_pss_mib": max(warm_pss or 0, peak_pss, final_pss),
            "peak_rss_mib": max(warm_rss or 0, peak_rss, final_rss),
            "first_pdf_ms_median": 1000 * statistics.median(first_pdf) if first_pdf else None,
            "first_render_ms_median": 1000 * statistics.median(first_render) if first_render else None,
            "startup_ms_by_worker": {str(index): 1000 * (end - launches[index]) for index, (end, _) in warm.items()} if cold else None,
            "first_pdf_ms_by_worker": {str(index): (1000 * (began + job["end_s"] - launches[index]) if job else None)
                                       for index, job in first_jobs.items()} if cold else None,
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
    return {
        "cpu_affinity": sorted(os.sched_getaffinity(0)),
        "kernel": os.uname().release,
        "architecture": os.uname().machine,
        "cgroup": read_cgroup(),
    }


def arrival_schedule(count, rate, seed, pattern="poisson"):
    """Return seeded Poisson, burst, or ramp offsets in seconds, starting at zero."""
    if count < 1 or not math.isfinite(rate) or rate <= 0:
        raise ValueError("count and arrival rate must be positive and finite")
    if pattern == "burst":
        return [0.0] * count
    if pattern == "ramp":
        return [math.sqrt(2 * index / rate) for index in range(count)]
    if pattern != "poisson":
        raise ValueError("unknown arrival pattern")
    randomizer = Random(seed)
    offsets = [0.0]
    for _ in range(count - 1):
        offsets.append(offsets[-1] + randomizer.expovariate(rate))
    return offsets


def open_worker(index, engine, candidate, chromium, paths, options, tasks, events, release):
    """Process externally scheduled jobs while preserving a persistent renderer."""
    try:
        documents = {str(path): (path, read_html(path)) for path in paths}
        fallback_engine = options.get("fallback_engine")
        with ExitStack() as stack, ExitStack() as fallback_stack:
            render = benchmark_renderer(stack, engine, candidate, chromium, options)
            fallback_render = (
                benchmark_renderer(fallback_stack, fallback_engine, options.get("fallback_candidate"),
                                   chromium, {"native_stage_timings": False})
                if fallback_engine else None
            )
            first = next(iter(documents.values()))
            if options.get("temperature", "warm") == "cold":
                events.put(("ready", index, (time.perf_counter(), None)))
            else:
                began = time.perf_counter()
                render(*first)
                first_end = time.perf_counter()
                for _ in range(options["warmup"]):
                    render(*first)
                events.put(("ready", index, (first_end, first_end - began)))
            while True:
                task = tasks.get()
                if task is None:
                    break
                job_id, source, origin, arrival = task
                started = time.perf_counter()
                artifact = None
                events.put(("started", index, {"worker": index, "job_id": str(job_id), "attempt": 1,
                    "phase": "measured", "source": source, "artifact": None, "error": "outcome unknown",
                    "primary_error": None, "fallback": False, "fallback_engine": None,
                    "status": "started_unknown", "native_profile": None, "arrival_s": arrival,
                    "start_s": started - origin, "end_s": None, "queue_ms": (started - origin - arrival) * 1000,
                    "service_ms": None, "pdf_bytes": 0, "renderer_restarts": None}))
                restarts_before = render.restarts + (fallback_render.restarts if fallback_render else 0)
                pdf, profile, error, fallback_used, primary_error = execute_render(
                    render, fallback_render, *documents[source]
                )
                size = 0
                if error is None:
                    size = len(pdf)
                    if directory := options.get("audit_directory"):
                        artifact = str(Path(directory) / f"open-{job_id}.pdf")
                        Path(artifact).write_bytes(pdf)
                finished = time.perf_counter()
                restarts_after = render.restarts + (fallback_render.restarts if fallback_render else 0)
                events.put(("job", index, {"worker": index, "job_id": str(job_id), "attempt": 1,
                    "phase": "measured", "source": source, "artifact": artifact,
                    "error": error, "primary_error": primary_error, "fallback": fallback_used,
                    "fallback_engine": fallback_engine if fallback_used else None,
                    "status": "completed" if error is None else "failed",
                    "native_profile": profile if error is None else None, "arrival_s": arrival, "start_s": started - origin,
                    "end_s": finished - origin, "queue_ms": (started - origin - arrival) * 1000,
                    "service_ms": (finished - started) * 1000, "pdf_bytes": size,
                    "renderer_restarts": restarts_after - restarts_before}))
            events.put(("done", index, time.perf_counter()))
            release.wait()
    except Exception:
        events.put(("error", index, traceback.format_exc()))


def open_trial(engine, paths, concurrency, options):
    """Run a finite open workload; ``jobs`` is the total arrival count.

    ``arrival_rate`` is arrivals/second and ``seed`` fixes the schedule. A phase
    timeout aborts the batch; this does not impose per-job render deadlines.
    """
    schedule = arrival_schedule(options["jobs"], options["arrival_rate"], options["seed"], options.get("arrival_pattern", "poisson"))
    ctx = mp.get_context("spawn")
    events, tasks, release = ctx.Queue(), ctx.Queue(), ctx.Event()
    workers, launches = [], {}
    stop = threading.Event()
    samples = deque(maxlen=1)
    failures = []

    def sample_memory():
        peak_pss = peak_rss = 0
        try:
            while not stop.is_set():
                _, pss, rss = snapshot(workers)
                peak_pss, peak_rss = max(peak_pss, pss), max(peak_rss, rss)
                samples.append((peak_pss, peak_rss))
                stop.wait(options["sample_ms"] / 1000)
        except Exception as exc:
            failures.append(exc)

    sampler = threading.Thread(target=sample_memory)
    completed = False
    try:
        cold = options.get("temperature", "warm") == "cold"
        if cold:
            cgroup_start = read_cgroup()
            origin = time.perf_counter()
            sampler.start()
        for index in range(concurrency):
            process = ctx.Process(target=open_worker, args=(index, engine, options["candidate"],
                options["chromium"], paths, options, tasks, events, release))
            launches[index] = time.perf_counter()
            process.start()
            workers.append(process)
        if cold:
            warm = {}
            baseline_cpu, warm_pss, warm_rss = 0, None, None
        else:
            warm = collect(events, workers, "ready", concurrency, options["timeout"])
            baseline_cpu, warm_pss, warm_rss = snapshot(workers)
            cgroup_start = read_cgroup()
            sampler.start()
            origin = time.perf_counter()
        deadline = origin + options["timeout"]
        jobs = {}
        next_job = 0
        done = 0
        sent_stop = False
        timed_out = False
        failure = None
        while done < concurrency:
            now = time.perf_counter()
            if now >= deadline:
                timed_out = True
                break
            while next_job < len(schedule) and now - origin >= schedule[next_job]:
                tasks.put((next_job, str(paths[next_job % len(paths)]), origin, schedule[next_job]))
                next_job += 1
            if next_job == len(schedule) and not sent_stop:
                for _ in workers:
                    tasks.put(None)
                sent_stop = True
            delay = min(.05, deadline - now)
            if next_job < len(schedule):
                delay = min(delay, max(0, origin + schedule[next_job] - now))
            try:
                kind, index, payload = events.get(timeout=delay)
            except Empty:
                failed = [process for process in workers if process.exitcode is not None]
                if failed:
                    failure = f"Worker exited during open load: {failed[0].exitcode}"
                    break
                continue
            if kind == "error":
                failure = f"Worker {index} failed:\n{payload}"
                break
            if kind in ("started", "job"):
                jobs[payload["job_id"]] = payload
            elif kind == "ready" and cold and index not in warm:
                warm[index] = payload
            elif kind == "done":
                done += 1
            else:
                raise RuntimeError(f"Unexpected worker event: {kind} from {index}")
        if timed_out or failure:
            while True:
                try:
                    kind, _, payload = events.get_nowait()
                except Empty:
                    break
                if kind == "started":
                    jobs.setdefault(payload["job_id"], payload)
                elif kind == "job":
                    if not timed_out or payload["end_s"] <= options["timeout"]:
                        jobs[payload["job_id"]] = payload
                    elif payload["start_s"] <= options["timeout"]:
                        jobs.setdefault(payload["job_id"], {
                            "worker": payload["worker"], "job_id": payload["job_id"], "attempt": 1,
                            "phase": "measured", "source": payload["source"], "artifact": None,
                            "error": "outcome unknown", "primary_error": None, "fallback": False,
                            "fallback_engine": None, "status": "started_unknown", "native_profile": None,
                            "arrival_s": payload["arrival_s"], "start_s": payload["start_s"], "end_s": None,
                            "queue_ms": payload["queue_ms"], "service_ms": None, "pdf_bytes": 0,
                            "renderer_restarts": None,
                        })
            observed_elapsed = options["timeout"] if timed_out else time.perf_counter() - origin
            for job_id, arrival in enumerate(schedule):
                key = str(job_id)
                if key not in jobs:
                    dispatched = job_id < next_job
                    jobs[key] = {"job_id": key, "attempt": 0,
                        "phase": "measured", "source": str(paths[job_id % len(paths)]),
                        "artifact": None, "native_profile": None,
                        "primary_error": None, "fallback": False, "fallback_engine": None,
                        "status": "queued_unobserved" if dispatched else "not_dispatched",
                        "error": ("queued; start unobserved" if dispatched else
                                  "dispatch missed deadline" if arrival <= observed_elapsed else
                                  "not arrived before batch ended"),
                        "arrival_s": arrival, "start_s": None, "end_s": None,
                        "queue_ms": None, "service_ms": None, "pdf_bytes": 0, "renderer_restarts": None}
            elapsed = observed_elapsed
        else:
            elapsed = max(job["end_s"] for job in jobs.values())
        jobs = list(jobs.values())
        cgroup_end = read_cgroup()
        cpu, final_pss, final_rss = snapshot(workers)
        process_cpu = cpu - baseline_cpu if cpu >= baseline_cpu else None
        stop.set()
        sampler.join()
        if failures:
            raise failures[0]
        peak_pss, peak_rss = samples[-1] if samples else (0, 0)
        jobs.sort(key=lambda job: int(job["job_id"]))
        successful = [job for job in jobs if job["error"] is None]
        service = [job["service_ms"] for job in successful]
        end_to_end = [(job["end_s"] - job["arrival_s"]) * 1000 for job in successful]
        throughput = len(successful) / elapsed
        completed = not timed_out and not failure
        queue = [job["queue_ms"] for job in jobs if job["queue_ms"] is not None]
        if cold:
            first_jobs = {index: min((job for job in successful if job.get("worker") == index),
                                     key=lambda job: job["end_s"], default=None)
                          for index in range(concurrency)}
            first_pdf = [origin + job["end_s"] - launches[index] for index, job in first_jobs.items() if job]
            first_render = [job["service_ms"] / 1000 for job in first_jobs.values() if job]
        else:
            first_pdf = [end - launches[index] for index, (end, _) in warm.items()]
            first_render = [duration for _, duration in warm.values()]
        return {"timed_out": timed_out, "batch_error": (failure or "Timeout waiting for open load") if not completed else None,
            "unknown_outcomes": sum(job["status"] == "started_unknown" for job in jobs),
            "queued_unobserved": sum(job["status"] == "queued_unobserved" for job in jobs), "cgroup_memory": cgroup_end, "cgroup_cpu_s": cgroup_cpu_seconds(cgroup_start, cgroup_end), "pdfs": len(successful),
            "scheduled": len(jobs), "attempts": sum(job["attempt"] for job in jobs),
            "not_arrived": sum(job["arrival_s"] > elapsed for job in jobs),
            "dispatch_missed": sum(job["error"] == "dispatch missed deadline" for job in jobs),
            "render_failures": sum(job["attempt"] and job["error"] is not None for job in jobs), "jobs": jobs,
            "fallbacks": sum(job.get("fallback", False) for job in jobs),
            "observed_renderer_restarts": sum(job["renderer_restarts"] or 0 for job in jobs),
            "elapsed_s": elapsed, "pdf_per_s": throughput, "cpu_s": process_cpu,
            "cpu_ms_pdf": 1000 * process_cpu / len(successful) if successful and process_cpu is not None else None,
            "p50_ms": percentile(end_to_end, .50) if end_to_end else None,
            "p95_ms": percentile(end_to_end, .95) if end_to_end else None,
            "p99_ms": percentile(end_to_end, .99) if end_to_end else None,
            "max_ms": max(end_to_end) if end_to_end else None,
            **{f"service_p{int(q * 100)}_ms": percentile(service, q) if service else None
               for q in (.50, .95, .99)},
            **{f"queue_p{int(q * 100)}_ms": percentile(queue, q) if queue else None
               for q in (.50, .95, .99)},
            "warm_pss_mib": warm_pss, "warm_rss_mib": warm_rss,
            "peak_pss_mib": max(warm_pss or 0, peak_pss, final_pss),
            "peak_rss_mib": max(warm_rss or 0, peak_rss, final_rss),
            "first_pdf_ms_median": 1000 * statistics.median(first_pdf) if first_pdf else None,
            "first_render_ms_median": 1000 * statistics.median(first_render) if first_render else None,
            "startup_ms_by_worker": {str(index): 1000 * (warm[index][0] - launch) if index in warm else None
                                     for index, launch in launches.items()} if cold else None,
            "first_pdf_ms_by_worker": {str(index): (1000 * (origin + job["end_s"] - launches[index]) if job else None)
                                       for index, job in first_jobs.items()} if cold else None,
            "pdf_bytes_mean": statistics.mean(job["pdf_bytes"] for job in successful) if successful else None,
            "modeled_usd_per_1000": rate_cost(throughput, options["vcpus"], options["memory_gib"],
                options["cpu_rate"], options["memory_rate"]) if throughput else None}
    finally:
        stop.set()
        if sampler.ident is not None:
            sampler.join()
        if completed:
            release.set()
            deadline = time.monotonic() + 5
            for process in workers:
                process.join(max(0, deadline - time.monotonic()))
        for child in reversed(processes(workers)):
            try:
                child.kill()
            except (psutil.NoSuchProcess, ProcessLookupError):
                pass
        for process in workers:
            process.join()
            process.close()
        tasks.cancel_join_thread()
        tasks.close()
        events.close()
