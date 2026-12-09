import hashlib
import unittest

from pdfbench.ledger import build_ledger
from pdfbench.plan import canonical_json


class LedgerTests(unittest.TestCase):
    def setUp(self):
        self.batches = [dict(case="invoice", engine=engine, workers=1, repeat=repeat)
                        for engine in ("candidate", "reference") for repeat in (1, 2)]
        self.plan = {"batches": self.batches}
        self.hash = hashlib.sha256(canonical_json(self.plan)).hexdigest()
        self.jobs = [{"audit_status": "valid"}, {"audit_status": "invalid"},
                     {"attempt": 0, "audit_status": "not_attempted"}]
        self.results = {"plan": self.plan, "plan_sha256": self.hash, "results": [
            {**self.batches[0], "jobs": self.jobs, "attempts": 2,
             "audit": {"attempts": 2, "audited": 2, "valid": 1},
             "elapsed_s": 2, "p95_ms": 30, "timed_out": True, "dispatch_missed": 1},
            {**self.batches[1], "batch_error": "worker crashed"}]}
        self.costs = [{**self.batches[0], "costs": dict.fromkeys(
            ("startup", "idle", "queue", "processing", "storage", "other"), 1)}]
        self.coverage = {"invoice": {"candidate": True, "reference": True}}

    def test_all_batches_and_explicit_costs(self):
        ledger = build_ledger(self.results, self.costs, self.coverage)
        self.assertEqual(ledger["plan_sha256"], self.hash)
        self.assertEqual(len(ledger["records"]), 4)
        first, failed, missing, _ = ledger["records"]
        self.assertEqual((first["attempts"], first["audited"], first["valid"]), (2, 2, 1))
        self.assertTrue(first["timed_out"])
        self.assertEqual(first["dispatch_missed"], 1)
        self.assertEqual(failed["batch_error"], "worker crashed")
        self.assertNotIn("costs", failed)
        self.assertIn("missing", missing["batch_error"])
        self.assertNotIn("costs", missing)

    def test_rejects_unplanned_duplicate_and_bad_hash(self):
        with self.assertRaisesRegex(ValueError, "Duplicate result"):
            build_ledger({**self.results, "results": self.results["results"] * 2}, self.costs, self.coverage)
        with self.assertRaisesRegex(ValueError, "Unplanned cost"):
            build_ledger(self.results, [{**self.costs[0], "repeat": 3}], self.coverage)
        with self.assertRaisesRegex(ValueError, "hash"):
            build_ledger({**self.results, "plan_sha256": "bad"}, self.costs, self.coverage)

    def test_rejects_inconsistent_audit_and_partial_cost(self):
        bad = {**self.results["results"][0], "attempts": 3}
        with self.assertRaisesRegex(ValueError, "Attempt count"):
            build_ledger({**self.results, "results": [bad]}, self.costs, self.coverage)
        with self.assertRaisesRegex(ValueError, "Cost components"):
            build_ledger(self.results, [{**self.batches[0], "costs": {}}], self.coverage)


if __name__ == "__main__":
    unittest.main()
