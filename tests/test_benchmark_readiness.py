import hashlib
import unittest

from pdfbench.plan import canonical_json
from pdfbench.readiness import DIMENSIONS, readiness_report


def fixture():
    batches = [dict(case='invoice', engine=e, workers=2, repeat=r)
               for e in ('candidate', 'r1', 'r2') for r in (1, 2)]
    plan = {'parameters': {'temperature': 'cold', 'arrival_rate': 2,
                           'arrival_pattern': 'ramp', 'native_stage_timings': False},
            'batches': batches}
    manifest = {'candidate': 'candidate', 'references': ['r1', 'r2'],
                'scenarios': [{'id': 'one', 'case': 'invoice', 'workers': 2, 'plan': plan,
                               'workload_classes': ['invoice'], 'readiness_claims': ['sustained']}]}
    ledger = {'plan_sha256': hashlib.sha256(canonical_json(plan)).hexdigest(),
              'records': [{**row, 'attempts': 2, 'audited': 2, 'valid': 1} for row in batches]}
    return manifest, [ledger]


class ReadinessTests(unittest.TestCase):
    def test_inventory_and_provenance(self):
        manifest, ledgers = fixture()
        report = readiness_report(manifest, ledgers)
        self.assertEqual(set(report['dimensions']), set(DIMENSIONS))
        for name in ('cold', 'open', 'ramp', 'concurrency', 'invoice', 'sustained'):
            entry = report['dimensions'][name]['evidence'][0]
            self.assertTrue(entry['batches_observed'])
            self.assertEqual(entry['plan_sha256'], ledgers[0]['plan_sha256'])
        self.assertEqual(report['dimensions']['warm']['status'], 'missing')
        self.assertIn('unverified', report['dimensions']['sustained']['evidence'][0]['source'])

    def test_absent_partial_failed_and_diagnostic(self):
        manifest, ledgers = fixture()
        self.assertFalse(readiness_report(manifest, [])['dimensions']['cold']['evidence'][0]['batches_observed'])
        ledgers[0]['records'].pop()
        self.assertFalse(readiness_report(manifest, ledgers)['dimensions']['cold']['evidence'][0]['batches_observed'])
        manifest, ledgers = fixture()
        ledgers[0]['records'][0]['audited'] = 1
        self.assertFalse(readiness_report(manifest, ledgers)['dimensions']['cold']['evidence'][0]['batches_observed'])
        manifest, ledgers = fixture()
        manifest['scenarios'][0]['plan']['parameters']['native_stage_timings'] = True
        ledgers[0]['plan_sha256'] = hashlib.sha256(canonical_json(manifest['scenarios'][0]['plan'])).hexdigest()
        self.assertFalse(readiness_report(manifest, ledgers)['dimensions']['cold']['evidence'][0]['batches_observed'])

    def test_closed_and_unplanned_or_invalid(self):
        manifest, ledgers = fixture()
        plan = manifest['scenarios'][0]['plan']
        plan['parameters'].update(temperature='warm', arrival_rate=None)
        ledgers[0]['plan_sha256'] = hashlib.sha256(canonical_json(plan)).hexdigest()
        report = readiness_report(manifest, ledgers)
        self.assertEqual(report['dimensions']['closed']['status'], 'present')
        self.assertEqual(report['dimensions']['ramp']['status'], 'missing')
        manifest['scenarios'][0]['workload_classes'] = ['nonsense']
        with self.assertRaises(ValueError):
            readiness_report(manifest, ledgers)
        manifest['scenarios'][0]['workload_classes'] = []
        ledgers[0]['records'][0]['case'] = 'extra'
        with self.assertRaises(ValueError):
            readiness_report(manifest, ledgers)


if __name__ == '__main__':
    unittest.main()
