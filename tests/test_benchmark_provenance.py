import json
from pathlib import Path
import shlex
import sys
import tempfile
import unittest
from unittest.mock import patch

from pdfbench import provenance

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

    def test_font_inventory_hashes_configured_files_and_tracks_changes(self):
        with tempfile.TemporaryDirectory() as directory:
            font = Path(directory) / "font.ttf"
            font.write_bytes(b"first font")
            tool = {"status": "available", "binary": {"path": "/fc-list", "sha256": "pin"}}
            with patch.object(provenance, "_tool", return_value=tool), \
                    patch.object(provenance.subprocess, "run") as run:
                run.return_value.stdout = (str(font) + "\n" + str(font) + "\n").encode()
                first = provenance._font_inventory()
                self.assertEqual(first["status"], "available")
                self.assertEqual(len(first["files"]), 1)
                font.write_bytes(b"changed font")
                second = provenance._font_inventory()
                self.assertNotEqual(first["files"], second["files"])
                font.unlink()
                self.assertEqual(provenance._font_inventory()["status"], "unavailable")

    def test_unavailable_tools_are_explicit(self):
        with patch.object(provenance.shutil, "which", return_value=None):
            self.assertEqual(provenance._tool("pdftoppm"), {"status": "unavailable"})
            inventory = provenance._font_inventory()
            self.assertEqual(inventory["status"], "unavailable")
            self.assertEqual(inventory["files"], {})



if __name__ == "__main__":
    unittest.main()
