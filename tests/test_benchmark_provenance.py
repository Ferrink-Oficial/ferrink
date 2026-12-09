import json
from pathlib import Path
import shlex
import sys
import tempfile
import unittest

from pdfbench.provenance import collect_provenance


class ProvenanceTests(unittest.TestCase):
    def test_pins_inputs_and_candidate(self):
        with tempfile.TemporaryDirectory() as directory:
            corpus = Path(directory)
            (corpus / "manifest.json").write_text('{}', encoding="utf-8")
            source = corpus / "input.html"
            source.write_text('<p>one</p>', encoding="utf-8")
            worker = corpus / "worker.py"
            worker.write_text('print(1)', encoding="utf-8")
            command = shlex.join([sys.executable, str(worker)])
            first = collect_provenance(corpus, {"candidate": command})
            self.assertEqual(json.loads(json.dumps(first)), first)
            self.assertTrue(first["engines"]["candidate"]["file_arguments"]["1"]["sha256"])
            self.assertTrue(first["environment"]["python_executable"]["sha256"])
            source.write_text('<p>two</p>', encoding="utf-8")
            second = collect_provenance(corpus, {"candidate": command})
            self.assertNotEqual(first["corpus_files_sha256"]["input.html"], second["corpus_files_sha256"]["input.html"])
            worker.write_text('print(2)', encoding="utf-8")
            third = collect_provenance(corpus, {"candidate": command})
            self.assertNotEqual(second["engines"], third["engines"])

    def test_missing_engine_and_symlinks_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            corpus = Path(directory)
            (corpus / "manifest.json").write_text('{}', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "executable not found"):
                collect_provenance(corpus, {"candidate": "missing-pdfbench-worker-xyz"})
            (corpus / "link").symlink_to(corpus / "manifest.json")
            with self.assertRaisesRegex(ValueError, "Symlinks"):
                collect_provenance(corpus, {"candidate": sys.executable})


if __name__ == "__main__":
    unittest.main()
