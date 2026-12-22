# Quality and release

## Configured gates

| Workflow | Runs | Gate and output |
|---|---|---|
| [Checks](../../.github/workflows/checks.yml) | PR and push to `main` | Formatting, Clippy, Rust/Python tests, two-reader independent native PDF gate (`tests/native_pdf_validation.py` with `pypdf`, `pypdfium2`, and Poppler), `invoice` differential gate against WeasyPrint (`tests/fidelity/invoice.py` with `tests/invoice_thresholds.json`), M6 resilience/isolation/session/release gate (`tests/resilience_validation.py`), ISO 32000 structural gate (`tests/iso32000_validation.py` with qpdf), dependency policy and strict differential test through the Rust binary with WeasyPrint as delegate. The fidelity, resilience, and ISO 32000 reports are saved as artifacts. |
| [Benchmark corpus](../../.github/workflows/benchmark.yml) | Scheduled or manual | Semantic verification of the full corpus in WeasyPrint and Chromium and strict comparison through the Rust worker. Publishes mixed-load metrics and visual differences. |
| [Fuzzing](../../.github/workflows/fuzz.yml) | Weekly scheduled or manual | Time-boxed `cargo-fuzz` runs on nightly Rust across all 5 targets (`fuzz_html_render`, `fuzz_css_styles`, `fuzz_svg_vector`, `fuzz_table_pagination`, `fuzz_asset_decoders`) with dictionaries and seed corpora. |
| [Cross-platform determinism](../../.github/workflows/determinism.yml) | PR, push to `main` (ignoring docs-only changes), or manual | Emits deterministic PDFs on `ubuntu-24.04`, `windows-latest`, `macos-15`, and `wasm32-wasip1` (`wasmtime`) and verifies byte-for-byte SHA-256 parity across all targets. |

The strict PR test compares the reference output to the output transferred through the worker. Timings on shared runners are diagnostic. Use a dedicated runner with fixed CPU, memory, fonts and versions to assess time and cost regressions.

## Worker memory regression

On Linux, build the release worker and run `python3 tools/validation/worker_memory.py --output runs/worker-memory/results.json`. After 50 warmup jobs, it checks 3,000 sequential jobs in one `--job-protocol` process: a real corpus letter with authorized assets, unsupported CSS, and a missing file. Every response is checked; successful PDFs must have identical bytes. It records post-job RSS and kernel peak RSS. The predefined limits are 256 MiB peak RSS and no more than 32 MiB growth between the maxima of the first and last 1,000 measured jobs. The JSON records every measured sample and errors. This is a Linux regression for that workload, not an enforced resource limit, a peak-memory measurement for other processes, or proof for arbitrary inputs. Timeout and missing measurements fail the check.


## Native engine promotion gates

- **Fidelity.** Approve each template version. Check text, pagination, headers, order and geometry. Apply visual difference limits chosen for that template. Verify that unsupported features produce diagnostics. When PDF/A or PDF/UA is part of the contract, include validators for the required profile.
- **Resilience.** Fuzz invalid HTML/CSS/assets and test duplicates, timeouts, process termination and failure after writing. For Azure integration, verify conditional writes and managed identity without access beyond the worker's resources.
- **Performance.** Compare with the lowest-cost compatible engine. Run short, long, mixed and burst workloads. Measure end-to-end p95, container peak memory, first runs, failures and fallback. The initial target is a 20% reduction in cost per thousand valid PDFs without worsening p95. Recalibrate using real templates and traffic.
- **Release.** Publish images by digest with an SBOM. Exercise the candidate in shadow mode, release by template version and canary, and retain the last approved engine for rollback. Azure CD activation depends on the target subscription, identities, registry and environment.

Current automation creates validation artifacts. Image publication and traffic switching enter the pipeline once an approved native worker and target infrastructure exist.

Run `python tests/fidelity/table.py --output runs/ci/tables` after building the release worker to check `table-240` and `table-1200` with pypdf and PDFium. The check verifies cell text, row order and counts, repeated headers, page counters, embedded fonts, and repeatability across interleaved worker jobs. It saves the PDFs and a JSON report. Run `python tests/table_fidelity.py --output runs/ci/table-fidelity` for per-page geometry, pixel comparisons and checks of headers, rows, break regions and footers against WeasyPrint. Thresholds are pinned in `tests/table_thresholds.json`. The semantic check verifies that the original `page-breaks` fixture has exactly six pages, each with its chapter heading and correct footer.
