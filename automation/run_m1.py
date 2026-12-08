#!/usr/bin/env python3
"""Run one M1 implementation/review cycle in an isolated Git worktree."""
import argparse
import hashlib
import json
import os
import signal
from pathlib import Path
import subprocess
import sys
import time
import uuid

ROOT = Path(__file__).resolve().parent.parent
WORKTREE_ROOT = Path.home() / '.codex' / 'worktrees'


def run(args, *, cwd, log, input_text=None, timeout=1800):
    with log.open('w', encoding='utf-8') as output:
        return process(args, cwd=cwd, stdout=output, stderr=subprocess.STDOUT,
                       input_text=input_text, timeout=timeout)


def process(args, *, cwd, stdout, stderr, input_text=None, timeout):
    proc = subprocess.Popen(args, cwd=cwd, stdin=subprocess.PIPE if input_text is not None else subprocess.DEVNULL,
                            stdout=stdout, stderr=stderr, text=True, start_new_session=True)
    try:
        proc.communicate(input=input_text, timeout=timeout)
        return proc.returncode
    except (subprocess.TimeoutExpired, KeyboardInterrupt):
        os.killpg(proc.pid, signal.SIGKILL)
        proc.communicate()
        return 124


def git(cwd, *args):
    return subprocess.check_output(['git', *args], cwd=cwd, text=True)


def diff_bytes(worktree):
    return subprocess.check_output(['git', 'diff', '--cached', '--binary', '--no-ext-diff',
                                    '--no-textconv', '--no-color'], cwd=worktree)


def clean_candidate(worktree, base, branch, diff_hash):
    try:
        return (
            not git(ROOT, 'status', '--porcelain').strip()
            and git(worktree, 'rev-parse', 'HEAD').strip() == base
            and git(worktree, 'symbolic-ref', '--quiet', 'HEAD').strip() == branch
            and hashlib.sha256(diff_bytes(worktree)).hexdigest() == diff_hash
            and not git(worktree, 'diff', '--name-only').strip()
            and not git(worktree, 'ls-files', '--others', '--exclude-standard').strip())
    except subprocess.CalledProcessError:
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--task', required=True, type=Path, help='Ficheiro Markdown da tarefa M1')
    parser.add_argument('--high-impact', action='store_true', help='Revisão com Neon High')
    args = parser.parse_args()
    task_path = args.task.resolve(strict=True)
    task = task_path.read_text(encoding='utf-8')
    if not task.strip():
        parser.error('Tarefa vazia')
    if len(task.encode()) > 48000:
        parser.error('Tarefa excede 48000 bytes')
    if git(ROOT, 'status', '--porcelain').strip():
        parser.error('Checkout principal deve estar limpo para fixar a base')
    base = git(ROOT, 'rev-parse', 'HEAD').strip()
    codex_template = (ROOT / 'automation/prompts/codex.md').read_text(encoding='utf-8')
    agy_template = (ROOT / 'automation/prompts/agy.md').read_text(encoding='utf-8')
    run_id = f'm1-{int(time.time())}-{uuid.uuid4().hex[:8]}'
    worktree = WORKTREE_ROOT / run_id / ROOT.name
    run_dir = ROOT / '.automation-runs' / run_id
    run_dir.mkdir(parents=True)
    result = {'run_id': run_id, 'base': base, 'task': str(task_path),
              'task_sha256': hashlib.sha256(task.encode()).hexdigest(),
              'worktree': str(worktree), 'status': 'starting',
              'review_model': 'gemini-4-neon-high' if args.high_impact else 'gemini-4-neon-medium'}
    def save(status, **extra):
        result.update(status=status, **extra)
        (run_dir / 'result.json').write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
        print(f'{run_id}: {status} ({run_dir})', flush=True)
    (run_dir / 'task.md').write_text(task, encoding='utf-8')
    save('starting')
    try:
        models = subprocess.check_output(['agy', 'models'], cwd=ROOT, text=True, timeout=60)
        if result['review_model'] not in {line.split('\t', 1)[0] for line in models.splitlines()}:
            save('model_unavailable')
            return 1
        subprocess.run(['git', 'worktree', 'add', '-b', f'automation/{run_id}', str(worktree), base], cwd=ROOT, check=True)
        prompt = codex_template + '\n' + task
        (run_dir / 'codex-prompt.md').write_text(prompt, encoding='utf-8')
        save('implementing')
        code = run(['codex', 'exec', '--sandbox', 'workspace-write', '-'], cwd=worktree,
                   log=run_dir / 'codex.log', input_text=prompt)
        if code:
            save('implementation_failed', exit_code=code)
            return 1
        if git(worktree, 'rev-parse', 'HEAD').strip() != base:
            save('unexpected_head_change')
            return 1
        subprocess.run(['git', 'add', '-A'], cwd=worktree, check=True)
        patch_bytes = diff_bytes(worktree)
        diff_hash = hashlib.sha256(patch_bytes).hexdigest()
        if not git(worktree, 'diff', '--cached', '--name-only').strip():
            save('no_changes')
            return 1
        (run_dir / 'change.patch').write_bytes(patch_bytes)
        save('validating', diff_sha256=diff_hash)
        checks = [
            ['cargo', 'fmt', '--all', '--', '--check'],
            ['cargo', 'clippy', '--locked', '--workspace', '--all-targets', '--', '-D', 'warnings'],
            ['cargo', 'test', '--locked', '--workspace'],
        ]
        for i, command in enumerate(checks):
            code = run(command, cwd=worktree, log=run_dir / f'check-{i}.log')
            if code:
                save('checks_failed', check=command, exit_code=code)
                return 1
        branch = f'refs/heads/automation/{run_id}'
        if not clean_candidate(worktree, base, branch, diff_hash):
            save('checks_changed_worktree')
            return 1
        review_prompt = agy_template + '\n' + task
        (run_dir / 'agy-prompt.md').write_text(review_prompt, encoding='utf-8')
        save('reviewing')
        review_out = run_dir / 'agy.json'
        review_err = run_dir / 'agy.stderr'
        with review_out.open('w', encoding='utf-8') as out, review_err.open('w', encoding='utf-8') as err:
            review_code = process(['agy', '-p', review_prompt, '--model', result['review_model'],
                                   '--disable-slash-commands', '--dangerously-skip-permissions',
                                   '--output-format', 'json', '--print-timeout', '10m'],
                                  cwd=worktree, stdout=out, stderr=err, timeout=660)
        try:
            payload = json.loads(review_out.read_text(encoding='utf-8'))
            stderr = review_err.read_text(encoding='utf-8')
            valid = (isinstance(payload, dict) and payload.get('status') == 'SUCCESS'
                     and isinstance(payload.get('response'), str) and payload['response'].strip()
                     and not payload.get('denied_actions') and 'auto-denied' not in stderr.lower())
        except (ValueError, OSError):
            valid = False
        if not clean_candidate(worktree, base, branch, diff_hash):
            save('review_changed_worktree', review_exit_code=review_code)
            return 1
        if review_code or not valid:
            save('review_failed', exit_code=review_code)
            return 1
        save('review_required', review_conversation=payload.get('conversation_id'))
        return 0
    except (OSError, subprocess.CalledProcessError, subprocess.TimeoutExpired, UnicodeError) as error:
        save('error', error=str(error))
        return 1


if __name__ == '__main__':
    sys.exit(main())
