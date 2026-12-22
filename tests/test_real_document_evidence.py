"""Unit tests for the real-document corpus catalog, static invoice profile, thresholds, and validator checks."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from tests import real_document_validation

ROOT = Path(__file__).resolve().parents[1]
INVOICE_PROFILE_PATH = ROOT / "tests/invoice_profile.json"
REQUIRED_STAGES = {"parse", "normalize", "styles", "layout", "fragment", "draw", "pdf"}


def validate_invoice_profile(profile: dict, catalog: dict, root: Path = ROOT) -> None:
    """Validate schema, pinned font manifest, stage contracts, M8 deps, and linked templates."""
    for key in (
        "version",
        "profile_id",
        "license",
        "origin",
        "font_manifest_path",
        "font_manifest_sha256",
        "subset",
        "pipeline_contracts",
        "limitations",
        "m8_dependencies",
        "corpus_templates",
    ):
        if key not in profile or not profile[key]:
            raise ValueError(f"invoice_profile missing required key: {key}")

    manifest_path = root / profile["font_manifest_path"]
    manifest_sha = hashlib.sha256(manifest_path.read_bytes()).hexdigest()
    if manifest_sha != profile["font_manifest_sha256"]:
        raise ValueError(
            f"invoice_profile font manifest hash mismatch: {manifest_sha} != {profile['font_manifest_sha256']}"
        )

    stages = set(profile["pipeline_contracts"].keys())
    if stages != REQUIRED_STAGES:
        raise ValueError(f"invoice_profile pipeline_contracts mismatch: {stages} != {REQUIRED_STAGES}")
    for stage, contract in profile["pipeline_contracts"].items():
        for field in ("module", "input", "output", "invariants"):
            if not contract.get(field):
                raise ValueError(f"invoice_profile stage {stage} missing {field}")
        if not (root / contract["module"]).is_file():
            raise ValueError(f"invoice_profile stage {stage} module does not exist: {contract['module']}")

    m8_issues = {dep.get("issue") for dep in profile["m8_dependencies"]}
    if not {"#35", "#36"}.issubset(m8_issues):
        raise ValueError(f"invoice_profile m8_dependencies must reference #35 and #36, got {m8_issues}")

    catalog_names = {t["name"] for t in catalog["templates"]}
    for name in profile["corpus_templates"]:
        if name not in catalog_names:
            raise ValueError(f"invoice_profile template {name!r} missing from catalog.json")


class RealDocumentEvidenceTest(unittest.TestCase):
    def test_catalog_paths_and_hashes_match_thresholds(self) -> None:
        thresholds = json.loads((ROOT / "tests/real_document_thresholds.json").read_text(encoding="utf-8"))
        catalog = real_document_validation.verify_catalog_integrity(ROOT / thresholds["catalog_path"], thresholds)
        self.assertGreaterEqual(len(catalog["templates"]), 6)
        self.assertGreaterEqual(len(catalog["assets"]), 4)
        for asset in catalog["assets"]:
            self.assertEqual(asset.get("license"), "Apache-2.0")
            self.assertTrue(asset.get("origin"))
        for t in catalog["templates"]:
            self.assertIn(t["name"], thresholds["real_templates"])
            self.assertGreaterEqual(len(t["required_text"]), 4)
            self.assertEqual(t.get("license"), "Apache-2.0")
            self.assertTrue(t.get("origin"))

    def test_invoice_profile_matrix_and_negative_checks(self) -> None:
        thresholds = json.loads((ROOT / "tests/real_document_thresholds.json").read_text(encoding="utf-8"))
        catalog = json.loads((ROOT / thresholds["catalog_path"]).read_text(encoding="utf-8"))
        profile = json.loads(INVOICE_PROFILE_PATH.read_text(encoding="utf-8"))
        validate_invoice_profile(profile, catalog)

        # Negative: missing pipeline stage must fail closed.
        missing_stage = copy.deepcopy(profile)
        del missing_stage["pipeline_contracts"]["fragment"]
        with self.assertRaisesRegex(ValueError, "pipeline_contracts mismatch"):
            validate_invoice_profile(missing_stage, catalog)

        # Negative: missing required field must fail closed.
        missing_field = copy.deepcopy(profile)
        del missing_field["m8_dependencies"]
        with self.assertRaisesRegex(ValueError, "missing required key: m8_dependencies"):
            validate_invoice_profile(missing_field, catalog)

        # Negative: font_manifest_sha256 mismatch must fail closed.
        bad_font = copy.deepcopy(profile)
        bad_font["font_manifest_sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "font manifest hash mismatch"):
            validate_invoice_profile(bad_font, catalog)

        # Negative: nonexistent stage module must fail closed.
        bad_mod = copy.deepcopy(profile)
        bad_mod["pipeline_contracts"]["parse"]["module"] = "crates/core/engine/src/missing.rs"
        with self.assertRaisesRegex(ValueError, "module does not exist"):
            validate_invoice_profile(bad_mod, catalog)

        # Negative: missing #36 in m8_dependencies must fail closed.
        bad_deps = copy.deepcopy(profile)
        bad_deps["m8_dependencies"] = [d for d in bad_deps["m8_dependencies"] if d["issue"] != "#36"]
        with self.assertRaisesRegex(ValueError, "must reference #35 and #36"):
            validate_invoice_profile(bad_deps, catalog)

        # Negative: template absent from catalog must fail closed.
        bad_tpl = copy.deepcopy(profile)
        bad_tpl["corpus_templates"] = ["nonexistent-invoice"]
        with self.assertRaisesRegex(ValueError, "missing from catalog.json"):
            validate_invoice_profile(bad_tpl, catalog)

        # Negative: tampered template hash and stale outer catalog_sha256 must fail closed.
        import shutil
        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp) / "real"
            shutil.copytree(ROOT / "tests/corpus/real", td)
            stale_thresholds = copy.deepcopy(thresholds)
            stale_thresholds["catalog_sha256"] = "0" * 64
            with self.assertRaisesRegex(AssertionError, "catalog hash mismatch"):
                real_document_validation.verify_catalog_integrity(
                    td / "catalog.json", stale_thresholds
                )

            cat_copy = copy.deepcopy(catalog)
            cat_copy["templates"][0]["sha256"] = "0" * 64
            (td / "catalog.json").write_text(json.dumps(cat_copy), encoding="utf-8")
            tampered_thresholds = copy.deepcopy(thresholds)
            tampered_thresholds["catalog_sha256"] = hashlib.sha256(
                (td / "catalog.json").read_bytes()
            ).hexdigest()
            with self.assertRaisesRegex(AssertionError, "hash mismatch"):
                real_document_validation.verify_catalog_integrity(
                    td / "catalog.json", tampered_thresholds
                )

    def test_invoice_profile_evidence_matches_pinned_hashes_and_thresholds(self) -> None:
        thresholds = json.loads((ROOT / "tests/real_document_thresholds.json").read_text(encoding="utf-8"))
        evidence = json.loads(
            (ROOT / "tests/evidence/m4-invoice-profile-evidence.json").read_text(encoding="utf-8")
        )
        self.assertEqual(evidence["issue"], "#34")
        self.assertFalse(evidence["closes_full_m4_gate"])
        self.assertTrue(evidence["iso32000_suite_passed"])
        self.assertEqual(evidence["font_manifest_sha256"], thresholds["font_manifest_sha256"])
        self.assertEqual(evidence["catalog_sha256"], thresholds["catalog_sha256"])
        self.assertEqual(
            evidence["invoice_profile_sha256"],
            hashlib.sha256(INVOICE_PROFILE_PATH.read_bytes()).hexdigest(),
        )
        for name, metrics in evidence["real_document_validation"]["invoice_templates"].items():
            limit = thresholds["real_templates"][name]
            self.assertEqual(metrics["pages"], limit["pages"])
            self.assertGreaterEqual(metrics["matched_word_ratio"], limit["min_matched_word_ratio"])
            self.assertLessEqual(metrics["max_page_visual_diff"], limit["max_page_visual_diff"])

    def test_m4_evals_evidence_and_no_stale_bidi_claims(self) -> None:
        thresholds = json.loads((ROOT / "tests/real_document_thresholds.json").read_text(encoding="utf-8"))
        evidence_path = ROOT / "tests/evidence/m4-evals-and-benchmarks.json"
        evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
        self.assertEqual(evidence["milestone"], "M4")
        self.assertEqual(evidence["pinned_hashes"]["font_manifest_sha256"], thresholds["font_manifest_sha256"])
        self.assertEqual(evidence["pinned_hashes"]["catalog_sha256"], thresholds["catalog_sha256"])
        self.assertEqual(
            evidence["pinned_hashes"]["invoice_profile_sha256"],
            hashlib.sha256(INVOICE_PROFILE_PATH.read_bytes()).hexdigest(),
        )
        self.assertEqual(
            evidence["pinned_hashes"]["real_document_thresholds_sha256"],
            hashlib.sha256((ROOT / "tests/real_document_thresholds.json").read_bytes()).hexdigest(),
        )
        self.assertTrue(evidence["evals"]["real_document_validation"]["passed"])
        self.assertTrue(evidence["evals"]["iso32000_validation"]["passed"])
        self.assertTrue(evidence["evals"]["invoice_fidelity"]["passed"])
        self.assertGreater(len(evidence["evals"]["invoice_fidelity"]["negative_checks_caught"]), 0)
        self.assertTrue(evidence["evals"]["table_validation"]["passed"])
        self.assertTrue(evidence["evals"]["table_fidelity"]["passed"])
        self.assertTrue(evidence["evals"]["wpt_print_reftests"]["source"])
        self.assertTrue(evidence["evals"]["wpt_print_reftests"]["revision"])
        self.assertGreater(len(evidence["native_benchmarks"]["bench_run_summary"]), 0)
        self.assertFalse(evidence["native_benchmarks"]["closes_m5_dedicated_gate"])

        active_docs = [
            "README.md",
            "docs/pt-BR/README.md",
            "docs/es/README.md",
            "docs/en/roadmap.md",
            "docs/roadmap.md",
            "docs/es/roadmap.md",
            "docs/en/architecture.md",
            "docs/architecture.md",
            "docs/es/architecture.md",
            "docs/en/roadmap/documents-performance-production-pdf.md",
            "docs/roadmap/documents-performance-production-pdf.md",
            "docs/es/roadmap/documents-performance-production-pdf.md",
            "crates/core/engine/src/diagnostics.rs",
        ]
        for rel in active_docs:
            text = (ROOT / rel).read_text(encoding="utf-8")
            self.assertNotIn("bidi-rtl-unsupported", text, f"stale bidi-rtl-unsupported in {rel}")
            self.assertNotIn("direction:ltr", text, f"stale direction:ltr in {rel}")
            self.assertNotIn("textos RTL/bidi em modo estrito", text, f"stale RTL claim in {rel}")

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
