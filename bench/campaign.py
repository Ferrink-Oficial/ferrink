"""Frozen, stratified campaign comparisons; never grants milestone approval."""

import hashlib
import random

from .comparison import _number, _validate_settings, percentile_interval, run_cost
from .cost_policy import validate_policy, verify_ledger_charges
from .coverage import derive_coverage
from .ledger import batch_key
from .plan import canonical_json


def campaign_report(manifest, ledgers):
    """Compare a complete, explicitly weighted population of paired scenarios.

    Each scenario supplies id, class, weight, case, workers and its complete
    frozen plan. The plan hash links the scenario to a ledger. Bootstrap draws
    paired repetitions independently within each scenario; scenario weights
    apply to each engine's cost per valid PDF and mean repetition p95 before
    calculating the ratio. Classes use the same weights, normalized within the
    class. Missing evidence is inconclusive, never silently reweighted.
    """
    if not isinstance(manifest, dict) or not isinstance(ledgers, list):
        raise ValueError('manifest must be an object and ledgers an array')
    candidate, reference = manifest.get('candidate'), manifest.get('reference')
    if not all(isinstance(x, str) and x for x in (candidate, reference)) or candidate == reference:
        raise ValueError('candidate and reference must be distinct engine names')
    seed, resamples, confidence = (manifest.get(k) for k in ('seed', 'resamples', 'confidence'))
    _validate_settings(seed, resamples, confidence)
    scenarios = manifest.get('scenarios')
    if not isinstance(scenarios, list) or not scenarios:
        raise ValueError('scenarios must be a nonempty array')
    indexed = {}
    for ledger in ledgers:
        if not isinstance(ledger, dict) or not isinstance(ledger.get('plan_sha256'), str):
            raise ValueError('each ledger requires a plan hash')
        digest = ledger['plan_sha256']
        if digest in indexed:
            raise ValueError('duplicate ledger plan hash')
        indexed[digest] = ledger
    ids, cells, hashes, prepared = set(), set(), set(), []
    currencies = set()
    verified_costs = set()
    for spec in scenarios:
        if not isinstance(spec, dict):
            raise ValueError('invalid scenario')
        ident, group, case = (spec.get(k) for k in ('id', 'class', 'case'))
        workers, plan = spec.get('workers'), spec.get('plan')
        if not all(isinstance(x, str) and x for x in (ident, group, case)):
            raise ValueError('scenario id, class and case must be nonempty strings')
        if ident in ids or type(workers) is not int or workers < 1 or not isinstance(plan, dict):
            raise ValueError('duplicate scenario id or invalid workers/plan')
        ids.add(ident)
        weight = _number(spec.get('weight'), 'weight', positive=True)
        digest = hashlib.sha256(canonical_json(plan)).hexdigest()
        cell = (digest, case, workers)
        if cell in cells:
            raise ValueError('duplicate scenario cell')
        cells.add(cell)
        hashes.add(digest)
        policy = plan.get('cost_policy')
        if 'cost_policy' in plan:
            validate_policy(policy)
            currencies.add(policy['currency'])
        else:
            currencies.add(None)
        parameters = plan.get('parameters')
        if not isinstance(parameters, dict) or type(parameters.get('native_stage_timings')) is not bool:
            raise ValueError('plan must explicitly declare native_stage_timings')
        batches = plan.get('batches')
        if not isinstance(batches, list):
            raise ValueError('plan must declare batches')
        planned_keys = {batch_key(row) for row in batches}
        if len(planned_keys) != len(batches):
            raise ValueError('duplicate planned batch')
        planned = [(repeat, engine) for batch_case, engine, count, repeat in planned_keys
                   if batch_case == case and count == workers and engine in (candidate, reference)]
        repeats = sorted({repeat for repeat, _ in planned if type(repeat) is int and repeat > 0})
        if len(repeats) < 2 or len(planned) != 2 * len(repeats) or set(planned) != {(r, e) for r in repeats for e in (candidate, reference)}:
            raise ValueError('scenario requires complete unique paired planned repetitions')
        entry = {'id': ident, 'class': group, 'weight': weight, 'case': case,
                 'workers': workers, 'plan_sha256': digest, 'repetitions': repeats,
                 'status': 'inconclusive', 'reasons': [], 'fidelity_evidence_bound': False,
                 'cost_evidence_bound': False}
        if parameters['native_stage_timings']:
            entry['reasons'].append('instrumented plan is diagnostic only')
        ledger = indexed.get(digest)
        pairs = []
        if ledger is None:
            entry['reasons'].append('missing ledger')
        else:
            records, coverage = ledger.get('records'), ledger.get('coverage')
            if 'fidelity_expectations' in plan:
                coverage = derive_coverage(plan, ledger.get('fidelity_reports') or {},
                                           comparison=(candidate, reference))
                entry['fidelity_evidence_bound'] = True
            if not isinstance(records, list) or not isinstance(coverage, dict):
                raise ValueError('ledger requires records and coverage')
            if policy is not None:
                if digest not in verified_costs:
                    verify_ledger_charges(policy, ledger, planned_keys)
                    verified_costs.add(digest)
                entry['cost_evidence_bound'] = True
            record_keys = [batch_key(row) for row in records]
            if set(record_keys) - planned_keys:
                raise ValueError('ledger contains unplanned or invalid records')
            flags = coverage.get(case, {})
            entry['coverage'] = {e: flags.get(e) if isinstance(flags, dict) and type(flags.get(e)) is bool else None for e in (candidate, reference)}
            if not isinstance(flags, dict) or any(flags.get(e) is not True for e in (candidate, reference)):
                entry['reasons'].append('coverage is incompatible or unknown')
            for repeat in repeats:
                pair = []
                for engine in (candidate, reference):
                    rows = [r for r in records if isinstance(r, dict) and
                            (r.get('case'), r.get('workers'), r.get('repeat'), r.get('engine')) == (case, workers, repeat, engine)]
                    if len(rows) != 1:
                        entry['reasons'].append(f'{engine} repetition {repeat}: missing or duplicate')
                        continue
                    row = rows[0]
                    try:
                        if row.get('batch_error') or row.get('timed_out'):
                            raise ValueError('batch failed')
                        cost, _ = run_cost(row)
                        if row['audited'] != row['attempts']:
                            raise ValueError('incomplete audit')
                        if not row['valid'] or not cost:
                            raise ValueError('zero valid PDFs or cost')
                        latency = _number(row.get('p95_ms'), 'p95_ms', positive=True)
                        pair.append((cost, row['valid'], latency, bool(row.get('dispatch_missed') or row['valid'] < row['attempts'])))
                    except (ValueError, KeyError, TypeError) as error:
                        entry['reasons'].append(f'{engine} repetition {repeat}: {error}')
                if len(pair) == 2:
                    pairs.append(pair)
        if not entry['reasons']:
            entry['status'] = 'compared'
        prepared.append((entry, pairs))
    if len(currencies) != 1:
        raise ValueError('campaign requires one cost currency and consistent policy evidence')
    if set(indexed) - hashes:
        raise ValueError('unplanned ledger')
    # Every candidate/reference cell in each embedded plan must be represented.
    for spec in scenarios:
        digest = hashlib.sha256(canonical_json(spec['plan'])).hexdigest()
        for batch in spec['plan']['batches']:
            if batch['engine'] in (candidate, reference) and (digest, batch['case'], batch['workers']) not in cells:
                raise ValueError('campaign omits a planned scenario')

    def aggregate(items):
        if any(entry['status'] != 'compared' for entry, _ in items):
            return {'status': 'inconclusive', 'reason': 'incomplete scenario evidence'}
        def ratios(samples):
            totals = [[0., 0.] for _ in range(2)]
            for (entry, _), sample in zip(items, samples):
                for side in (0, 1):
                    totals[side][0] += entry['weight'] * sum(p[side][0] for p in sample) / sum(p[side][1] for p in sample)
                    totals[side][1] += entry['weight'] * sum(p[side][2] for p in sample) / len(sample)
            weight = sum(entry['weight'] for entry, _ in items)
            return [totals[0][i] / totals[1][i] for i in (0, 1)] + [1000 * totals[side][0] / weight for side in (0, 1)]
        rng = random.Random(seed)
        point = ratios([pairs for _, pairs in items])
        samples = [ratios([rng.choices(pairs, k=len(pairs)) for _, pairs in items]) for _ in range(resamples)]
        intervals = [percentile_interval((sample[index] for sample in samples), confidence)
                     for index in (0, 1)]
        eligible = not any(side[3] for _, pairs in items for pair in pairs for side in pair)
        return {'status': 'compared', 'cost_ratio': point[0], 'p95_ratio': point[1],
                'cost_ratio_interval': intervals[0], 'p95_ratio_interval': intervals[1],
                'candidate_cost_per_thousand': point[2], 'reference_cost_per_thousand': point[3],
                'latency_gate_eligible': eligible,
                'fidelity_evidence_bound': all(entry['fidelity_evidence_bound'] for entry, _ in items),
                'cost_evidence_bound': all(entry['cost_evidence_bound'] for entry, _ in items),
                'currency': next(iter(currencies)),
                'thresholds_met': eligible and intervals[0][1] <= .8 and intervals[1][1] <= 1.0}

    return {'manifest_sha256': hashlib.sha256(canonical_json(manifest)).hexdigest(),
            'scenarios': [{**entry, 'comparison': aggregate([(entry, pairs)])} for entry, pairs in prepared],
            'classes': {group: aggregate([item for item in prepared if item[0]['class'] == group])
                        for group in sorted({entry['class'] for entry, _ in prepared})},
            'aggregate': aggregate(prepared),
            'method': 'stratified paired percentile bootstrap; ratio of weighted per-scenario pooled cost per valid PDF and mean repetition p95',
            'seed': seed, 'resamples': resamples, 'confidence': confidence,
            'note': 'Supplied plans, costs and coverage do not establish pre-freezing, fidelity, or milestone approval.'}
