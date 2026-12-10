# Resilience and Production Integration

**English** · [Português (Brasil)](../resilience-production.md) · [Español](../es/resilience-production.md)

This guide describes the M6 security, isolation, limits, Protocol v2, operations, and release controls implemented in `render-core`, `pdf-worker`, and `bench/release.py`.

## Threat Model and Isolation

- **Deny-by-default external resources:** `RenderOptions::default()` uses `DenyAllResolver`, blocking network (`http://`, `https://`, `ftp://`) and arbitrary disk reads.
- **URL and SSRF policy (`render_core::security`):** `UrlSecurityPolicy` (`DenyAll` by default, or `RestrictedHttp`) blocks loopback (`127.0.0.0/8`, `::1`), RFC 1918 private ranges, link-local and cloud metadata (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), unspecified/multicast/reserved ranges, IPv4-mapped IPv6 (`::ffff:0:0/96`), obfuscated numeric hosts (decimal, hex, octal, short forms), userinfo tricks (`user@host`), redirect downgrades/overflows, and DNS rebinding.
- **Authorized local files (`AuthorizedFileResolver`):** rejects null bytes, backslashes, percent-encoded traversal (`%2e`, `%2f`, `%5c`, `%00`), `..` parent components, remote `file://host/...` authorities, symlinks escaping `base_dir`, and non-regular files.
- **Tenant/job cache isolation:** setting `RenderOptions.tenant_id` or calling `Engine::render_isolated` isolates `AssetCache` entries per job/tenant so decoded images and fonts are never shared across tenants.
- **OS sandbox (`pdf-worker --sandbox`):** scrubs the environment (`env_clear()`), isolates a `0700` per-job `TMPDIR`, applies `prlimit` (`--cpu`, `--as`, `--fsize`, `--nofile`, `--core=0`) and `setpriv --no-new-privs`, and enables network/mount namespaces via `bwrap --unshare-net` (or `unshare -r -n` fallback). Pass `--require-net-ns` to fail closed if kernel unprivileged user namespaces are unavailable.

`--require-net-ns` requires network isolation, not a mount namespace. The `unshare` fallback does not isolate the filesystem; the report records whether the `bwrap` mount-isolation check actually ran. Sandbox stdin is bounded to 32 MiB before the child starts; the wall-clock timeout covers both input buffering and child execution.

## Resource Limits and Cooperative Cancellation

Every render enforces `RenderLimits` (`max_input_bytes`, `max_dom_nodes`, `max_dom_depth`, `max_css_bytes`, `max_pages`, `max_glyphs`, `max_pdf_bytes`, `max_resource_bytes`, `max_image_pixels`, `max_decoded_image_bytes`, `max_images`, `max_fonts`, `max_svg_nodes`, and `deadline_ms`), including SVG `<use>` expansion bounds and PNG decompression-bomb checks. `CancelToken` propagates cooperative cancellation and deadlines across all 8 pipeline stages (`ErrorCode::Cancelled` and `ErrorCode::DeadlineExceeded`).

External wall-clock deadlines are enforced by `pdf-worker --sandbox --wall-timeout-ms N`, which kills (`SIGKILL`) and reaps hung or overloaded worker processes without affecting subsequent jobs.

## Protocol v2 and Error Recovery

Protocol v1 (`--protocol v1`, default) remains unchanged for existing benchmark consumers. Protocol v2 (`--protocol v2`) adds:

- Versioned `hello` / `hello_ack` handshake and `ping` / `pong` health checks.
- Per-job correlation via `job_id`, supporting `path` (absolute) or `html_base64`, optional `deadline_ms`, `tenant_id`, `idempotency_key`, and clamped `limits`.
- Non-blocking backpressure (`status: "rejected"`, `code: "overloaded"`, `retryable: true`) when `in_flight >= --max-in-flight`.
- Active job cancellation (`{"type":"cancel","job_id":"..."}`).
- Per-job error isolation: invalid inputs, strict unsupported features, or delegate crashes return structured `result` errors (`code`, `stage`, `message`, `retryable`) without terminating the worker.

See [worker-protocol.md](worker-protocol.md) for framing details.

## Operations: Observability, Idempotency, and Atomic Publication

- **Sanitized logging & metrics (`pdf-worker --log-json --metrics-file PATH`):** emits JSON logs to `stderr` with `trace_id`, `span_id`, `job_id`, and hashed `tenant_hash`. `sanitize_log_text` redacts `Bearer` tokens, query strings, credentials, and HTML/XML content. Metrics export in JSON and Prometheus text formats.
- **Atomic publication & idempotency (`ferrink_worker::ops::JobStore`):** binds `(tenant_id, idempotency_key)` to an immutable SHA-256 `JobSpec` using exclusive lock files (`create_new`), `sync_all()`, and atomic `rename()` for both the PDF artifact and `.json` commit manifest. Duplicate deliveries with matching `spec_hash` return `IdempotentHit`; mutated specs return `IdempotencyConflict`. Retryable failures retry up to `max_attempts`.

## Release Controls, SLOs, and Rollout

- **Frozen pilot SLOs:** [release/slo-policy.json](../../release/slo-policy.json) pins valid PDF rate (`>= 0.995`), max error rate (`<= 0.005`), per-class p95 ceilings, resource limits, canary steps (`10%`, `50%`, `100%`), and automatic rollback thresholds.
- **SBOM and provenance (`python -m bench.release`):**
  - `generate-sbom`: generates a CycloneDX 1.5 JSON SBOM from `Cargo.lock`, `requirements.txt`, `rust-toolchain.toml`, and `deny.toml`.
  - `generate-manifest` / `verify-manifest`: binds the `pdf-worker` binary SHA-256, SBOM, `Cargo.lock`, `deny.toml`, `slo-policy.json`, git commit, and `rollback_target` digest, failing closed on any mismatch.
  - `rollout`: runs an audited shadow, canary, and fault-injection automatic rollback exercise against real `pdf-worker` subprocesses.
- **Optional Azure scenario:** core validation is provider-independent; when an Azure environment exists, workers run in ephemeral credential-free sandboxes with conditional writes and scoped managed identities as documented in [ADR 003](architecture/003-service-and-sdks.md).

## Verification

```bash
cargo test --locked --workspace
cargo build --locked --release -p ferrink-worker
python tests/resilience_validation.py --output runs/ci/resilience/report.json --require-net-ns
```
