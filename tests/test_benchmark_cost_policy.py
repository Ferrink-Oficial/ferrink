import copy
import unittest

from pdfbench.cost_policy import COMPONENTS, derive_costs, validate_policy, verify_ledger_charges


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


if __name__ == '__main__':
    unittest.main()
