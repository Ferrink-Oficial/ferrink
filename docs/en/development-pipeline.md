# Development pipeline

The pipeline runs **up to three rounds per task** by default: it creates an isolated branch and worktree from a clean HEAD, uses Codex to implement, runs formatting, Clippy and Rust tests, and asks `agy` for an independent review of the staged diff. It retains evidence, retries failed checks or review findings, and ends in `ready_for_integration` only after checks and a structured review without findings. It does not integrate PRs, merge or close milestones automatically; queueing, automatic integration, complete native fidelity benchmarks and distributed operation do not yet exist. The pipeline's existence does not prove the foundations are complete.

## Prerequisites

Python 3 with `venv` and `pip`, Git, Rust and the official authenticated `codex` and `agy` CLIs; check available models with `agy models`. The default reviewer uses `gemini-4-neon-medium`; `--high-impact` selects `gemini-4-neon-high`. Subscription limits and availability apply. The checkout must be clean and the supplied task file accessible.

The user authorized `--dangerously-skip-permissions` for `agy`: it allows commands and changes without confirmation and **does not isolate the machine**. A read-only prompt is not a security boundary. Use a controlled environment with minimal credentials and no sensitive files; network and process isolation require external infrastructure. The pipeline checks tracked changes and non-ignored files but cannot detect all external changes, ignored-file modifications, refs or network effects. Cargo commands execute generated code's build scripts, macros and tests directly, without a sandbox: isolate the entire cycle at the operating-system level before processing untrusted code. Artifacts may contain private code and logs.

## Run

```bash
python3 tools/agents/run_m1.py --task tools/agents/tasks/m1/01-font-metrics.md
# For a high-impact review:
python3 tools/agents/run_m1.py --task tools/agents/tasks/m1/01-font-metrics.md --high-impact
```

The cycle uses existing CLI credentials and starts real processes, consuming quota and potentially machine resources. Do not use a tree with unsaved changes. To monitor a long execution, optionally run it in `tmux`; tmux does not determine execution state.

Each run writes `.automation-runs/<id>/result.json`; each round retains prompts, operational logs, `change.patch`, and the `agy` JSON response and stderr. These artifacts are local and ignored by Git. The worktree remains at `~/.codex/worktrees/<id>/<repo>` and the branch at `automation/<id>`; neither is removed automatically, preserving evidence. Base SHA, task hash, diff hash, model and state are recorded. Changes are staged in the worktree for reproducible review. Preserve and inspect files before removing a worktree.

The run creates a fresh local virtual environment per round and installs `requirements.txt` dependencies each round before Python checks. This requires dependency access; installation scripts also execute code and must use the same external isolation. Use `--max-rounds` to adjust the limit (1 to 10; default 3).

## States and decisions

`environment_failed`, `implementation_failed`, `no_changes`, `no_progress`, `review_findings_remain`, `checks_failed`, `review_failed`, `review_incomplete`, `implementation_changed_worktree`, `environment_changed_worktree`, `review_changed_worktree`, `checks_changed_worktree`, `model_unavailable`, `unexpected_head_change` and `error` block the cycle. A `SUCCESS` review is rejected when empty, incomplete, blocked, containing denied actions or denial diagnostics, or reporting a hash different from the diff. The structured review must declare a consistent verdict, checks and limitations. Diff hash, HEAD, branch and main checkout state are checked after checks and again after review, even when review fails; unstaged changes and non-ignored files are also checked. `ready_for_integration` means checks and structured review completed without findings; it **does not guarantee full correctness or integrate changes**. An integrator should inspect the review and evidence, assess limitations and run other required gates before integration.

The initial backlog is at [tasks/m1/backlog.md](../../tools/agents/tasks/m1/backlog.md). Each task requires verifiable criteria and roadmap links; the initial metrics task does not permit replacing real measurement with an arbitrary character limit.

## Pipeline validation

```bash
python3 -m unittest discover -s tests -p test_automation.py -v
```

Tests simulate executors with temporary Git repositories and worktrees; they cover success awaiting review, empty review, denied permissions and unauthorized reviewer changes. They do not replace a complete real run with authenticated accounts. CI runs these tests in the Python suite. Engine gates must expand to independent structural/visual validation, Unicode and embedded fonts, as specified in [foundations and text](roadmap/foundations-invoice-pagination.md#foundations-and-text).
