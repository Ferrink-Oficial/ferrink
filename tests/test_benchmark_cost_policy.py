import copy
import unittest

from bench.cost_policy import COMPONENTS, derive_costs, validate_policy, verify_ledger_charges


def policy():
    return {'currency': 'USD', 'rates': {name: {'amount': index, 'unit': name + '-unit'}
                                         for index, name in enumerate(COMPONENTS)}}


def usage():
    return {name: {'quantity': 2, 'unit': name + '-unit'} for name in COMPONENTS}


class CostPolicyTests(unittest.TestCase):
    def test_calculates_each_component_including_zero_rate(self):
        self.assertEqual(derive_costs(policy(), usage()),
                         {name: index * 2 for index, name in enumerate(COMPONENTS)})

    def test_ledger_costs_are_checked_against_retained_usage(self):
        key = {"case": "invoice", "engine": "candidate", "workers": 1, "repeat": 1}
        raw = dict(key, usage=usage())
        row = dict(key, costs=derive_costs(policy(), usage()))
        ledger = {"cost_policy": policy(), "usage": [raw], "records": [row]}
        planned = {("invoice", "candidate", 1, 1)}
        verify_ledger_charges(policy(), ledger, planned)
        row["costs"]["processing"] += 1
        with self.assertRaisesRegex(ValueError, "differs"):
            verify_ledger_charges(policy(), ledger, planned)

    def test_missing_and_extra_components_rejected_even_with_zero_rate(self):
        for field in ('startup', 'other'):
            bad_usage = usage()
            del bad_usage[field]
            with self.assertRaises(ValueError):
                derive_costs(policy(), bad_usage)
        bad_policy = policy()
        bad_policy['rates']['extra'] = {'amount': 1, 'unit': 'x'}
        with self.assertRaises(ValueError):
            validate_policy(bad_policy)

    def test_invalid_values_units_and_overflow(self):
        for value in (-1, float('inf'), float('nan'), True, '1', 10**400):
            with self.subTest(value=str(value)[:20]):
                bad = usage()
                bad['processing']['quantity'] = value
                with self.assertRaises(ValueError):
                    derive_costs(policy(), bad)
        bad = usage()
        bad['queue']['unit'] = 'seconds'
        with self.assertRaises(ValueError):
            derive_costs(policy(), bad)
        bad_policy = policy()
        bad_policy['rates']['startup']['amount'] = 1e308
        bad = usage()
        bad['startup']['quantity'] = 1e308
        with self.assertRaises(ValueError):
            derive_costs(bad_policy, bad)
        bad_policy = copy.deepcopy(policy())
        bad_policy['currency'] = ' '
        with self.assertRaises(ValueError):
            validate_policy(bad_policy)

class ReferencePolicyCliTests(unittest.TestCase):
    def test_frozen_plan_usage_ledger_and_mismatched_unit(self):
        import hashlib
        import json
        import subprocess
        import sys
        import tempfile
        from pathlib import Path
        from bench.plan import canonical_json
        root = Path(__file__).resolve().parents[1]
        reference = json.loads((root / 'bench/baseline/calibrated-cost-policy.json').read_text())
        key = {'case': 'invoice', 'engine': 'candidate', 'workers': 1, 'repeat': 1}
        plan = {'batches': [key], 'cost_policy': reference}
        results = {'plan': plan, 'plan_sha256': hashlib.sha256(canonical_json(plan)).hexdigest(),
                   'results': [{**key, 'attempts': 1, 'jobs': [{'audit_status': 'valid'}], 'p95_ms': 25}]}
        quantities = {'startup': 1, 'idle': 2, 'queue': 3, 'processing': 4, 'storage': 1_000_000, 'other': 1}
        usage = {name: {'quantity': value, 'unit': reference['rates'][name]['unit']} for name, value in quantities.items()}
        with tempfile.TemporaryDirectory() as td:
            d = Path(td)
            for name, content in [('results', results), ('usage', [{**key, 'usage': usage}]), ('coverage', {'invoice': {'candidate': True}})]:
                (d / (name + '.json')).write_text(json.dumps(content))
            cmd = [sys.executable, '-m', 'bench', 'ledger', str(d/'results.json'), str(d/'usage.json'), str(d/'coverage.json'), '--usage', '--output', str(d/'ledger.json')]
            subprocess.run(cmd, cwd=root, check=True, capture_output=True)
            ledger = json.loads((d/'ledger.json').read_text())
            self.assertAlmostEqual(ledger['records'][0]['costs']['processing'], 4 * 0.0000112444)
            self.assertAlmostEqual(ledger['records'][0]['costs']['storage'], 1_000_000 * 0.000000000023)
            verify_ledger_charges(reference, ledger, {('invoice', 'candidate', 1, 1)})
            usage['processing']['unit'] = 'second'
            (d/'usage.json').write_text(json.dumps([{**key, 'usage': usage}]))
            self.assertNotEqual(subprocess.run(cmd, cwd=root, capture_output=True).returncode, 0)


if __name__ == '__main__':
    unittest.main()
