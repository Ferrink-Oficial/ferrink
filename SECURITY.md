# Security Policy

## Project Status and Deployment Posture

Ferrink is currently in pre-1.0 development (`0.1.x` / `main`). While the Rust workspace forbids `unsafe` code (`unsafe_code = "forbid"` in `Cargo.toml`), denies external file and network access by default (`DenyAllResolver`), and enforces cooperative resource ceilings (`RenderLimits`), **the engine is not yet hardened for unisolated production exposure**.

When rendering untrusted HTML, CSS, SVG, font, or image inputs, always run Ferrink inside an OS-level process sandbox (separate unprivileged user/container, read-only filesystem, network disabled, and hard cgroup/rlimit CPU, memory, and wall-clock ceilings).

## Reporting a Vulnerability

**Do not open a public GitHub issue or pull request for suspected security vulnerabilities.**

Please report vulnerabilities privately through **GitHub Private Vulnerability Reporting** on this repository (**Security → Report a vulnerability**).

Include as much of the following information as possible:

- Affected component (`render-core`, `pdf-worker`, `ferrink` CLI/crate, `pdfbench`, or CI/build configuration) and commit hash or version tag.
- Minimal reproducible input (HTML, CSS, SVG, font, image, or framed worker payload) and exact invocation flags/options.
- Observed impact (for example: path-confinement bypass, unexpected network/file I/O, panic or unbounded memory/CPU exhaustion bypassing `RenderLimits`, or PDF structural/signature ambiguity).
- Environment details (OS, architecture, Rust toolchain version).

## Coordinated Disclosure Process

1. **Acknowledgment:** Maintainers aim to acknowledge receipt of private reports within **5 business days**.
2. **Triage and Verification:** We reproduce the issue, confirm affected surfaces, and determine severity and mitigations.
3. **Remediation and Regression Coverage:** Fixes are developed with minimized negative/adversarial regression tests (and fuzzing seeds where applicable) without disclosing exploit details prematurely.
4. **Disclosure:** Once a fix is available, we publish a security advisory (and request a CVE when applicable), crediting reporters unless anonymity is requested.

## In-Scope Security Classes

- Memory safety or dependency unsoundness (including transitive crates in `Cargo.lock`).
- Bypass of `DenyAllResolver` or canonical directory confinement in `AuthorizedFileResolver` (path traversal, symlink escape, URI scheme bypass).
- Resource exhaustion, infinite pagination/layout oscillation, or decompression bombs that evade `RenderLimits` or crash a persistent worker session.
- Cross-job data or asset leakage within a persistent engine or worker process.
- Sensitive document content (PII) leaked into default error diagnostics or operational logs.
- Structural PDF emission bugs that introduce content spoofing or incremental-update shadow ambiguities.
