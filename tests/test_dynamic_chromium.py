"""Integration checks for the delegated benchmark, not the native renderer."""
from pathlib import Path
import shutil
import unittest
from io import BytesIO

from bench.engines import renderer


@unittest.skipUnless(shutil.which("chromium"), "Chromium is unavailable")
class DynamicChromiumTests(unittest.TestCase):
    def test_dynamic_fixture_and_isolation_and_failure(self):
        from pypdf import PdfReader

        source = Path("tests/fixtures/dynamic/scripted-summary.html").resolve()
        def text(pdf):
            return " ".join(page.extract_text() for page in PdfReader(BytesIO(pdf)).pages)

        with renderer("chromium") as render:
            result = text(render(source, source.read_text()))
            self.assertIn("SCRIPTED 42", result)
            self.assertNotIn("SCRIPTED 42", text(render(source, "<p>static only</p>")))
            render(source, "<script>localStorage.setItem('secret', 'value')</script>")
            isolated = render(source, "<p id='x'></p><script>"
                              "document.getElementById('x').textContent = "
                              "localStorage.getItem('secret') || 'ISOLATED';</script>")
            self.assertIn("ISOLATED", text(isolated))
            with self.assertRaisesRegex(ValueError, "JavaScript exception"):
                render(source, "<script>throw new Error('expected failure')</script>")
            self.assertIn("recovered", text(render(source, "<p>recovered</p>")))
