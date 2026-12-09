"""Build a comparison ledger from frozen-plan results and explicit costs."""

import hashlib

from .comparison import COST_COMPONENTS, _number
from .plan import canonical_json


_KEYS = ("case", "engine", "workers", "repeat")


def batch_key(row):
    if not isinstance(row, dict) or any(key not in row for key in _KEYS):
        raise ValueError("Every batch requires case, engine, workers and repeat")
    case, engine, workers, repeat = (row[key] for key in _KEYS)
    if (not isinstance(case, str) or not case or not isinstance(engine, str) or not engine
            or any(isinstance(value, bool) or not isinstance(value, int) or value < 1
                   for value in (workers, repeat))):
        raise ValueError("Invalid batch key")
    return case, engine, workers, repeat


def _index(rows, label):
    if not isinstance(rows, list):
        raise ValueError(f"{label} must be an array")
    result = {}
    for row in rows:
        key = batch_key(row)
        if key in result:
            raise ValueError(f"Duplicate {label} batch: {key}")
        result[key] = row
    return result


def build_ledger(results, costs, coverage):
    """Build records for every planned batch, including unexecuted batches.

    ``results`` is the results.json object including its embedded plan and hash;
    ``costs`` is a list of batch keys with a ``costs`` component mapping;
    ``coverage`` is the separate case/engine compatibility mapping. Costs are
    never inferred from throughput or rates. Missing costs make a row invalid
    for comparison. The plan hash verifies consistency, not when it was frozen.
    """
    if not isinstance(results, dict) or not isinstance(results.get("plan"), dict):
        raise ValueError("Results must include the frozen plan")
    plan = results["plan"]
    digest = hashlib.sha256(canonical_json(plan)).hexdigest()
    if results.get("plan_sha256") != digest:
        raise ValueError("Results plan hash does not match the embedded plan")
    if not isinstance(coverage, dict) or any(not isinstance(value, dict) for value in coverage.values()):
        raise ValueError("Coverage must map cases to engine compatibility mappings")
    planned = _index(plan.get("batches"), "planned")
    if not planned:
        raise ValueError("Plan has no batches")
    observed = _index(results.get("results"), "result")
    priced = _index(costs, "cost")
    for label, rows in (("result", observed), ("cost", priced)):
        extra = set(rows) - set(planned)
        if extra:
            raise ValueError(f"Unplanned {label} batch: {sorted(extra)!r}")
    records = []
    for key, declaration in planned.items():
        row = {name: declaration[name] for name in _KEYS}
        result = observed.get(key)
        if result is None:
            row["batch_error"] = "planned batch missing from results"
        elif result.get("batch_error"):
            row["batch_error"] = result["batch_error"]
        if result is not None and (not result.get("batch_error") or result.get("jobs") is not None):
            jobs = result.get("jobs")
            if not isinstance(jobs, list) or any(not isinstance(job, dict) for job in jobs):
                raise ValueError(f"Missing or invalid jobs for {key}")
            attempts = sum(job.get("attempt", 1) == 1 for job in jobs)
            if any(type(job.get("attempt", 1)) is not int or job.get("attempt", 1) not in (0, 1)
                   for job in jobs):
                raise ValueError(f"Invalid attempt marker for {key}")
            if type(result.get("attempts")) is not int or result["attempts"] != attempts:
                raise ValueError(f"Attempt count differs from jobs for {key}")
            statuses = [job.get("audit_status") for job in jobs if job.get("attempt", 1) == 1]
            if any(status not in (None, "valid", "invalid") for status in statuses):
                raise ValueError(f"Invalid audit status for {key}")
            audited = sum(status in ("valid", "invalid") for status in statuses)
            valid = statuses.count("valid")
            audit = result.get("audit")
            if audit is not None and (not isinstance(audit, dict) or any(
                    audit.get(name) != value for name, value in
                    (("attempts", attempts), ("audited", audited), ("valid", valid)))):
                raise ValueError(f"Audit counts differ from jobs for {key}")
            row.update(attempts=attempts, audited=audited, valid=valid,
                       p95_ms=result.get("p95_ms"), elapsed_s=result.get("elapsed_s"),
                       timed_out=result.get("timed_out", False),
                       dispatch_missed=result.get("dispatch_missed", 0))
            if "unobserved_workers" in result:
                row["unobserved_workers"] = result["unobserved_workers"]
            if "fallbacks" in result:
                row["fallbacks"] = result["fallbacks"]
        if key in priced:
            components = priced[key].get("costs")
            if not isinstance(components, dict) or set(components) != set(COST_COMPONENTS):
                raise ValueError(f"Cost components incomplete for {key}")
            for name, value in components.items():
                _number(value, name)
            row["costs"] = dict(components)
        records.append(row)
    return {"plan_sha256": digest, "records": records, "coverage": coverage}
