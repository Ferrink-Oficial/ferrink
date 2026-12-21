"""Unit tests for the real-document corpus catalog, thresholds, and validator checks."""
import hashlib
import json
from pathlib import Path
import unittest

from tests import real_document_validation

ROOT = Path(__file__).resolve().parents[1]


class RealDocumentEvidenceTest(unittest.TestCase):
    def test_catalog_paths_and_hashes_match_thresholds(self) -> None:
        thresholds = json.loads((ROOT / "tests/real_document_thresholds.json").read_text(encoding="utf-8"))
        catalog = real_document_validation.verify_catalog_integrity(ROOT / thresholds["catalog_path"], thresholds)
        self.assertGreaterEqual(len(catalog["templates"]), 4)
        self.assertGreaterEqual(len(catalog["assets"]), 4)
        for t in catalog["templates"]:
            self.assertIn(t["name"], thresholds["real_templates"])
            self.assertGreaterEqual(len(t["required_text"]), 4)

    def test_thresholds_pin_font_manifest_and_all_corpus_fixtures(self) -> None:
        thresholds = json.loads((ROOT / "tests/real_document_thresholds.json").read_text(encoding="utf-8"))
        manifest_sha = hashlib.sha256((ROOT / thresholds["font_manifest_path"]).read_bytes()).hexdigest()
        self.assertEqual(manifest_sha, thresholds["font_manifest_sha256"])
        expected_fixtures = {
            "images",
            "svg",
            "contract",
            "page-breaks",
            "table-spans",
            "columns",
            "labels",
            "typography_ltr",
            "typography",
        }
        self.assertEqual(set(thresholds["corpus_fixtures"].keys()), expected_fixtures)


if __name__ == "__main__":
    unittest.main()
