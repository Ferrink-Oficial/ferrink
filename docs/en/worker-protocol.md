# Persistent worker protocol

The benchmark keeps one process per worker. Each request receives one response, in order. This protocol currently targets local benchmarks using corpus files.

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

When the diagnostics would exceed the header limit, the response omits all diagnostics and includes `"diagnostics_truncated":true`; clients must treat the diagnostics as incomplete. Oversized input frames are drained without retaining the entire line.

Error messages longer than 4,096 UTF-8 bytes are shortened at a character boundary and include `"message_truncated":true` inside `error`.
