import copy
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location('run_m1', Path(__file__).resolve().parents[1] / 'tools' / 'agents' / 'run_m1.py')
runner = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(runner)


class PipelineTests(unittest.TestCase):
    def exercise(self, payload, *, mutate_review=False, high_impact=False, fail_first_check=False, no_progress=False, alternate=False):
        payloads = list(payload) if isinstance(payload, list) else [payload]
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / 'repo'
            root.mkdir()
            subprocess.run(['git', 'init', '-q', '-b', 'main'], cwd=root, check=True)
            subprocess.run(['git', 'config', 'user.email', 'test@example.org'], cwd=root, check=True)
            subprocess.run(['git', 'config', 'user.name', 'Test'], cwd=root, check=True)
            (root / '.gitignore').write_text('.automation-runs/\n')
            prompts = root / 'tools' / 'agents' / 'prompts'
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
                current = copy.deepcopy(payloads.pop(0))
                observed_hash = __import__('hashlib').sha256(runner.diff_bytes(Path(kwargs['cwd']))).hexdigest()
                self.assertNotIn(observed_hash, args[args.index('-p') + 1])
                if 'structured_output' in current:
                    review = current['structured_output']
                    review.setdefault('verdict', 'findings' if review['findings'] else 'no_findings')
                    review.setdefault('reviewed_diff_sha256', observed_hash)
                kwargs['stdout'].write(json.dumps(current))
                return 0
            implementation_count = 0
            check_failed = False
            def fake_step(args, *, cwd, log, **kwargs):
                nonlocal implementation_count, check_failed
                if args[0] == 'codex':
                    implementation_count += 1
                    value = 'implemented' if no_progress else f'implemented {1 if alternate and implementation_count == 3 else implementation_count}'
                    (Path(cwd) / 'file.txt').write_text(value)
                elif fail_first_check and not check_failed and args[0] == 'cargo':
                    check_failed = True
                    log.write_text('failed validation')
                    return 1
                log.write_text('ok')
                return 0
            with patch.object(runner, 'ROOT', root), patch.object(runner, 'WORKTREE_ROOT', Path(folder) / 'trees'), \
                 patch.object(runner, 'run', side_effect=fake_step), patch.object(runner, 'process', side_effect=fake_process), patch.object(runner.subprocess, 'check_output', side_effect=fake_check), \
                 patch.object(sys, 'argv', ['run_m1.py', '--task', str(root / 'task.md')] + (['--high-impact'] if high_impact else [])):
                code = runner.main()
            result_file = next((root / '.automation-runs').glob('*/result.json'))
            result = json.loads(result_file.read_text())
            import hashlib
            patch_file = result_file.parent / f"round-{result['round']}" / 'change.patch'
            if patch_file.exists():
                self.assertEqual(hashlib.sha256(patch_file.read_bytes()).hexdigest(), result['diff_sha256'])
            return code, result

    def test_process_times_out_and_preserves_output(self):
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / 'process.log'
            code = runner.run([sys.executable, '-c', 'import time; print("started", flush=True); time.sleep(5)'],
                              cwd=folder, log=log, timeout=0.2)
            self.assertEqual(code, 124)
            self.assertIn('started', log.read_text())

    def test_success_requires_manual_review(self):
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Reviewed', 'structured_output': {'summary': 'No findings', 'findings': [], 'checks': ['Reviewed staged diff'], 'limitations': []}})
        self.assertEqual(code, 0)
        self.assertEqual(result['status'], 'ready_for_integration')
        self.assertEqual(result['review_model'], 'gemini-4-neon-medium')
        self.assertEqual(len(result['diff_sha256']), 64)

    def test_high_impact_uses_neon_high(self):
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Reviewed', 'structured_output': {'summary': 'No findings', 'findings': [], 'checks': ['Reviewed staged diff'], 'limitations': []}}, high_impact=True)
        self.assertEqual(code, 0)
        self.assertEqual(result['review_model'], 'gemini-4-neon-high')

    def test_malformed_findings_are_rejected(self):
        review = {'summary': 'Bad', 'findings': [{'severity': [], 'file': 'x', 'details': 'x'}],
                  'checks': ['Reviewed'], 'limitations': [], 'verdict': 'findings', 'reviewed_diff_sha256': 'a' * 64}
        self.assertFalse(runner.valid_review(review))

    def test_missing_structured_output_is_not_success(self):
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'No issues'})
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'review_failed')

    def test_review_finding_triggers_new_implementation_and_review(self):
        finding = {'severity': 'medium', 'file': 'file.txt', 'details': 'An actual problem'}
        first = {'status': 'SUCCESS', 'response': 'Found issue', 'structured_output': {'summary': 'Issue', 'findings': [finding], 'checks': ['Reviewed staged diff'], 'limitations': []}}
        second = {'status': 'SUCCESS', 'response': 'Reviewed', 'structured_output': {'summary': 'No findings', 'findings': [], 'checks': ['Reviewed staged diff'], 'limitations': []}}
        code, result = self.exercise([first, second])
        self.assertEqual(code, 0)
        self.assertEqual(result['round'], 2)
        self.assertEqual(result['status'], 'ready_for_integration')

    def test_validation_failure_triggers_implementation_retry(self):
        response = {'status': 'SUCCESS', 'response': 'Reviewed', 'structured_output': {'summary': 'No findings', 'findings': [], 'checks': ['Reviewed staged diff'], 'limitations': []}}
        code, result = self.exercise(response, fail_first_check=True)
        self.assertEqual(code, 0)
        self.assertEqual(result['round'], 2)
        self.assertEqual(result['status'], 'ready_for_integration')

    def test_unchanged_diff_after_findings_stops(self):
        first = {'status': 'SUCCESS', 'response': 'Found issue', 'structured_output': {'summary': 'Issue', 'findings': [{'severity': 'high', 'file': 'file.txt', 'details': 'Bug'}], 'checks': ['Inspected diff'], 'limitations': []}}
        code, result = self.exercise(first, no_progress=True)
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'no_progress')

    def test_wrong_diff_hash_is_rejected(self):
        review = {'summary': 'Reviewed', 'findings': [], 'checks': ['Diff'], 'limitations': [],
                  'verdict': 'no_findings', 'reviewed_diff_sha256': '0' * 64}
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Done', 'structured_output': review})
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'review_failed')

    def test_blocked_review_does_not_approve(self):
        review = {'summary': 'Could not inspect', 'findings': [], 'checks': ['Attempted diff'], 'limitations': ['Missing diff'], 'verdict': 'blocked'}
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Blocked', 'structured_output': review})
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'review_failed')

    def test_alternating_diff_is_detected(self):
        review = {'summary': 'Issue', 'findings': [{'severity': 'high', 'file': 'file.txt', 'details': 'Bug'}],
                  'checks': ['Inspected diff'], 'limitations': []}
        response = {'status': 'SUCCESS', 'response': 'Issue', 'structured_output': review}
        code, result = self.exercise([response, response], alternate=True)
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'no_progress')

    def test_limitations_block_ready_state(self):
        review = {'summary': 'No findings', 'findings': [], 'checks': ['Diff'], 'limitations': ['Could not test']}
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Review', 'structured_output': review})
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'review_incomplete')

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
        code, result = self.exercise({'status': 'SUCCESS', 'response': 'Reviewed', 'structured_output': {'summary': 'No findings', 'findings': [], 'checks': ['Reviewed staged diff'], 'limitations': []}}, mutate_review=True)
        self.assertEqual(code, 1)
        self.assertEqual(result['status'], 'review_changed_worktree')


if __name__ == '__main__':
    unittest.main()
