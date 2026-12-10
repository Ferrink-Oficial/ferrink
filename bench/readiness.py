"""Read-only inventory of declared campaign workload and observed batches."""

import hashlib

from .ledger import batch_key
from .plan import canonical_json


DIMENSIONS = ('cold', 'warm', 'open', 'closed', 'ramp', 'burst', 'concurrency',
              'sustained', 'saturation', 'invoice', 'table', 'images', 'real',
              'javascript', 'mixed')
CLASSES = frozenset(('invoice', 'table', 'images', 'real', 'javascript', 'mixed'))
CLAIMS = frozenset(('sustained', 'saturation'))


def readiness_report(manifest, ledgers):
    """Inventory dimensions and evidence without asserting milestone readiness.

    Scenario workload_classes and readiness_claims are manifest declarations,
    not independently validated fixture labels or proof of saturation/duration.
    Observed means all planned comparison batches are present, nonfailed, and
    fully audited, including invalid PDFs. It does not mean the result passes,
    fidelity is approved, the run was frozen beforehand, or the machine was
    dedicated. Plans and manifests are content-addressed for traceability only.
    """
    if not isinstance(manifest, dict) or not isinstance(ledgers, list):
        raise ValueError('manifest must be an object and ledgers an array')
    scenarios = manifest.get('scenarios')
    references = manifest.get('references', [manifest.get('reference')])
    candidate = manifest.get('candidate')
    if (not isinstance(scenarios, list) or not scenarios or not isinstance(references, list)
            or not references or any(not isinstance(e, str) or not e for e in [candidate, *references])
            or len(set([candidate, *references])) != 1 + len(references)):
        raise ValueError('manifest requires scenarios and distinct comparison engines')
    by_hash = {}
    for ledger in ledgers:
        if not isinstance(ledger, dict) or not isinstance(ledger.get('plan_sha256'), str):
            raise ValueError('invalid ledger')
        if ledger['plan_sha256'] in by_hash:
            raise ValueError('duplicate ledger')
        by_hash[ledger['plan_sha256']] = ledger
    dimensions = {name: [] for name in DIMENSIONS}
    ids, hashes = set(), set()
    for spec in scenarios:
        if not isinstance(spec, dict):
            raise ValueError('invalid scenario')
        ident, case, workers, plan = (spec.get(k) for k in ('id', 'case', 'workers', 'plan'))
        if (not isinstance(ident, str) or not ident or ident in ids or not isinstance(case, str)
                or not case or type(workers) is not int or workers < 1 or not isinstance(plan, dict)):
            raise ValueError('invalid scenario identity or plan')
        ids.add(ident)
        digest = hashlib.sha256(canonical_json(plan)).hexdigest()
        hashes.add(digest)
        parameters, batches = plan.get('parameters'), plan.get('batches')
        if not isinstance(parameters, dict) or not isinstance(batches, list):
            raise ValueError('plan requires parameters and batches')
        planned = [batch_key(row) for row in batches]
        if len(planned) != len(set(planned)):
            raise ValueError('duplicate planned batch')
        wanted = [key for key in planned if key[0] == case and key[2] == workers and key[1] in [candidate, *references]]
        repeats = {key[3] for key in wanted}
        paired = len(repeats) >= 2 and set(wanted) == {(case, engine, workers, repeat)
                                                   for engine in [candidate, *references] for repeat in repeats}
        issues = []
        if not paired:
            issues.append('missing planned paired repetitions')
        if parameters.get('native_stage_timings') is not False:
            issues.append('instrumented or unspecified timing mode')
        elapsed = []
        ledger = by_hash.get(digest)
        if ledger is None:
            issues.append('missing ledger')
        else:
            rows = ledger.get('records')
            if not isinstance(rows, list):
                raise ValueError('ledger requires records')
            indexed = {}
            for row in rows:
                key = batch_key(row)
                if key not in planned:
                    raise ValueError('unplanned ledger record')
                indexed.setdefault(key, []).append(row)
            for key in wanted:
                matches = indexed.get(key, [])
                if len(matches) != 1:
                    issues.append(f'{key}: missing or duplicate batch')
                    continue
                row = matches[0]
                duration = row.get('elapsed_s')
                if isinstance(duration, (int, float)) and type(duration) is not bool and 0 < duration < float('inf'):
                    elapsed.append(duration)
                attempts, audited, valid = (row.get(k) for k in ('attempts', 'audited', 'valid'))
                if (row.get('batch_error') or row.get('timed_out') or
                        any(type(x) is not int for x in (attempts, audited, valid)) or
                        not (0 <= valid <= audited == attempts and attempts > 0)):
                    issues.append(f'{key}: failed or incompletely audited batch')
        classes, claims = spec.get('workload_classes', []), spec.get('readiness_claims', [])
        if (not isinstance(classes, list) or any(not isinstance(x, str) or x not in CLASSES for x in classes)
                or len(classes) != len(set(classes)) or not isinstance(claims, list)
                or any(not isinstance(x, str) or x not in CLAIMS for x in claims) or len(claims) != len(set(claims))):
            raise ValueError('invalid workload classes or readiness claims')
        inferred = []
        temp = parameters.get('temperature')
        if temp in ('cold', 'warm'):
            inferred.append((temp, 'plan.parameters.temperature'))
        arrival = parameters.get('arrival_rate')
        if arrival is None and 'arrival_rate' in parameters:
            inferred.append(('closed', 'plan.parameters.arrival_rate'))
        elif isinstance(arrival, (int, float)) and not isinstance(arrival, bool) and arrival > 0:
            inferred.append(('open', 'plan.parameters.arrival_rate'))
            pattern = parameters.get('arrival_pattern')
            if pattern in ('ramp', 'burst'):
                inferred.append((pattern, 'plan.parameters.arrival_pattern'))
        if workers > 1:
            inferred.append(('concurrency', 'plan batch workers'))
        cases, tags = plan.get('cases', {}), plan.get('fixture_tags', {})
        paths = cases.get(case, []) if isinstance(cases, dict) else []
        observed_classes = set()
        if isinstance(paths, list) and all(isinstance(path, str) for path in paths):
            if len(set(paths)) > 1:
                observed_classes.add('mixed')
            if isinstance(tags, dict):
                for path in paths:
                    labels = tags.get(path)
                    if isinstance(labels, list):
                        observed_classes.update(label for label in labels if isinstance(label, str) and label in CLASSES)
        inferred += [(name, 'frozen plan fixture tags or membership') for name in sorted(observed_classes)]
        inferred += [(name, 'manifest scenario workload_classes (unverified declaration)')
                     for name in classes if name not in observed_classes]
        inferred += [(name, 'manifest scenario readiness_claims (unverified declaration)') for name in claims]
        for name, source in inferred:
            dimensions[name].append({'scenario': ident, 'case': case, 'workers': workers,
                                     'plan_sha256': digest, 'source': source,
                                     'batches_observed': not issues, 'issues': list(issues),
                                     'observed_elapsed_s': [min(elapsed), max(elapsed)] if elapsed else None})
    if set(by_hash) - hashes:
        raise ValueError('unplanned ledger')
    return {'manifest_sha256': hashlib.sha256(canonical_json(manifest)).hexdigest(),
            'dimensions': {name: {'status': 'present' if entries else 'missing',
                                 'batches_observed': any(entry['batches_observed'] for entry in entries),
                                 'evidence': entries}
                           for name, entries in dimensions.items()},
            'note': 'Inventory only: declarations and batch observations do not establish workload classification, pre-freezing, fidelity, runner suitability, saturation, sustained duration or milestone approval.'}
