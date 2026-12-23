# Resilience and Production Integration

**English** · [Português (Brasil)](../resilience-production.md) · [Español](../es/resilience-production.md)

This guide describes the M6 security, isolation, limits, continuous fuzzing, session protocol, operations, deterministic binary mode, privacy-by-design redaction, and release controls implemented in `render-core`, `pdf-worker`, `ferrink-cli`, and `bench/release.py`.

## Threat Model and Isolation

- **Deny-by-default external resources:** `RenderOptions::default()` uses `DenyAllResolver`, blocking network (`http://`, `https://`, `ftp://`) and arbitrary disk reads.
- **URL and SSRF policy (`render_core::security`):** `UrlSecurityPolicy` (`DenyAll` by default, or `RestrictedHttp`) blocks loopback (`127.0.0.0/8`, `::1`), RFC 1918 private ranges, link-local and cloud metadata (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), unspecified/multicast/reserved ranges, IPv4-mapped IPv6 (`::ffff:0:0/96`), obfuscated numeric hosts (decimal, hex, octal, short forms), userinfo tricks (`user@host`), redirect downgrades/overflows, and DNS rebinding.
- **Authorized local files (`AuthorizedFileResolver`):** rejects null bytes, backslashes, percent-encoded traversal (`%2e`, `%2f`, `%5c`, `%00`), `..` parent components, remote `file://host/...` authorities, symlinks escaping `base_dir`, and non-regular files.
- **Tenant/job cache isolation:** setting `RenderOptions.tenant_id` or calling `Engine::render_isolated` isolates `AssetCache` per job/tenant so decoded images and fonts are never shared across tenants.
- **OS sandbox (`pdf-worker --sandbox`):** scrubs the environment (`env_clear()`), isolates a `0700` per-job `TMPDIR`, applies `prlimit` (`--cpu`, `--as`, `--fsize`, `--nofile`, `--core=0`) and `setpriv --no-new-privs`, and enables network/mount namespaces via `bwrap --unshare-net` (or `unshare -r -n` fallback). Pass `--require-net-ns` to fail closed if kernel unprivileged user namespaces are unavailable.

`--require-net-ns` requires network isolation, not a mount namespace. The `unshare` fallback does not isolate the filesystem; the report records whether the `bwrap` mount-isolation check actually ran. Sandbox stdin is bounded to 32 MiB before the child starts; the wall-clock timeout covers both input buffering and child execution.

## Resource Limits and Continuous Fuzzing

Every render enforces `RenderLimits` (`max_input_bytes`, `max_dom_nodes`, `max_dom_depth`, `max_css_bytes`, `max_pages`, `max_glyphs`, `max_pdf_bytes`, `max_resource_bytes`, `max_image_pixels`, `max_decoded_image_bytes`, `max_images`, `max_fonts`, `max_svg_nodes`, `max_table_cells`, and `deadline_ms`), including SVG `<use>` expansion bounds, table occupancy grid bounds (`rows * columns <= max_table_cells`), and PNG/JPEG decompression-bomb checks. `CancelToken` propagates cooperative cancellation and deadlines across all 8 pipeline stages, including layout and pagination loops (`ErrorCode::Cancelled` and `ErrorCode::DeadlineExceeded`).

External wall-clock deadlines and memory caps are enforced by `pdf-worker --sandbox --wall-timeout-ms N --memory-bytes N`, which kills (`SIGKILL`) and reaps hung or overloaded worker processes without affecting subsequent jobs.

Continuous fuzzing covers 5 `cargo-fuzz` targets under [fuzz/](../../fuzz/README.md) (`fuzz_html_render`, `fuzz_css_styles`, `fuzz_svg_vector`, `fuzz_table_pagination`, and `fuzz_asset_decoders`), versioned non-PII seed corpora (`fuzz/corpus/`), minimized regressions (`fuzz/regressions/` replayed on every `cargo test --locked --workspace` via `crates/core/engine/tests/fuzz_regressions.rs`), OSS-Fuzz integration files (`fuzz/oss-fuzz/`), and scheduled/manual nightly CI ([fuzz.yml](../../.github/workflows/fuzz.yml)).

## Session Protocol (`--session`) and Error Recovery

The default benchmark length-only protocol remains unchanged for existing benchmark consumers. The persistent session protocol (`--session`, version `1`) replaces the earlier pre-release `v2` naming and adds:

- Versioned `hello` / `hello_ack` handshake and `ping` / `pong` health checks.
- Per-job correlation via `job_id`, supporting `path` (absolute) or `html_base64`, optional `deadline_ms`, `tenant_id`, `idempotency_key`, `deterministic`, and clamped `limits` (including `max_table_cells`).
- Non-blocking backpressure (`status: "rejected"`, `code: "overloaded"`, `retryable: true`) when `in_flight >= --max-in-flight`.
- Active job cancellation (`{"type":"cancel","job_id":"..."}`).
- Per-job error isolation: invalid inputs, strict unsupported features, or delegate crashes return structured `result` errors (`code`, `stage`, `message`, `retryable`) without terminating the worker.

