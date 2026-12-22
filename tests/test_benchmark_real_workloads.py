from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from bench.corpus import generate, load, real_fixtures


CATALOG = Path(__file__).resolve().parent.parent / "corpus" / "real" / "catalog.json"


class RealWorkloadTests(unittest.TestCase):
    def test_import_and_generate_real_and_scripted_workloads(self):
        with TemporaryDirectory() as temporary:
            output = Path(temporary)
            generate(output, extended=True, real_catalog=CATALOG)
            fixtures = {fixture.name: fixture for fixture in load(output)}
            self.assertEqual(fixtures["scripted-summary"].required_text, ["SCRIPTED 42"])
            self.assertNotIn("SCRIPTED 42", fixtures["scripted-summary"].html.read_text())
            source = Path(__file__).resolve().parent / "fixtures/dynamic/scripted-summary.html"
            self.assertEqual(fixtures["scripted-summary"].html.read_bytes(), source.read_bytes())
            self.assertFalse(fixtures["scripted-summary"].page_counter)
            self.assertIn("real", fixtures["real-business-letter"].tags)
            self.assertFalse(fixtures["real-business-letter"].page_counter)
            self.assertEqual((output / "real/catalog.json").read_bytes(), CATALOG.read_bytes())
            self.assertEqual((output / "real/assets/logo-alpha.png").read_bytes(),
                             (CATALOG.parent / "assets/logo-alpha.png").read_bytes())
            stray = output / "real" / "unverified.html"
            stray.write_text("<p>Unexpected</p>", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Unverified"):
                real_fixtures(CATALOG, output)
            stray.unlink()
            (output / "real/assets/logo-alpha.png").write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "output differs"):
                real_fixtures(CATALOG, output)
