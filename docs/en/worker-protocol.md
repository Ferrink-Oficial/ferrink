# Persistent worker protocol

The benchmark keeps one process per worker. Each request receives one response, in order. This protocol currently targets local benchmarks using corpus files.

1. Write a UTF-8 JSON line to stdin containing the absolute HTML path, e.g. `{"path":"/corpus/invoice.html"}`. A newline is required. The line limit is 16 KiB, including the terminator.
2. The engine resolves assets relative to the file and generates the PDF.
3. Write the decimal byte count, a newline and exactly that many PDF bytes to stdout; flush. The next header follows immediately after the payload. The PDF limit is 256 MiB.
4. Send logs to stderr. Invalid input or rendering failure terminates the worker with an error. EOF between requests ends the session. The benchmark executor applies a timeout.

The Rust worker validates input, response size and PDF delimiters. The `verify` command assesses structural validity and fidelity outside the protocol.

## Exercise the Rust boundary

```bash
cargo build --locked --release -p pdf-worker
python -m pdfbench verify --engine candidate --case table-240 --strict \
  --candidate './target/release/pdf-worker --delegate python -m pdfbench.reference_worker'
```

`--delegate` starts a persistent process using the same protocol. The reference adapter calls WeasyPrint with the benchmark configuration. Measurements include transport and characterize the integration.

Start the native prototype with `pdf-worker --native`. It supports only simple text, as described in the README; it rejects the current corpus because it contains CSS and tables. Once coverage is sufficient, pass that command to `--candidate` to compare it against a reference in the same run.

## Native profiling protocol

Start the native worker with `--native --profile-protocol` to request instrumentation. Requests keep the same shape. A successful response starts with one UTF-8 JSON line (example below), followed by exactly `pdf_bytes` binary bytes. Use the length-only protocol with the default native and delegate modes. The profiler reports stage and text durations in integer nanoseconds. Text time is included in layout time. Failed requests provide no profile. The JSON header is limited to 4,096 bytes including its newline.

```json
{"protocol":"pdfbench-profile-v1","pdf_bytes":123,"stages_ns":{"parsing":1,"normalization":2,"styles":3,"layout":4,"fragmentation":5,"drawing":6,"serialization":7},"text_ns":1,"width_requests":2,"width_cache_hits":1,"width_shapes":1}
```
