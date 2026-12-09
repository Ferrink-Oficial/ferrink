"""Compare frozen campaign references over the same declared population."""

import hashlib

from .campaign import campaign_report
from .plan import canonical_json


def select_reference(manifest, ledgers):
    """Select the lowest observed weighted cost among compatible references.

    ``manifest`` is a campaign manifest with ``references`` instead of
    ``reference``. Every scenario belongs to the same population for every
    comparison; incompatible references are excluded, while unknown coverage
    or incomplete compatible evidence prevents selection. Absolute costs use
    one currency and the campaign's fixed weights. Selection by observed cost
    does not demonstrate statistical superiority or grant milestone approval.
    """
    if not isinstance(manifest, dict) or 'reference' in manifest:
        raise ValueError('manifest must use references, not reference')
    refs = manifest.get('references')
    candidate = manifest.get('candidate')
    if (not isinstance(refs, list) or len(refs) < 2 or
            any(not isinstance(ref, str) or not ref for ref in refs) or
            len(set(refs)) != len(refs) or candidate in refs):
        raise ValueError('references must contain at least two distinct reference engines')
    reports = {}
    for ref in refs:
        single = {key: value for key, value in manifest.items() if key != 'references'}
        single['reference'] = ref
        reports[ref] = campaign_report(single, ledgers)
    status, costs = {}, {}
    for ref, report in reports.items():
        coverage = [scenario.get('coverage', {}) for scenario in report['scenarios']]
        # Unknown candidate coverage never permits selecting a reference.
        if any(flags.get(candidate) is False for flags in coverage):
            status[ref] = 'incompatible candidate'
        elif any(flags.get(candidate) is not True for flags in coverage):
            status[ref] = 'unknown candidate compatibility'
        elif any(flags.get(ref) is False for flags in coverage):
            status[ref] = 'incompatible'
        elif any(flags.get(ref) is not True for flags in coverage):
            status[ref] = 'unknown reference compatibility'
        elif report['aggregate']['status'] != 'compared':
            status[ref] = 'incomplete evidence'
        else:
            status[ref] = 'eligible'
            costs[ref] = report['aggregate']['reference_cost_per_thousand']
    uncertain = any(value not in ('eligible', 'incompatible') for value in status.values())
    selected = []
    if not uncertain and costs:
        lowest = min(costs.values())
        selected = [ref for ref in refs if costs.get(ref) == lowest]
    return {'manifest_sha256': hashlib.sha256(canonical_json(manifest)).hexdigest(),
            'population': [scenario['id'] for scenario in manifest['scenarios']],
            'reference_status': status, 'reference_cost_per_thousand': costs,
            'selected_references': selected,
            'status': 'selected' if selected else 'inconclusive', 'comparisons': reports,
            'note': 'Selection uses observed weighted costs for the declared common population; it does not approve a milestone.'}
