"""Paired, reproducible descriptive comparisons of fully accounted benchmark runs.

This module does not establish that the protocol was frozen before execution or
that a machine, fidelity audit, and coverage are suitable for a milestone gate.
"""

from decimal import Decimal, ROUND_CEILING
import math
import random


COST_COMPONENTS = ("startup", "idle", "queue", "processing", "storage", "other")


def _number(value, name, *, positive=False):
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        raise ValueError(f"{name} must be finite")
    if value < 0 or (positive and value == 0):
        raise ValueError(f"{name} must be {'positive' if positive else 'nonnegative'}")
    return value


def run_cost(run):
    """Return total allocated cost and cost per thousand audited valid PDFs.

    Costs are explicit currency amounts for the entire run, including failed
    attempts and all allocated resources. Unknown components are rejected.
    """
    costs = run["costs"]
    if set(costs) != set(COST_COMPONENTS):
        raise ValueError("costs must specify every cost component")
    total = sum(_number(costs[key], key) for key in COST_COMPONENTS)
    attempts, valid, audited = (run[key] for key in ("attempts", "valid", "audited"))
    for key, value in (("attempts", attempts), ("valid", valid), ("audited", audited)):
        if isinstance(value, bool) or not isinstance(value, int) or value < 0:
            raise ValueError(f"{key} must be a nonnegative integer")
    if valid > audited or audited > attempts:
        raise ValueError("counts must satisfy valid <= audited <= attempts")
    if not attempts:
        raise ValueError("a run must include attempts")
    return total, 1000 * total / valid if valid else None


def _validate_settings(seed, resamples, confidence):
    if not isinstance(seed, int) or isinstance(seed, bool):
        raise ValueError("seed must be an integer")
    if not isinstance(resamples, int) or isinstance(resamples, bool) or resamples < 2:
        raise ValueError("resamples must be an integer of at least two")
    _number(confidence, "confidence", positive=True)
    if confidence >= 1:
        raise ValueError("confidence must be less than one")


def percentile_interval(values, confidence):
    ordered = sorted(values)
    tail = (Decimal(1) - Decimal(str(confidence))) / 2
    return [ordered[int((q * len(ordered)).to_integral_value(rounding=ROUND_CEILING)) - 1]
            for q in (tail, 1 - tail)]


def paired_comparison(pairs, *, seed, resamples, confidence):
    """Bootstrap paired repetitions; return percentile intervals for ratios.

    Each pair contains candidate and reference runs, each with attempts, valid,
    audited, costs and p95_ms. Cost is total cost divided by total valid PDFs;
    p95 is the arithmetic mean of the per-repetition p95 values. Pairs, not
    individual jobs, are sampled with replacement. The caller must predeclare
    this statistic, confidence, resample count, population and collection plan.
    A zero-valid repetition makes the comparison inconclusive rather than being
    removed; this prevents selection of successful repetitions.
    """
    _validate_settings(seed, resamples, confidence)
    if len(pairs) < 2:
        raise ValueError("at least two paired repetitions are required")
    values = []
    has_failures = False
    for pair in pairs:
        item = []
        for name in ("candidate", "reference"):
            run = pair[name]
            total, _ = run_cost(run)
            if run["audited"] != run["attempts"]:
                return {"conclusive": False, "reason": "incomplete attempt audit"}
            has_failures |= bool(run.get("timed_out") or run.get("dispatch_missed")
                                 or run["valid"] < run["attempts"])
            latency = run.get("p95_ms")
            if run["valid"]:
                latency = _number(latency, "p95_ms", positive=True)
            item.append((total, run["valid"], latency))
        values.append(item)
    if any(side[1] == 0 for pair in values for side in pair):
        return {"conclusive": False, "reason": "zero valid PDFs in a repetition"}
    if any(side[0] == 0 for pair in values for side in pair):
        raise ValueError("total cost must be positive for both engines in every repetition")

    def ratios(sample):
        candidate_cost = sum(pair[0][0] for pair in sample) / sum(pair[0][1] for pair in sample)
        reference_cost = sum(pair[1][0] for pair in sample) / sum(pair[1][1] for pair in sample)
        candidate_p95 = sum(pair[0][2] for pair in sample)
        reference_p95 = sum(pair[1][2] for pair in sample)
        return candidate_cost / reference_cost, candidate_p95 / reference_p95

    randomizer = random.Random(seed)
    samples = [ratios(randomizer.choices(values, k=len(values))) for _ in range(resamples)]
    cost, latency = ratios(values)
    cost_interval, p95_interval = [percentile_interval((sample[index] for sample in samples), confidence)
                                   for index in (0, 1)]
    return {
        "conclusive": True,
        "method": "paired percentile bootstrap; ratio of pooled cost per valid PDF; ratio of mean run p95",
        "seed": seed, "resamples": resamples, "confidence": confidence,
        "repetitions": len(values),
        "cost_ratio": cost, "cost_ratio_interval": cost_interval,
        "p95_ratio": latency, "p95_ratio_interval": p95_interval,
        "thresholds_met": not has_failures and cost_interval[1] <= 0.8 and p95_interval[1] <= 1.0,
        "latency_gate_eligible": not has_failures,
        "note": "Statistical thresholds alone do not establish milestone approval.",
    }


