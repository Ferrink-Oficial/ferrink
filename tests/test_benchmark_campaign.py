import copy
import hashlib
import unittest

from pdfbench.campaign import campaign_report
from pdfbench.comparison import percentile_interval
from pdfbench.plan import canonical_json


def fixture():
    batches = [dict(case=case, workers=1, repeat=repeat, engine=engine)
               for case in ('a', 'b') for repeat in (1, 2)
               for engine in ('candidate', 'reference')]
    plan = {'parameters': {'native_stage_timings': False}, 'batches': batches}
    manifest = {'candidate': 'candidate', 'reference': 'reference', 'seed': 4,
                'resamples': 100, 'confidence': .95,
                'scenarios': [dict(id=case, **{'class': case}, case=case, workers=1,
                                   weight=weight, plan=plan)
                              for case, weight in (('a', 1), ('b', 3))]}
    records = []
    for batch in batches:
        cost = (2 if batch['case'] == 'a' else 6) if batch['engine'] == 'candidate' else 10
        records.append({**batch, 'attempts': 10, 'audited': 10, 'valid': 10,
                        'p95_ms': 50 if batch['engine'] == 'candidate' else 100,
                        'costs': {k: cost if k == 'processing' else 0 for k in
                                  ('startup', 'idle', 'queue', 'processing', 'storage', 'other')}})
    ledger = {'plan_sha256': hashlib.sha256(canonical_json(plan)).hexdigest(),
              'records': records, 'coverage': {case: {'candidate': True, 'reference': True}
                                               for case in ('a', 'b')}}
    return manifest, [ledger]


class CampaignTests(unittest.TestCase):
    def test_weighted_and_class_results_are_deterministic(self):
        manifest, ledgers = fixture()
        report = campaign_report(manifest, ledgers)
        self.assertEqual(report, campaign_report(manifest, ledgers))
        self.assertAlmostEqual(report['aggregate']['cost_ratio'], .5)
        self.assertAlmostEqual(report['classes']['a']['cost_ratio'], .2)
        self.assertEqual(report['aggregate']['p95_ratio_interval'], [.5, .5])
        self.assertTrue(report['aggregate']['thresholds_met'])

    def test_missing_scenario_and_coverage_never_reweight(self):
        manifest, ledgers = fixture()
        self.assertEqual(campaign_report(manifest, [])['aggregate']['status'], 'inconclusive')
        ledgers[0]['coverage']['b']['candidate'] = None
        self.assertEqual(campaign_report(manifest, ledgers)['aggregate']['status'], 'inconclusive')
        manifest['scenarios'].pop()
        with self.assertRaisesRegex(ValueError, 'omits'):
            campaign_report(manifest, ledgers)

    def test_manual_flags_cannot_replace_frozen_fidelity_reports(self):
        manifest, ledgers = fixture()
        plan = manifest['scenarios'][0]['plan']
        plan["cases"] = {"a": ["a.html"], "b": ["b.html"]}
        plan["fidelity_expectations"] = [{
            "id": "fidelity", "reference": "reference", "fixtures": {"a": "a.html", "b": "b.html"},
            "engines": ["candidate", "reference"], "min_word_coverage": 1,
            "options": {"strict": True, "dpi": 72, "pixel_delta": 0,
                        "max_displacement_pt": 0, "max_pixel_fraction": 0},
        }]
        ledgers[0]["plan_sha256"] = hashlib.sha256(canonical_json(plan)).hexdigest()
        self.assertEqual(campaign_report(manifest, ledgers)["aggregate"]["status"], "inconclusive")

    def test_instrumentation_is_diagnostic(self):
        manifest, ledgers = fixture()
        manifest['scenarios'][0]['plan']['parameters']['native_stage_timings'] = True
        ledgers[0]['plan_sha256'] = hashlib.sha256(canonical_json(manifest['scenarios'][0]['plan'])).hexdigest()
        result = campaign_report(manifest, ledgers)
        self.assertEqual(result['aggregate']['status'], 'inconclusive')
        self.assertIn('diagnostic', result['scenarios'][0]['reasons'][0])

    def test_failures_and_bad_inputs(self):
        manifest, ledgers = fixture()
        ledgers[0]['records'][0]['valid'] = 0
        self.assertEqual(campaign_report(manifest, ledgers)['aggregate']['status'], 'inconclusive')
        manifest, ledgers = fixture()
        ledgers[0]['records'][0]['audited'] = 9
        self.assertEqual(campaign_report(manifest, ledgers)['aggregate']['status'], 'inconclusive')
        manifest, ledgers = fixture()
        ledgers[0]['records'].append(copy.deepcopy(ledgers[0]['records'][0]))
        self.assertEqual(campaign_report(manifest, ledgers)['aggregate']['status'], 'inconclusive')
        manifest, ledgers = fixture()
        ledgers[0]['records'][0]['case'] = 'extra'
        with self.assertRaisesRegex(ValueError, 'unplanned'):
            campaign_report(manifest, ledgers)
        manifest, ledgers = fixture()
        with self.assertRaisesRegex(ValueError, 'duplicate ledger'):
            campaign_report(manifest, ledgers * 2)
        manifest['scenarios'][0]['weight'] = 0
        with self.assertRaises(ValueError):
            campaign_report(manifest, ledgers)

    def test_malformed_batch_keys_and_counts_are_rejected(self):
        for field, value in (("workers", True), ("repeat", 1.0), ("case", [])):
            manifest, ledgers = fixture()
            ledgers[0]["records"][0][field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "Invalid batch key"):
                campaign_report(manifest, ledgers)
        for valid in (True, -1, 11, float("nan"), "10"):
            manifest, ledgers = fixture()
            ledgers[0]["records"][0]["valid"] = valid
            with self.subTest(valid=valid):
                self.assertEqual(campaign_report(manifest, ledgers)["aggregate"]["status"], "inconclusive")

    def test_percentile_rank_at_integer_boundary(self):
        self.assertEqual(percentile_interval(range(1000), .95), [24, 974])

    def test_failed_attempts_cannot_pass_gate(self):
        manifest, ledgers = fixture()
        ledgers[0]['records'][0]['valid'] = 9
        result = campaign_report(manifest, ledgers)['aggregate']
        self.assertEqual(result['status'], 'compared')
        self.assertFalse(result['thresholds_met'])


if __name__ == '__main__':
    unittest.main()
