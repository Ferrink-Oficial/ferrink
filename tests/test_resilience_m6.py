"""Unit and negative tests for M6 release engineering and resilience controls."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from pdfbench.release import generate_manifest, generate_sbom, verify_manifest


class ResilienceReleaseTests(unittest.TestCase):
    def test_sbom_contains_locked_rust_and_python_dependencies(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "sbom.cdx.json"
            sbom = generate_sbom(output_path=out)
            self.assertEqual(sbom["bomFormat"], "CycloneDX")
            self.assertEqual(sbom["specVersion"], "1.5")
            names = {c["name"] for c in sbom["components"]}
            self.assertIn("render-core", names)
            self.assertIn("pdf-worker", names)
            self.assertIn("pypdf", names)

    def test_manifest_verification_fails_closed_on_tampering(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            fake_bin = tmp / "pdf-worker"
            fake_bin.write_bytes(b"binary-v1")
            sbom = tmp / "sbom.cdx.json"
            generate_sbom(output_path=sbom)
            manifest = tmp / "manifest.json"
            generate_manifest(binary_path=fake_bin, sbom_path=sbom, output_path=manifest)

            res = verify_manifest(manifest_path=manifest, binary_path=fake_bin, sbom_path=sbom)
            self.assertTrue(res["verified"])

            # Mutate binary -> must fail closed
            fake_bin.write_bytes(b"binary-tampered")
            with self.assertRaises(ValueError):
                verify_manifest(manifest_path=manifest, binary_path=fake_bin, sbom_path=sbom)

            # Mutate rollback target -> must fail closed
            fake_bin.write_bytes(b"binary-v1")
            data = json.loads(manifest.read_text(encoding="utf-8"))
            data["rollback_target"]["sha256"] = "short"
            manifest.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaises(ValueError):
                verify_manifest(manifest_path=manifest, binary_path=fake_bin, sbom_path=sbom)


if __name__ == "__main__":
    unittest.main()
