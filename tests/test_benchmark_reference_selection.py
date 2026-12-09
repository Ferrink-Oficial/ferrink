import copy
import hashlib
import unittest

from pdfbench.plan import canonical_json
from pdfbench.reference_selection import select_reference


def fixture():
    batches = [dict(case=case, workers=1, repeat=repeat, engine=engine)
               for case in ('a', 'b') for repeat in (1, 2)
               for engine in ('candidate', 'r1', 'r2')]
    plan = {'parameters': {'native_stage_timings': False}, 'batches': batches}
    manifest = {'candidate': 'candidate', 'references': ['r1', 'r2'], 'seed': 3,
                'resamples': 50, 'confidence': .95,
                'scenarios': [dict(id=case, **{'class': 'all'}, weight=weight,
                                   case=case, workers=1, plan=plan)
                              for case, weight in (('a', 1), ('b', 3))]}
    records = []
    for row in batches:
        # r1 is cheaper in a, but r2 is cheapest for the weighted population.
        price = {'candidate': 1, 'r1': 2 if row['case'] == 'a' else 12,
                 'r2': 6}[row['engine']]
        records.append({**row, 'attempts': 10, 'audited': 10, 'valid': 10,
                        'p95_ms': 100,
                        'costs': {key: price if key == 'processing' else 0 for key in
                                  ('startup', 'idle', 'queue', 'processing', 'storage', 'other')}})
    return manifest, [{'plan_sha256': hashlib.sha256(canonical_json(plan)).hexdigest(),
                       'coverage': {case: {engine: True for engine in ('candidate', 'r1', 'r2')}
                                    for case in ('a', 'b')}, 'records': records}]


class ReferenceSelectionTests(unittest.TestCase):
    def test_weighted_selection_records_both_reports(self):
        manifest, ledgers = fixture()
        result = select_reference(manifest, ledgers)
        self.assertEqual(result['selected_references'], ['r2'])
        self.assertAlmostEqual(result['reference_cost_per_thousand']['r1'], 950)
        self.assertAlmostEqual(result['reference_cost_per_thousand']['r2'], 600)
        self.assertEqual(set(result['comparisons']), {'r1', 'r2'})
        self.assertEqual(result['population'], ['a', 'b'])

    def test_unknown_blocks_selection_known_incompatibility_excludes(self):
        manifest, ledgers = fixture()
        ledgers[0]['coverage']['a']['r1'] = None
        self.assertEqual(select_reference(manifest, ledgers)['status'], 'inconclusive')
        ledgers[0]['coverage']['a']['r1'] = False
        result = select_reference(manifest, ledgers)
        self.assertEqual(result['reference_status']['r1'], 'incompatible')
        self.assertEqual(result['selected_references'], ['r2'])
        ledgers[0]['coverage']['b']['candidate'] = None
        self.assertEqual(select_reference(manifest, ledgers)['status'], 'inconclusive')

    def test_missing_data_and_diagnostic_are_inconclusive(self):
        manifest, ledgers = fixture()
        ledgers[0]['records'].pop()
        self.assertEqual(select_reference(manifest, ledgers)['status'], 'inconclusive')
        manifest, ledgers = fixture()
        manifest['scenarios'][0]['plan']['parameters']['native_stage_timings'] = True
        ledgers[0]['plan_sha256'] = hashlib.sha256(canonical_json(manifest['scenarios'][0]['plan'])).hexdigest()
        self.assertEqual(select_reference(manifest, ledgers)['status'], 'inconclusive')

    def test_ties_and_invalid_references(self):
        manifest, ledgers = fixture()
        for row in ledgers[0]['records']:
            if row['engine'] == 'r1':
                row['costs']['processing'] = 6
        self.assertEqual(select_reference(manifest, ledgers)['selected_references'], ['r1', 'r2'])
        manifest['references'] = ['r1', 'r1']
        with self.assertRaises(ValueError):
            select_reference(manifest, ledgers)


if __name__ == '__main__':
    unittest.main()
