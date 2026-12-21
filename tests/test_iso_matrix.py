"""Keep the three structural matrices synchronized with native diagnostics."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class MatrixTests(unittest.TestCase):
    def test_matrices(self):
        source = (ROOT / "crates/core/engine/src/pdf_structure.rs").read_text(encoding="utf8")
        # Only capture the code argument of native diagnostic emitters.
        codes = set(re.findall(
            r'(?:\.(?:error|warning)|\bpush_error|\bpush)\(\s*'
            r'(?:StructureSeverity::\w+,\s*)?"([^"]+)"', source,
        ))
        reference = None
        for locale in ("en", "", "es"):
            guide = ROOT / "docs" / locale / "iso32000-conformance.md"
            section = guide.read_text(encoding="utf8").split("## ISO 32000-1:2008")[1]
            rows = [line for line in section.splitlines() if line.startswith("| ") and "`" in line]
            mapped = re.findall(r"`([a-z-]+)`", "\n".join(rows))
            self.assertCountEqual(codes, mapped)
            if reference is None:
                reference = rows
            self.assertEqual(reference, rows)
