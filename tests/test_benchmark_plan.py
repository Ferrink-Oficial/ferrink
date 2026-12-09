import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from pdfbench.plan import batch_order, make_plan, verify_plan


class PlanTests(unittest.TestCase):
    def test_freeze_order_and_reject_changes(self):
        batches = list(batch_order(["a", "b"], ["candidate", "chromium"], [1, 2], 3, 31))
        self.assertEqual(len(set(batches)), 24)
        plan = make_plan({"seed": 31}, {"a": ["a.html"]}, batches, {"worker": "original"})
        with TemporaryDirectory() as temporary:
            path = Path(temporary) / "plan.json"
            path.write_text(json.dumps(plan), encoding="utf-8")
            self.assertEqual(len(verify_plan(path, plan)), 64)
            with self.assertRaisesRegex(ValueError, "fingerprints"):
                verify_plan(path, {**plan, "fingerprints": {"worker": "different"}})
            with self.assertRaisesRegex(ValueError, "batches"):
                verify_plan(path, {**plan, "batches": plan["batches"][::-1]})
