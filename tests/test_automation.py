import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('run_m1', Path(__file__).resolve().parents[1] / 'automation' / 'run_m1.py')
runner = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(runner)


class PipelineTests(unittest.TestCase):
    def exercise(self, payload, *, mutate_review=False, high_impact=False):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / 'repo'
            root.mkdir()
            subprocess.run(['git', 'init', '-q', '-b', 'main'], cwd=root, check=True)
            subprocess.run(['git', 'config', 'user.email', 'test@example.org'], cwd=root, check=True)
            subprocess.run(['git', 'config', 'user.name', 'Test'], cwd=root, check=True)
            (root / '.gitignore').write_text('.automation-runs/\n')
            prompts = root / 'automation' / 'prompts'
            prompts.mkdir(parents=True)
            for name in ('codex.md', 'agy.md'):
                (prompts / name).write_text('prompt')
            (root / 'file.txt').write_text('before')
            (root / 'task.md').write_text('Implement a change')
            subprocess.run(['git', 'add', '.'], cwd=root, check=True)
            subprocess.run(['git', '-c', 'commit.gpgsign=false', 'commit', '-qm', 'initial'], cwd=root, check=True)
            real_check = subprocess.check_output
            def fake_check(args, **kwargs):
                if args[:2] == ['agy', 'models']:
                    return 'gemini-4-neon-medium\tNeon Medium\ngemini-4-neon-high\tNeon High\n'
                return real_check(args, **kwargs)
            def fake_process(args, **kwargs):
                self.assertIn('--disable-slash-commands', args)
                self.assertEqual(args[args.index('--model') + 1], 'gemini-4-neon-high' if high_impact else 'gemini-4-neon-medium')
                if mutate_review:
                    (Path(kwargs['cwd']) / 'file.txt').write_text('review changed')
                kwargs['stdout'].write(json.dumps(payload))
                return 0
            def fake_step(args, *, cwd, log, **kwargs):
                if args[0] == 'codex':
                    (Path(cwd) / 'file.txt').write_text('implemented')
                log.write_text('ok')
                return 0
            with patch.object(runner, 'ROOT', root), patch.object(runner, 'WORKTREE_ROOT', Path(folder) / 'trees'), \
                 patch.object(runner, 'run', side_effect=fake_step), patch.object(runner, 'process', side_effect=fake_process), patch.object(runner.subprocess, 'check_output', side_effect=fake_check), \
                 patch.object(sys, 'argv', ['run_m1.py', '--task', str(root / 'task.md')] + (['--high-impact'] if high_impact else [])):
                code = runner.main()
            result_file = next((root / '.automation-runs').glob('*/result.json'))
            result = json.loads(result_file.read_text())
            import hashlib
            patch_file = result_file.parent / 'change.patch'
            if patch_file.exists():
                self.assertEqual(hashlib.sha256(patch_file.read_bytes()).hexdigest(), result['diff_sha256'])
            return code, result

    def test_success_requires_manual_review(self):
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Found no issues.'})
        self.assertEqual(code, 0)
        self.assertEqual(result['status'], 'review_required')
        self.assertEqual(result['review_model'], 'gemini-4-neon-medium')
        self.assertEqual(len(result['diff_sha256']), 64)

    def test_high_impact_uses_neon_high(self):
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Reviewed'}, high_impact=True)
        self.assertEqual(code, 0)
        self.assertEqual(result['review_model'], 'gemini-4-neon-high')

    def test_empty_and_denied_review_fail_closed(self):
        for payload in ({'status': 'SUCCESS', 'response': ''},
                        {'status': 'SUCCESS', 'response': 'Done', 'denied_actions': [{'action': 'command'}]}):
            with self.subTest(payload=payload):
                code, result = self.exercise(payload)
                self.assertEqual(code, 1)
                self.assertEqual(result['status'], 'review_failed')

    def test_failed_review_that_mutates_is_reported_as_mutation(self):
        code, result = self.exercise({'status': 'ERROR', 'response': ''}, mutate_review=True)
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'review_changed_worktree')

    def test_reviewer_mutation_blocks_cycle(self):
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Reviewed'}, mutate_review=True)
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'review_changed_worktree')


if __name__ == '__main__':
    unittest.main()