See [worker-protocol.md](worker-protocol.md) for framing details.

## Operations: Observability, Idempotency, and Atomic Publication

- **Sanitized logging & metrics (`pdf-worker --session --log-json --metrics-file PATH --metrics-prometheus-file PATH`):** emits JSON logs to `stderr` with `trace_id`, `span_id`, `job_id`, and hashed `tenant_hash`. `ferrink_worker::observability::sanitize_log_text` delegates to `render_core::security::sanitize_for_log`, redacting `Bearer` tokens, JWTs, query strings, URL userinfo, `data:` payloads, emails, CPFs, SSNs, Luhn-valid payment cards, and HTML/XML content. Metrics export in JSON and Prometheus text formats.
- **Atomic publication, retries & idempotency (`ferrink_worker::ops::JobStore`):** binds `(tenant_id, idempotency_key)` to an immutable SHA-256 `JobSpec` using exclusive lock files (`create_new`), Linux zombie-safe stale-lock recovery, orphan `.tmp` cleanup, `sync_all()`, and atomic `rename()` for both the PDF artifact and `.json` commit manifest. Duplicate deliveries with matching `spec_hash` return `IdempotentHit`; mutated specs return `IdempotencyConflict` with sanitized keys. Retryable failures retry up to `--ops-max-attempts N`.

## Deterministic Binary Mode and Privacy by Design (LGPD/GDPR)

- **Opt-in deterministic mode (`RenderOptions::deterministic = true` / `--deterministic`):** strips volatile `/CreationDate` and `/ModDate` entries, normalizes `/Producer` and `/Creator` to `(Ferrink)` (preserving document-declared `/Title`, `/Author`, `/Subject`, `/Keywords`), assigns PDF resource names (`F0..`, `Im0..`, `GS0..`) in canonical `BTreeMap` key order, embeds deterministic pure-Rust TrueType subsets (`crates/core/engine/src/font_subset.rs`, ISO 32000-1 §9.6.4 `[A-Z]{6}+` prefix derived from SHA-256 of font bytes and retained GIDs), and derives `/ID` from SHA-256 of the PDF body.
- **Privacy by design and offline default:** zero outbound network access or telemetry by default; default engine, CLI, and worker error/log paths redact credentials, URIs, and common PII via `render_core::security::sanitize_for_log` and `sanitize_uri_for_log`.
- **Cross-platform verification:** [determinism.yml](../../.github/workflows/determinism.yml) compares SHA-256 digests of pinned fixtures across Linux (`ubuntu-24.04`), Windows (`windows-latest`), macOS (`macos-latest`), and WebAssembly (`wasm32-wasip1`). Run [`51025106528`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51025106528) verified identical SHA-256 digests across all 4 targets; separate textual/structural/visual fidelity is audited in `tests/evidence/pilot-report.json`.

## Release Controls, SLOs, and Rollout

- **Frozen pilot SLOs:** [release/slo-policy.json](../../release/slo-policy.json) pins valid PDF rate (`>= 0.995`), max error rate (`<= 0.005`), per-class p95 ceilings, resource limits, canary steps (`10%`, `50%`, `100%`), and automatic rollback thresholds.
- **SBOM and provenance (`python -m bench.release`):**
  - `generate-sbom`: generates a CycloneDX 1.5 JSON SBOM from `Cargo.lock`, `requirements.txt`, `rust-toolchain.toml`, and `deny.toml`.
  - `generate-manifest` / `verify-manifest`: binds the `pdf-worker` binary SHA-256, SBOM, `Cargo.lock`, `deny.toml`, `slo-policy.json`, git commit, and `rollback_target` digest, failing closed on any mismatch.
  - `rollout`: runs an audited shadow, canary, and fault-injection automatic rollback exercise against real `pdf-worker --session` subprocesses.
