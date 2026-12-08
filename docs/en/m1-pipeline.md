# M1 development pipeline

The initial version runs **one cycle per task**: it creates an isolated branch and worktree from a clean HEAD, uses Codex to implement, runs formatting, Clippy and Rust tests, and asks `agy` for an independent review of the staged diff. It retains evidence and ends in `review_required` so an integrator can inspect findings. It does not integrate PRs, merge or close milestones automatically; queueing, retries, automatic adjudication, native fidelity benchmarks and distributed operation do not yet exist. The pipeline's existence does not prove M1 is complete.

## Prerequisites

Python 3, Git, Rust and the official authenticated `codex` and `agy` CLIs; check available models with `agy models`. The default reviewer uses `gemini-4-neon-medium`; `--high-impact` selects `gemini-4-neon-high`. Subscription limits and availability apply. The checkout must be clean and the supplied task file accessible.

The user authorized `--dangerously-skip-permissions` for `agy`: it allows commands and changes without confirmation and **does not isolate the machine**. A read-only prompt is not a security boundary. Use a controlled environment with minimal credentials and no sensitive files; network and process isolation require external infrastructure. The pipeline checks tracked changes and non-ignored files but cannot detect all external changes, ignored-file modifications, refs or network effects. Cargo commands execute generated code's build scripts, macros and tests directly, without a sandbox: isolate the entire cycle at the operating-system level before processing untrusted code. Artifacts may contain private code and logs.

## Run

```bash
python3 automation/run_m1.py --task automation/tasks/m1/01-font-metrics.md
# For a high-impact review:
python3 automation/run_m1.py --task automation/tasks/m1/01-font-metrics.md --high-impact
```

The cycle uses existing CLI credentials and starts real processes, consuming quota and potentially machine resources. Do not use a tree with unsaved changes. To monitor a long execution, optionally run it in `tmux`; tmux does not determine execution state.

Each run writes `.automation-runs/<id>/result.json`, prompts, operational logs, `change.patch`, and the `agy` JSON response and stderr. These artifacts are local and ignored by Git. The worktree remains at `~/.codex/worktrees/<id>/<repo>` and the branch at `automation/<id>`; neither is removed automatically, preserving evidence. Base SHA, task hash, diff hash, model and state are recorded. Changes are staged in the worktree for reproducible review. Preserve and inspect files before removing a worktree.

## States and decisions

`implementation_failed`, `no_changes`, `checks_failed`, `review_failed`, `review_changed_worktree`, `checks_changed_worktree`, `model_unavailable`, `unexpected_head_change` and `error` block the cycle. A `SUCCESS` review is rejected when empty, containing denied actions or denial diagnostics. Diff hash, HEAD, branch and main checkout state are checked after checks and again after review, even when review fails; unstaged changes and non-ignored files are also checked. `review_required` only means the process and minimum checks finished: the review may contain serious findings and **is not approval**. An integrator must inspect it, resolve findings, rerun relevant gates and obtain a new review of the final diff before integration.

The initial backlog is at [tasks/m1/backlog.md](../../automation/tasks/m1/backlog.md). Each task requires verifiable criteria and roadmap links; the initial metrics task does not permit replacing real measurement with an arbitrary character limit.

## Pipeline validation

```bash
python3 -m unittest discover -s tests -p test_automation.py -v
```

Tests simulate executors with temporary Git repositories and worktrees; they cover success awaiting review, empty review, denied permissions and unauthorized reviewer changes. They do not replace a complete real run with authenticated accounts. CI runs these tests in the Python suite. Engine gates must expand to independent structural/visual validation, Unicode and embedded fonts, as specified in [M1](../roadmap/m1-m3.md#m1--fundamentos-e-texto) (Portuguese).
