import copy
import unittest

from pdfbench.coverage import derive_coverage


class CoverageTests(unittest.TestCase):
    def setUp(self):
        options = {"strict": True, "dpi": 72, "pixel_delta": 24,
                   "max_displacement_pt": 1, "max_pixel_fraction": .02, "min_word_coverage": 1}
        self.expectation = {"id": "ref-a", "reference": "ref", "fixtures": {"a": "a.html"},
                            "engines": ["candidate", "ref"], "options": options, "min_word_coverage": 1}
        self.pins = {"corpus_files_sha256": {"a.html": "abc", "b.html": "def"},
                     "engines": {"candidate": {"sha256": "c"}, "ref": {"sha256": "r"}}}
        self.plan = {"fidelity_expectations": [self.expectation], "fingerprints": self.pins,
                     "cases": {"a": ["a.html"], "mixed": ["a.html", "b.html"]},
                     "batches": [{"case": case, "engine": engine}
                                 for case in ("a", "mixed") for engine in ("candidate", "ref")]}
        differential = {"same_page_count": True, "same_page_size_within_1pt": True,
                        "same_text_by_page": True, "matched_word_positions_ratio": 1,
                        "word_position_displacement_p95_pt": .5, "visual_changed_fraction_max": .01}
        self.report = {"reference": "ref", "fixtures": {"a": "a.html"}, "fingerprints": self.pins,
                       "options": options, "results": [
                           {"fixture": "a", "engine": "ref", "pages": 1, "bytes": 10, "errors": [], "differential": None},
                           {"fixture": "a", "engine": "candidate", "pages": 1, "bytes": 10, "errors": [], "differential": differential}]}

    def test_complete_report_and_missing_mixed_fixture(self):
        coverage = derive_coverage(self.plan, {"ref-a": self.report})
        self.assertEqual(coverage["a"], {"candidate": True, "ref": True})
        self.assertEqual(coverage["mixed"], {"candidate": None, "ref": None})

    def test_missing_mismatched_or_incomplete_is_unknown(self):
        self.assertIsNone(derive_coverage(self.plan, {})["a"]["candidate"])
        report = copy.deepcopy(self.report)
        report["fingerprints"]["corpus_files_sha256"]["a.html"] = "changed"
        self.assertIsNone(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])
        report = copy.deepcopy(self.report)
        report["results"][1]["differential"]["visual_changed_fraction_max"] = float("nan")
        self.assertIsNone(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])
        report = copy.deepcopy(self.report)
        report["options"]["min_word_coverage"] = .9
        self.assertIsNone(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])
        report = copy.deepcopy(self.report)
        report["results"][0]["engine"] = []
        self.assertIsNone(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])
        report = copy.deepcopy(self.report)
        report["results"].append(report["results"][1])
        self.assertIsNone(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])

    def test_reference_pair_and_option_types_must_match(self):
        reports = {"ref-a": self.report}
        self.assertTrue(derive_coverage(self.plan, reports, comparison=("candidate", "ref"))["a"]["candidate"])
        self.assertIsNone(derive_coverage(self.plan, reports, comparison=("candidate", "other"))["a"]["candidate"])
        report = copy.deepcopy(self.report)
        report["options"]["strict"] = 1
        self.assertIsNone(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])
        plan = copy.deepcopy(self.plan)
        plan["fidelity_expectations"][0]["engines"] = ["ref"]
        with self.assertRaisesRegex(ValueError, "engines"):
            derive_coverage(plan, {})

    def test_explicit_failure_and_threshold_boundary(self):
        report = copy.deepcopy(self.report)
        report["results"][1]["differential"]["visual_changed_fraction_max"] = .02
        self.assertTrue(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])
        report["results"][1]["differential"]["visual_changed_fraction_max"] = .021
        self.assertFalse(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])
        report["results"][0]["errors"] = ["render failed"]
        self.assertFalse(derive_coverage(self.plan, {"ref-a": report})["a"]["ref"])
        self.assertFalse(derive_coverage(self.plan, {"ref-a": report})["a"]["candidate"])

    def test_rejects_undeclared_reports_and_invalid_contract(self):
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            derive_coverage(self.plan, {"other": self.report})
        plan = copy.deepcopy(self.plan)
        plan["fidelity_expectations"][0]["options"]["dpi"] = 0
        with self.assertRaisesRegex(ValueError, "strict raster"):
            derive_coverage(plan, {})


if __name__ == "__main__":
    unittest.main()
