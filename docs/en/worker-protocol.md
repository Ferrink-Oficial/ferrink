# Persistent worker protocol

The default length-only benchmark protocol keeps one process per worker. Each request receives one response, in order. This protocol currently targets local benchmarks using corpus files.

1. Write a UTF-8 JSON line to stdin containing the absolute HTML path, e.g. `{"path":"/corpus/invoice.html"}`. A newline is required. The line limit is 16 KiB, including the terminator.
2. The engine resolves assets relative to the file and generates the PDF.
3. Write the decimal byte count, a newline and exactly that many PDF bytes to stdout; flush. The next header follows immediately after the payload. The PDF limit is 256 MiB.
4. Send logs to stderr. Invalid input or rendering failure terminates the worker with an error. EOF between requests ends the session. The benchmark executor applies a timeout.

The Rust worker validates input, response size and PDF delimiters. The `verify` command assesses structural validity and fidelity outside the protocol.

## Exercise the Rust boundary

```bash
cargo build --locked --release -p ferrink-worker
python -m bench verify --engine candidate --case table-240 --strict \
  --candidate './target/release/pdf-worker --delegate python -m bench.reference_worker'
```

`--delegate` starts a persistent process using the same protocol. The reference adapter calls WeasyPrint with the benchmark configuration. Measurements include transport and characterize the integration.

Start the native engine with `pdf-worker --native`. It supports a documented subset of HTML and CSS, including tables; unsupported layout features are rejected in strict mode. Pass that command to `--candidate` for a comparison against a reference, subject to the benchmark validation contract.

## Native profiling protocol

Start the native worker with `--native --profile-protocol` to request instrumentation. Requests keep the same shape. A successful response starts with one UTF-8 JSON line (example below), followed by exactly `pdf_bytes` binary bytes. Use the length-only protocol with the default native and delegate modes. The profiler reports stage and text durations in integer nanoseconds. Text time is included in layout time. Failed requests provide no profile. The JSON header is limited to 4,096 bytes including its newline.

```json
{"protocol":"pdfbench-profile-v1","pdf_bytes":123,"stages_ns":{"parsing":1,"normalization":2,"styles":3,"layout":4,"fragmentation":5,"drawing":6,"serialization":7},"text_ns":1,"width_requests":2,"width_cache_hits":1,"width_shapes":1}
```

## Session protocol (`--session`)

The default benchmark length-only protocol remains unchanged for existing benchmark consumers. Start the persistent session protocol (`version: 1`) with:

```bash
pdf-worker --session --native [--allow-asset-dir DIR] [--max-in-flight N] [--max-request-bytes N] [--max-pdf-bytes N] [--deadline-ms N] [--log-json] [--deterministic] [--metrics-file PATH] [--metrics-prometheus-file PATH] [--ops-store DIR] [--ops-max-attempts N]
pdf-worker --session [session options] --delegate PROGRAM [ARG ...]
```

(When using `--delegate`, place session options before `--delegate` because `--delegate` forwards all trailing arguments to the child process.)

1. **Requests (UTF-8 JSON lines on stdin):**
   - `{"type":"hello","version":1,"client":"..."}` -> `{"type":"hello_ack","version":1,...}`
   - `{"type":"ping","id":"..."}` -> `{"type":"pong","id":"..."}`
   - `{"type":"render","job_id":"...","path":"/abs/file.html"}` (or `"html_base64":"..."`, optional `deadline_ms`, `tenant_id`, `idempotency_key` used when `--ops-store DIR` is enabled, `deterministic` boolean override, and `limits` overrides: `max_pages`, `max_glyphs`, `max_input_bytes`, `max_pdf_bytes`, `max_table_cells`, `deadline_ms`)
   - `{"type":"cancel","job_id":"..."}`
   - `{"type":"shutdown"}` (or clean EOF between requests drains in-flight jobs and exits `0`)
2. **Responses (UTF-8 JSON line on stdout, followed immediately by `pdf_bytes` binary bytes when `status == "ok"`):**
   - `status`: `"ok"`, `"error"`, `"cancelled"`, or `"rejected"` (backpressure when `in_flight >= --max-in-flight`).
   - Per-job errors return structured `{ "code", "stage", "message", "retryable" }` without terminating the worker; delegate failures respawn a fresh delegate for subsequent jobs.
   - Fatal framing errors (invalid JSON, oversized request, unsupported version) emit `{"type":"protocol_error",...}` and exit with failure.

## Resilient per-job protocol (`ferrink-job-v1`)

Start the native worker with `--native --job-protocol` (optionally combined with `--allow-asset-dir DIR`) for non-terminating per-job error recovery. Each request is a UTF-8 JSON line up to 16 KiB:

```json
{"id":"job-1","path":"/abs/path/invoice.html","mode":"strict"}
```

`mode` accepts `"strict"` (default) or `"compatible"`. Each response writes one bounded JSON header line (up to 64 KiB) followed by `pdf_bytes` raw PDF bytes (`0` bytes when `"status":"error"`), keeping the worker session alive across malformed JSON frames, relative paths, missing files, strict-mode `UnsupportedFeature` errors, and cooperative limit breaches:

```json
{"protocol":"ferrink-job-v1","id":"job-1","status":"ok","pdf_bytes":12345,"diagnostics":[]}
{"protocol":"ferrink-job-v1","id":"job-2","status":"error","pdf_bytes":0,"diagnostics":[],"error":{"code":"unsupported_feature","stage":"styles","message":"..."}}
```

When the diagnostics would exceed the header limit, the response omits all diagnostics and includes `"diagnostics_truncated":true`; clients must treat the diagnostics as incomplete. Oversized input frames are drained through the next newline without retaining the entire line; the response is sent after the drain. An unterminated final frame receives an error at EOF and ends the session. Invalid JSON and oversized frames have no recoverable ID. I/O failures and process termination are not per-job errors; this job protocol provides no cancellation or externally enforced deadlines.

Error messages longer than 4,096 UTF-8 bytes are shortened at a character boundary and include `"message_truncated":true` inside `error`.

### Operational limits and idempotency

A fatal framing error is emitted after accepted jobs drain, making it the final frame. Cancellation and deadline checks are cooperative at native pipeline stage boundaries (including layout and pagination loops). For a delegated job they interrupt and reap the direct child while waiting for its response. On Unix the worker also signals its process group while the leader is alive; detached descendants and hard resource isolation require an external sandbox/supervisor.

With `--ops-store`, the session fingerprint includes input bytes, input identity, effective limits, `deterministic` mode, and backend type and configuration (authorized directory or delegate program and arguments); native file inputs are rendered from the captured bytes. Anonymous and explicitly named tenants use separate namespaces. The `session-v1` namespace isolates records cleanly; retryable errors retry up to `--ops-max-attempts N` (default `1`). For authorized local assets or delegated rendering, cache hits rerender and compare the PDF before returning it. This can cost as much as a fresh render and cannot detect resource changes that produce identical output; delegate file reads and delegate side effects are not atomically snapshotted.