def comparison_report(records, *, candidate, references, coverage, seed, resamples, confidence):
    """Match explicit cost-ledger rows and retain missing or ineligible evidence.

    Rows are keyed by case, workers, repeat, engine. The coverage mapping is
    case -> engine -> True (compatible), False (excluded), or None (unknown).
    Each scenario uses the union of repetition identifiers for its engines;
    missing, duplicate, failed or unaudited rows make it inconclusive. The
    caller must provide coverage for every engine and a complete ledger; this
    function does not independently verify either or approve a milestone.
    """
    _validate_settings(seed, resamples, confidence)
    if not isinstance(records, list) or not isinstance(coverage, dict):
        raise ValueError("records must be an array and coverage must be an object")
    if any(not isinstance(flags, dict) for flags in coverage.values()):
        raise ValueError("each coverage entry must map engine names to compatibility")
    if not records:
        raise ValueError("comparison ledger has no records")
    if not references or candidate in references or len(set(references)) != len(references):
        raise ValueError("references must be distinct and exclude the candidate")
    engines = [candidate, *references]
    indexed = {}
    scenarios = set()
    for row in records:
        key = tuple(row[name] for name in ("case", "workers", "repeat", "engine"))
        if key[3] not in engines:
            continue
        scenarios.add((key[0], key[1]))
        indexed.setdefault(key, []).append(row)
    result = []
    for case, workers in sorted(scenarios):
        repetitions = sorted({key[2] for key in indexed if key[0] == case and key[1] == workers})
        for reference in references:
            entry = {"case": case, "workers": workers, "candidate": candidate,
                     "reference": reference, "repetitions": repetitions, "reasons": []}
            flags = [coverage.get(case, {}).get(engine) for engine in (candidate, reference)]
            if any(flag is False for flag in flags):
                entry.update(status="excluded", reasons=["declared incompatible coverage"])
            elif any(flag is not True for flag in flags):
                entry.update(status="inconclusive", reasons=["coverage is unknown"])
            else:
                pairs = []
                for repeat in repetitions:
                    pair = {}
                    for label, engine in (("candidate", candidate), ("reference", reference)):
                        rows = indexed.get((case, workers, repeat, engine), [])
                        if len(rows) != 1:
                            entry["reasons"].append(f"{engine} repetition {repeat}: {'missing' if not rows else 'duplicate'}")
                            continue
                        row = rows[0]
                        if row.get("batch_error") or row.get("timed_out"):
                            entry["reasons"].append(f"{engine} repetition {repeat}: batch failed")
                            continue
                        pair[label] = row
                    if len(pair) == 2:
                        pairs.append(pair)
                if len(repetitions) < 2:
                    entry["reasons"].append("at least two paired repetitions are required")
                if not entry["reasons"]:
                    try:
                        comparison = paired_comparison(pairs, seed=seed, resamples=resamples, confidence=confidence)
                    except (ValueError, KeyError, TypeError) as error:
                        entry["reasons"].append(f"invalid or incomplete ledger: {error}")
                    else:
                        if comparison["conclusive"]:
                            entry.update(status="compared", comparison=comparison)
                        else:
                            entry["reasons"].append(comparison["reason"])
                if "status" not in entry:
                    entry["status"] = "inconclusive"
            result.append(entry)
    missing_cases = sorted(set(coverage) - {case for case, _ in scenarios})
    return {"comparisons": result, "missing_cases": missing_cases, "note": "Coverage and cost inputs are caller supplied; no milestone approval is implied."}