- **Controlled real-corpus pilot (`tools/validation/pilot.py`):** exercises all 6 templates in `tests/corpus/real/catalog.json` plus the 4 deterministic fixtures across shadow, canary (`10%`, `50%`, `100%`), fault-injection rollback (with structural recovery checks), sanitized JSON logs, Prometheus/JSON metrics, PII redaction probes, textual (`pypdf` strict + `pypdfium2`) and structural (`ferrink validate --iso32000 --json` + mandatory `qpdf --check`) validation, plus WeasyPrint 70.0 150 DPI visual comparison (`<= 0.05`, `delta=16`) on the 4 deterministic fixtures. Full real-corpus visual, link, bookmark, image, SVG, and metadata checks live in `tests/real_document_validation.py` (`tests/evidence/real-document-evals.json`).
- **Consolidated M6 evidence and honest scope:** `tests/evidence/resilience-verification.json`, `tests/evidence/pilot-report.json`, and `tests/evidence/resilience-local.json` record CI determinism run [`51025106528`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51025106528), pre-PR `Checks` resilience run [`51025106473`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51025106473), initial fuzzing crash run [`50947471721`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/50947471721) (fixed `data:` UTF-8 char-boundary panic) and post-fix 5/5 green run [`51046253886`](https://github.com/Ferrink-Oficial/ferrink/actions/runs/51046253886), plus the `supervisor.rs` `nix::sys::signal::killpg` fix for Ubuntu 24.04 `procps-ng 4.0.4`. GitHub-hosted Ubuntu 24.04 runners restrict unprivileged user namespaces via AppArmor, so `--require-net-ns` stays off in CI while full `bwrap` network/mount namespace isolation is verified locally in `tests/evidence/resilience-local.json`; `qpdf` and `pypdfium2` are enabled in `.github/workflows/checks.yml`.
- **Optional Azure scenario:** core validation is provider-independent; when an Azure environment exists, workers run in ephemeral credential-free sandboxes with conditional writes and scoped managed identities as documented in [ADR 003](architecture/003-service-and-sdks.md).

## Verification

```bash
cargo test --locked --workspace
cargo build --locked --release -p ferrink-worker -p ferrink-cli
python3 tests/resilience_validation.py --output runs/m6/resilience-local.json --require-net-ns
python3 tools/validation/pilot.py --output /tmp/pilot-report.json
python3 tests/determinism_privacy_validation.py --mode verify-local --output runs/ci/determinism/report.json
```


The historical `tests/evidence/pilot-report.json` remains unchanged. The new pilot requires samples from every latency class and records the actual sampled fraction. With 10 documents and a minimum of 5, the requested 10% step samples 50%, without representing real traffic. `--baseline-worker` permits comparing a different local binary and using it for recovery, with a generated and verified manifest for each binary. Equal hashes indicate a same-binary exercise. Even distinct hashes do not establish deployment, traffic, production isolation or the full M6 gate. Locally generated manifests are not external attestations. Human review and deployment evidence remain pending.

### Compare two local worker builds

Use trusted, clean Linux checkouts. Each build uses an empty Cargo target directory. Retain the printed SHA-256 separately from the worker, SBOM and manifest. Keep both checkouts unchanged through recovery. Distinct binaries require both bundles and pins. The pilot checks the common SLO policy, each checkout commit and its dependencies, then runs private copies. The candidate manifest targets the baseline snapshot. A matching hash establishes local integrity only. This assumes a trusted build host and does not sign or attest a release. The lockfiles are identical for this pair, so the two independently generated SBOMs have the same hash.

```sh
work=$(mktemp -d)
git worktree add --detach "$work/old" 74e42cb43030b79a1889bac5e9df22619e2d7128
git worktree add --detach "$work/new" f541c16f649002ceb03e882cce4ab7ba4862177b
cargo build --locked --release --manifest-path "$work/new/Cargo.toml" -p ferrink-cli
old_pin=$(python tools/validation/pilot.py --build-checkout "$work/old" --build-output "$work/baseline")
new_pin=$(python tools/validation/pilot.py --build-checkout "$work/new" --build-output "$work/candidate")
python tools/validation/pilot.py --baseline-worker "$work/baseline/worker" \
  --baseline-build "$work/baseline" --baseline-build-sha256 "$old_pin" \
  --worker "$work/candidate/worker" --candidate-build "$work/candidate" \
  --candidate-build-sha256 "$new_pin" --cli "$work/new/target/release/ferrink" \
  --seed 42 --output "$work/report.json"
```

The local run passed with identical output for 10 inputs. Samples covered 5, 5 and 10 documents. All 10 injected failures triggered a single rollback and the baseline recovered 10 structurally valid PDFs. The deployment gate remains false. This is shared-host evidence only, outside the dedicated M5 gate.

`tests/evidence/pilot-report-two-builds.json` · Debian 13 x86_64 · 2 vCPU · Rust 1.91.1 · Python 3.12.14 · qpdf 12.2.0 · WeasyPrint 70.0

Local reproduction recorded in `tests/evidence/pilot-report-stratified.json`: `python tools/validation/pilot.py --worker target/debug/pdf-worker --cli target/debug/ferrink --output tests/evidence/pilot-report-stratified.json`. This run lacked `qpdf` and failed overall.

The local candidate manifest includes the hash of the baseline snapshot used for recovery. The pilot verifies the binding, manifest and candidate before and after recovery. This check does not authenticate the origin of the previous binary.
