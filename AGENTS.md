# Instructions for agents and contributors

## Language and documentation

Use English for code, identifiers, comments, commit messages, agent instructions, issues and pull requests. Documentation must be maintained in English, Brazilian Portuguese and Spanish. Keep equivalent meaning, examples and links aligned in the same change; explicitly mark incomplete translations rather than presenting them as complete. Existing untranslated material is migration debt, not evidence of parity. Do not translate code identifiers, CLI flags or literal API values.

## Goals and source of truth

Build an HTML-to-PDF engine exposed as a library and worker, with demonstrated coverage, fidelity, security and performance. Read `README.md`, `docs/en/roadmap.md`, `docs/en/roadmap/`, `docs/en/architecture.md`, `docs/en/benchmark.md` and `docs/en/quality.md` before changing related contracts. Explicit user instructions take precedence. Do not assign deadlines or reduce scope on your own.

## Implementation

- State actual behavior and limitations. Do not confuse delegated execution with native rendering or PDF framing with structural validity. Do not claim standards compliance, fidelity or performance superiority without evidence.
- Identify the applicable roadmap criterion; add positive, negative, boundary and regression tests, including pagination interactions. Report unsupported features according to the contract; do not silently discard content.
- Update usage documentation, API references, runnable examples, compatibility matrix and changelog in all three documentation languages whenever affected, in the same change. Mark unimplemented APIs and language bindings as planned, not functional.
- Preserve user changes. Follow dependency and license policy; validate external resource security and limits. Do not commit secrets, sensitive documents or unlicensed fonts.

## Verification and review

- Run relevant tests and checks, and report commands and limitations. Use independent PDF readers and visual/semantic comparisons where applicable. Follow `docs/en/roadmap/validation.md` for benchmarks; include failures in denominators and do not treat shared-runner performance as conclusive.
- Use adversarial review for significant architecture, security, compatibility, performance or acceptance changes. When agents are authorized, request independent evidence, cross-check findings against code, standards and tests, and resolve or record them. Never claim a review happened when it did not.
- Check consistency among implementation, tests, documentation and milestones. Do not close milestones without all criteria and evidence. Consult current primary specifications as needed; pin versions and environments for conformance and performance testing.

## Antigravity reviews

The user prefers Codex to orchestrate and implement and `agy` to review. Use `gemini-4-neon-medium` by default and `gemini-4-neon-high` for large-scale or high-impact reviews. Check model availability; never silently substitute another model. The user authorized `--dangerously-skip-permissions` for `agy` reviews; it grants broad access and is not a sandbox. Use an externally controlled environment with minimal credentials. A read-only prompt is not an enforcement boundary.

In a local headless run, `agy` returned `SUCCESS` with an empty response and `denied_actions` after a command was denied. Check response content, denied actions, diagnostics and diff integrity, not just status or exit code. Retain logs and the reviewed diff hash. A fixed 50-character line limit avoided one overflow but caused premature wrapping; do not treat it as the M1 font metrics solution. See `docs/en/development-pipeline.md` for the experimental pipeline and its limitations.

## Naming and repository structure

- Prefer short, descriptive, context-aware names; avoid repeating information supplied by parent directories.
- Directory names may differ from published Cargo package names. Use the `ferrink-` prefix for public distribution packages where appropriate; the primary Rust library is imported as `ferrink`.
- Avoid redundant prefixes such as `render-`, `pdf-` and `ferrink-` in internal directory names.
- Prefer modules over new crates unless an independent compilation, dependency, distribution or API boundary justifies the separation.
- Avoid creating directories for speculative future functionality. Preserve clarity when shortening names.
