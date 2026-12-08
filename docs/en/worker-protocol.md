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
