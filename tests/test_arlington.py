"""Regression checks for Arlington traversal across damaged siblings."""
import tempfile
import unittest
from pathlib import Path

from arlington import check
from iso32000_validation import build_xref_stream_fixture


class TraversalTests(unittest.TestCase):
    def test_missing_keys_do_not_hide_later_errors(self):
        data = build_xref_stream_fixture({
            2: b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 1 >>",
            3: b"<< /Type /Pages /Parent 2 0 R /Count 1 >>",
            4: b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /A 5 0 R /B 6 0 R >> >> >>",
            5: b"<< /Type /Font /Subtype /Type0 /BaseFont /A /Encoding /Identity-H >>",
            6: b"<< /Type /Font /Subtype /Type0 /BaseFont /B /Encoding 9 0 R /DescendantFonts [7 0 R 8 0 R] >>",
            7: b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /C /CIDSystemInfo << >> >>",
            8: b"<< /Type /Font /Subtype /CIDFontType2 /CIDSystemInfo << >> >>",
            9: b"/Identity-H",
        })
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "missing-keys.pdf"
            path.write_bytes(data)
            for version in ("1.7", "2.0"):
                with self.subTest(version=version):
                    result = check(path, version)
                    self.assertCountEqual(result["errors"], [
                        "PageTreeNode/Kids", "PageObject/MediaBox",
                        "FontType0/DescendantFonts", "FontCIDType2/FontDescriptor",
                        "FontCIDType2/BaseFont", "FontCIDType2/FontDescriptor",
                    ])
