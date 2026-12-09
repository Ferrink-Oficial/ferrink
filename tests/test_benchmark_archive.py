import copy
import io
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

from pdfbench.__main__ import main
from pdfbench.archive import create_index, verify_index


class ArchiveTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name) / 'archive'
        self.root.mkdir()
        (self.root / 'nested').mkdir()
        (self.root / 'empty').mkdir()
        (self.root / 'nested' / 'evidence.json').write_text('evidence')
        self.index = create_index(self.root)

    def test_round_trip_and_stability(self):
        self.assertTrue(verify_index(self.root, self.index))
        self.assertEqual(self.index, create_index(self.root))
        self.assertEqual(self.index['directories'], ['empty', 'nested'])

    def test_mutation_missing_and_extra(self):
        file = self.root / 'nested' / 'evidence.json'
        file.write_text('changed')
        with self.assertRaisesRegex(ValueError, 'changed='):
            verify_index(self.root, self.index)
        file.unlink()
        with self.assertRaisesRegex(ValueError, 'missing='):
            verify_index(self.root, self.index)
        file.write_text('evidence')
        (self.root / 'extra').mkdir()
        with self.assertRaisesRegex(ValueError, 'extra='):
            verify_index(self.root, self.index)

    def test_symlinks_rejected(self):
        (self.root / 'link').symlink_to(self.root / 'nested', target_is_directory=True)
        with self.assertRaises(ValueError):
            create_index(self.root)
        with self.assertRaises(ValueError):
            verify_index(self.root, self.index)
        (self.root / 'link').unlink()
        (self.root / 'link').symlink_to(self.root / 'nested' / 'evidence.json')
        with self.assertRaises(ValueError):
            create_index(self.root)
        (self.root / 'link').unlink()
        alias = self.root.parent / 'alias'
        alias.symlink_to(self.root, target_is_directory=True)
        with self.assertRaises(ValueError):
            create_index(alias)

    def test_invalid_index_entries(self):
        for path in ('../secret', '/absolute', 'a//b', 'a/./b'):
            bad = copy.deepcopy(self.index)
            bad['files'][path] = '0' * 64
            with self.subTest(path=path), self.assertRaises(ValueError):
                verify_index(self.root, bad)
        bad = copy.deepcopy(self.index)
        bad['files']['nested/evidence.json'] = 'not a hash'
        with self.assertRaises(ValueError):
            verify_index(self.root, bad)

    def test_cli_archive_create_verify_and_rejects_inside_output(self):
        index_path = self.root.parent / 'index.json'
        with redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            with patch.object(sys, 'argv', ['pdfbench', 'archive', str(self.root), '--output', str(index_path)]):
                self.assertEqual(main(), 0)
            with patch.object(sys, 'argv', ['pdfbench', 'archive', str(self.root), '--verify', str(index_path)]):
                self.assertEqual(main(), 0)
            with patch.object(sys, 'argv', ['pdfbench', 'archive', str(self.root), '--output', str(self.root / 'index.json')]):
                with self.assertRaises(SystemExit) as inside:
                    main()
            self.assertNotEqual(inside.exception.code, 0)
            (self.root / 'nested' / 'evidence.json').write_text('tampered')
            with patch.object(sys, 'argv', ['pdfbench', 'archive', str(self.root), '--verify', str(index_path)]):
                with self.assertRaises(SystemExit) as mismatch:
                    main()
            self.assertNotEqual(mismatch.exception.code, 0)


if __name__ == '__main__':
    unittest.main()
