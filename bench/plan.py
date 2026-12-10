"""Frozen workload declarations for reproducible benchmark execution."""

import hashlib
import json
from itertools import product
from random import Random


def batch_order(scenarios, engines, workers, repetitions, seed):
    cells = list(product(scenarios, dict.fromkeys(engines), dict.fromkeys(workers)))
    randomizer = Random(seed)
    for repeat in range(1, repetitions + 1):
        randomizer.shuffle(cells)
        for case, engine, concurrency in cells:
            yield case, engine, concurrency, repeat


def canonical_json(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")


def make_plan(parameters, cases, batches, fingerprints):
    return {
        "schema": 1,
        "parameters": parameters,
        "cases": cases,
        "batches": [dict(case=case, engine=engine, workers=workers, repeat=repeat)
                    for case, engine, workers, repeat in batches],
        "fingerprints": fingerprints,
    }


def verify_plan(path, actual):
    frozen = json.loads(path.read_text(encoding="utf-8"))
    if canonical_json(frozen) != canonical_json(actual):
        changed = [key for key in actual if not isinstance(frozen, dict)
                   or canonical_json(frozen.get(key)) != canonical_json(actual[key])]
        raise ValueError(f"Frozen benchmark plan differs: {', '.join(changed) or 'schema'}")
    return hashlib.sha256(canonical_json(frozen)).hexdigest()
