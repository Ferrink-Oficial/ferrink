import unittest

from pdfbench.comparison import COST_COMPONENTS, comparison_report, paired_comparison, run_cost


def run(cost, valid=10, attempts=10, p95=100):
    return {"costs": {key: cost if key == "processing" else 0 for key in COST_COMPONENTS},
            "attempts": attempts, "audited": attempts, "valid": valid, "p95_ms": p95}


class ComparisonTests(unittest.TestCase):
    def test_cost_includes_failed_attempts(self):
        sample = run(12, valid=8, attempts=10)
        sample["costs"]["startup"] = 2
        sample["costs"]["idle"] = 1
        sample["costs"]["queue"] = 1
        sample["costs"]["storage"] = 2
        sample["costs"]["other"] = 2
        self.assertEqual(run_cost(sample), (20, 2500))
        sample["valid"] = 0
        self.assertEqual(run_cost(sample), (20, None))

    def test_constant_pairs_and_threshold_boundaries(self):
        pairs = [{"candidate": run(8), "reference": run(10)} for _ in range(3)]
        result = paired_comparison(pairs, seed=42, resamples=100, confidence=.95)
        self.assertEqual(result["cost_ratio_interval"], [.8, .8])
        self.assertEqual(result["p95_ratio_interval"], [1, 1])
        self.assertTrue(result["thresholds_met"])
        pairs[0]["candidate"]["p95_ms"] = 101
        self.assertFalse(paired_comparison(pairs, seed=42, resamples=100, confidence=.95)["thresholds_met"])

    def test_paired_bootstrap_is_seeded_and_keeps_pairs(self):
        pairs = [{"candidate": run(x * .5, p95=x), "reference": run(x, p95=x)}
                 for x in (10, 20, 30, 40)]
        result = paired_comparison(pairs, seed=2, resamples=200, confidence=.9)
        self.assertEqual(result, paired_comparison(pairs, seed=2, resamples=200, confidence=.9))
        self.assertEqual(result["cost_ratio_interval"], [.5, .5])
        self.assertEqual(result["p95_ratio_interval"], [1, 1])

    def test_zero_valid_and_invalid_counts_are_not_dropped(self):
        pairs = [{"candidate": run(1), "reference": run(1)} for _ in range(2)]
        pairs[0]["candidate"]["valid"] = 0
        self.assertFalse(paired_comparison(pairs, seed=1, resamples=10, confidence=.95)["conclusive"])
        pairs[0]["candidate"]["valid"] = 11
        with self.assertRaises(ValueError):
            paired_comparison(pairs, seed=1, resamples=10, confidence=.95)

    def test_zero_valid_with_missing_latency_is_inconclusive(self):
        pairs = [{"candidate": run(1), "reference": run(1)} for _ in range(2)]
        pairs[0]["candidate"].update(valid=0, p95_ms=None)
        self.assertFalse(paired_comparison(pairs, seed=1, resamples=10, confidence=.95)["conclusive"])

    def test_report_retains_missing_duplicate_failure_and_coverage(self):
        rows = []
        for case in ("covered", "excluded", "unknown"):
            for repeat in (1, 2):
                for engine in ("candidate", "ref1", "ref2"):
                    rows.append(dict(run(1), case=case, workers=1, repeat=repeat, engine=engine))
        coverage = {case: {engine: True for engine in ("candidate", "ref1", "ref2")}
                    for case in ("covered", "excluded")}
        coverage["excluded"]["ref1"] = False
        rows = [r for r in rows if not (r["case"] == "covered" and r["engine"] == "ref1" and r["repeat"] == 1)]
        duplicate = next(r for r in rows if r["case"] == "covered" and r["engine"] == "ref1" and r["repeat"] == 2)
        rows.append(duplicate.copy())
        failed = next(r for r in rows if r["case"] == "covered" and r["engine"] == "ref2" and r["repeat"] == 2)
        failed["batch_error"] = "timeout"
        report = comparison_report(rows, candidate="candidate", references=["ref1", "ref2"],
                                   coverage=coverage, seed=3, resamples=50, confidence=.95)
        by_key = {(r["case"], r["reference"]): r for r in report["comparisons"]}
        self.assertEqual(by_key["covered", "ref1"]["status"], "inconclusive")
        self.assertEqual(len(by_key["covered", "ref1"]["reasons"]), 2)
        self.assertIn("batch failed", by_key["covered", "ref2"]["reasons"][0])
        self.assertEqual(by_key["excluded", "ref1"]["status"], "excluded")
        self.assertEqual(by_key["excluded", "ref2"]["status"], "compared")
        self.assertEqual(by_key["unknown", "ref1"]["status"], "inconclusive")

    def test_failed_attempts_cannot_satisfy_latency_threshold(self):
        pairs = [{"candidate": run(1, valid=9), "reference": run(10)} for _ in range(3)]
        result = paired_comparison(pairs, seed=31, resamples=100, confidence=.95)
        self.assertTrue(result["conclusive"])
        self.assertFalse(result["latency_gate_eligible"])
        self.assertFalse(result["thresholds_met"])
        pairs[0]["candidate"]["audited"] = 9
        self.assertFalse(paired_comparison(pairs, seed=31, resamples=100, confidence=.95)["conclusive"])

    def test_missed_dispatch_cannot_satisfy_latency_threshold(self):
        pairs = [{"candidate": run(1), "reference": run(10)} for _ in range(3)]
        pairs[0]["candidate"]["dispatch_missed"] = 1
        result = paired_comparison(pairs, seed=31, resamples=100, confidence=.95)
        self.assertFalse(result["latency_gate_eligible"])
        self.assertFalse(result["thresholds_met"])

    def test_rejects_incomplete_cost_and_nonfinite_values(self):
        sample = run(1)
        del sample["costs"]["idle"]
        with self.assertRaises(ValueError):
            run_cost(sample)
        sample = run(float("nan"))
        with self.assertRaises(ValueError):
            run_cost(sample)
        with self.assertRaises(ValueError):
            paired_comparison([], seed=1, resamples=10, confidence=.95)


if __name__ == "__main__":
    unittest.main()
