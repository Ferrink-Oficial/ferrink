# HTML-to-PDF Benchmark

Linux suite to compare WeasyPrint, Chromium and a candidate engine. The goal is to measure the cost of generating paginated PDFs and track the fidelity of a future Rust port.

## Trusted JavaScript in the worker

Build with `cargo build --locked -p ferrink-worker --features javascript` and start `pdf-worker --native --trusted-javascript /absolute/path/file.html`. The option authorizes only the exact absolute path approved by the operator, with bytes pinned at startup; changed bytes are denied. Other paths remain static. Assets, profile, session and delegation cannot be combined with this option. Both classic and `--job-protocol` modes are supported. Use trusted local files only; use a process supervisor for cancellation.
This diagnostic uses the versioned `scripted-summary` extended fixture in two batches of four attempts per engine and audits every output. The report retains comparator failures. Check `results/results.json` in the new directory. Shared runs do not replace the dedicated M5 gate.

```sh
cargo build --locked --release -p ferrink-worker --features javascript
python tests/worker_dynamic.py target/release/pdf-worker
python -m bench.worker_dynamic runs/trusted-summary
```

## Installation

Requires Python 3.11+, Chromium, Poppler and WeasyPrint native libraries. Example for Debian 13:

```bash
sudo apt-get install python3-venv chromium poppler-utils fonts-dejavu-core \
  libpango-1.0-0 libpangoft2-1.0-0 libharfbuzz-subset0
python3 -m venv .venv
. .venv/bin/activate
python -m pip install -r requirements.txt
python -m bench corpus
```

Chromium comes from the system. To compare machines or commits, pin its version, system libraries, fonts and transitive Python dependencies in the execution environment. Use `--chromium /path/to/binary` to select another installation.

## Running

```bash
# Content, pagination, position and visual difference checks.
python -m bench verify --output runs/fidelity

# Quick run on one core.
python -m bench run --tag quick --cpus 1 --workers 1 --jobs 10 --repeat 1

# Full matrix, with individual documents and a mixed load.
python -m bench run --cpus 2 --workers 1 2 4 --jobs 20 --repeat 3 --mixed

# Sustained mixed load. The per-phase timeout must accommodate the batch.
python -m bench run --tag quick --mixed-only --seconds 30 --workers 1 2 4 --timeout 180

# Profile the Python path, outside performance measurement.
python -m bench profile --case table-240 --case table-1200 --jobs 3

python -m unittest discover -s tests -v
python -m unittest discover -s bench/tests -v
```

`--case`, `--tag` and `--engine` can be repeated. Selection by name and by tag is cumulative between the two filters. Each command writes its results to a new directory under `runs/` by default. See `python -m bench run --help` for available parameters.

## Corpus

| Case | Exercises |
|---|---|
| `invoice` | One-page invoice and 12 identifiable lines |
| `table-240` | 240-row table and repeated headers |
| `table-1200` | Long table with 1,200 rows and variable heights |
| `contract` | Flowing text, sections, orphans and widows |
| `page-breaks` | Explicit page breaks and six chapters |
| `table-spans` | Cells with `rowspan` and `colspan`, plus unbreakable blocks |
| `columns` | Multi-column text |
| `svg` | Vector graphics in SVG |
| `images` | Three embedded JPEGs with deterministic generation |
| `typography` | Accents, fonts, weights and samples in Arabic, Greek and Cyrillic |
| `labels` | 90 fixed-size labels distributed across pages |

Pass `--corpus path` to include real templates. The directory must contain a `manifest.json` and the HTML files. Local resources can live alongside the HTML or in subdirectories. Use relative paths and UTF-8. Manifest example:

```json
{
  "fixtures": [
    {
      "name": "proposal",
      "description": "Commercial proposal",
      "html": "proposal.html",
      "min_pages": 1,
      "max_pages": 3,
      "required_text": ["Total amount"],
      "ordered_ids": ["ROW000001", "ROW000002"],
      "tags": ["proposal"],
      "page_counter": false
    }
  ]
}
```

`repeated_text` requires the snippet on every page. `page_counter` configures the `PAG n / total` footer check and defaults to enabled. The suite uses synthetic HTMLs as reliable inputs. To measure your product, include the most common real documents, the most expensive ones and the font set you ship in production.

## Measurements

- Each matrix cell spawns independent processes. Each Chromium process keeps the browser and one page open. Each WeasyPrint process reuses the font configuration. Each worker processes one PDF at a time.
- The first PDF and warmup precede the synchronized load. The measured batch starts when workers are released and ends when the last worker finishes. `--jobs` and `--seconds` are minimums per worker. In the mixed load, each worker traverses the selected corpus at least once. Each repetition shuffles cell order reproducibly.
- CPU is the difference in CPU time of the process tree during the batch. The report includes throughput, p50/p95/p99 and maximum latencies, average PDF size, warmed memory and sampled peaks of PSS and RSS. PSS pro-rates shared pages. RSS may count them more than once. Peaks faster than the sampling interval can be missed. For production sizing, also measure `memory.peak` in a dedicated cgroup.
- Time to first PDF includes starting the worker and its engine. It is measured with the system environment already warm and may benefit from OS cache. Batch latency measures ongoing generation. A production queue may add wait time.
- Chromium receives HTML from a locally intercepted route via Playwright. WeasyPrint receives the already-read HTML and uses the original location as the base for resources. Measurement includes the integration calls of each engine. During the load, PDFs stay in memory unless `--audit` is enabled (which writes them during the batch and validates them afterward). Verification writes PDFs and runs outside the timer.
- `results.json` contains per-repetition results, versions, affinity, visible quotas and HTML hashes. `results.csv` supports external analysis and `summary.md` summarizes medians. To estimate p99 with few samples, enlarge the batch. The `.prof` profile includes instrumentation overhead and is used to locate bottlenecks inside WeasyPrint.

### Cost

`USD/1,000 = 1,000 × (allocated vCPU × CPU rate/s + allocated GiB × RAM rate/s) ÷ PDFs/s`

Default rates are illustrative. Use `--cpu-rate`, `--memory-rate`, `--vcpus` and `--memory-gib` to reflect the provider and instance size. To compare configurations with different allocated RAM, run each engine with its own parameters. First compare with equal allocations to isolate the effect of throughput. The projection covers active processing. Add idle, startup, queue and storage costs in an operational projection.

## Fidelity

`verify` saves each engine's PDF and generates `fidelity.json`. It checks text presence, ID ordering, repeated headers and page count against the manifest. Comparison uses WeasyPrint as the reference by default. The report shows per-page text equality, page size, coverage and p95 displacement of word coordinates, as well as the largest fraction of changed pixels on a page. Images are compared at 72 DPI by default. `--pixel-delta` sets the per-pixel color difference ignored.

Run `verify --strict --evidence` to retain engine and corpus fingerprints. Failed or timed-out fixtures stay in the report alongside successful outputs. Strict verification requires applicable metrics and matches all extracted word positions by default. Adjust `--min-word-coverage` only through the predeclared criteria.

For Chromium, differences from the reference serve as diagnostics. To validate the port, use `--strict` with explicit tolerances for position and image. `--dpi 0` skips the raster step. The result also includes semantic errors, which cause the command to exit with a non-zero code.

## Connecting a candidate

The [worker protocol](worker-protocol.md) documents the format accepted by `--candidate` and the commands for testing against the WeasyPrint reference.

## Initial results

The [baseline](../../bench/baseline/README.md) records the full run in the development environment, with measurement CSV and JSON files.

## Native table measurements

With the pinned Python dependencies installed, run the isolated benchmark below. It measures the 12-, 240-, 1,200-, and 2,400-row tables in 15 paired rounds with a fixed shuffle seed. The report retains each attempt, its audit status, native stage times, layout text time and width measurement counts, and WeasyPrint total render time. Text time is part of layout and excludes page margin text. Each PDF is checked in pypdf and PDFium outside the timed interval. The timer includes input loading and excludes process startup and PDF file writes. These results are diagnostics for this host and require separate visual fidelity and controlled load evidence for a performance claim.

Install GNU time at `/usr/bin/time`. Its separate measurements cover CPU and peak RSS for the whole process, including startup and writing. The report includes p50, p95, p99 and IQR. Treat tail percentiles from small samples as diagnostics.

```sh
cargo build --locked --release -p render-core --example profile_render
python tests/table_benchmark.py --output runs/tables/table-benchmark.json
```

The isolated table sample shows lower serial latency on the measured host. Production comparisons still need cold and warm workers, concurrent loads, peak memory across the worker pool, and cost per valid PDF on a controlled Linux host. Expand the workload with dense text, mixed scripts, media and modern CSS as native coverage grows. Keep unsupported inputs and failures visible in the report.

Use WeasyPrint’s versioned API reference as a model for documenting render options and stability. Follow Vivliostyle’s separation of runnable tutorials and CSS support to make it easier to identify which templates can render natively. [WeasyPrint API](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html) · [Vivliostyle documentation](https://vivliostyle.org/documents/)

Use `run --audit` to save timed worker outputs and audit their page counts and text after each batch with pypdf and PDFium. Batch throughput includes saving the artifacts. Use `valid_pdf_per_s` and `modeled_usd_per_1000_valid` for audited results. When a run includes `--audit` or batch errors, `summary.md` reports both `PDF/s` and `Valid PDF/s` alongside `Audit Failures` and `Batch Errors`.

Generate the optional workloads with `corpus --extended`. They add a 10,000-row table, 50 chapters of dense text, a Grid/Flex layout and mixed scripts. The report retains failed batches and continues the matrix. Audited PDF reports separate stored font, image and page-content streams from other reachable streams and the file remainder. The remainder includes PDF syntax and cross-reference data.

Add `--real-catalog tests/corpus/real/catalog.json` to the corpus command to include the catalog’s hash-checked documents and assets. Set the native worker’s `--allow-asset-dir` to the imported `real` directory when running those fixtures. An extended corpus contains `scripted-summary`, which requires JavaScript execution to produce its expected text.

## Open workloads and paired comparison

The first command captures an exploratory Poisson workload. `--jobs` is the total number of scheduled arrivals per batch in open mode. Use `--arrival-pattern burst` for simultaneous arrivals or `--arrival-pattern ramp` for increasing load, with `--arrival-rate` in arrivals/s² for the ramp. `--warmup 0` skips additional warmups after the measured first PDF. Vary rates, worker counts and job counts to explore saturation and sustained load. The report retains arrival, queue and service data, render failures, phase timeouts and jobs that never arrived before the timeout. Open-load end-to-end latency percentiles use completed successful renders. Cgroup memory fields describe the visible cgroup when its metrics are available. Its peak can include other workloads or previous batches. Closed loads retain observed jobs on batch timeout. Their attempt count is a lower bound and the batch remains failed.

The `cgroup_cpu_s` field is the CPU delta for the visible accounting cgroup, including any other processes in that scope. The sampled worker process-tree estimate is reported separately. Use an isolated accounting group for campaign measurements.

Run with `--temperature cold` to include worker and renderer startup in the measured batch. Cold jobs use fresh processes and skip preliminary renders. The system cache can already be warm.

Use `--native-stage-timings` with `--candidate "./target/release/pdf-worker --native --profile-protocol"` to retain a `native_profile` for each measured native render. References and failed or timed-out renders have no profile. Instrumentation can change measured performance. Keep instrumented runs separate from acceptance comparisons.

Pass `--fallback-engine` (and `--fallback-candidate` when falling back to a candidate worker) to record per-job fallback usage (`fallback`, `fallback_engine`, `primary_error`) and batch `fallbacks` counts without excluding fallback attempts or costs from denominators. Full post-run audits (`--audit`) record `mode: "full"` and `sampling_rule: "100% of attempted jobs"`.

```sh
cargo build --locked --release -p ferrink-worker
python -m bench run --case invoice --engine candidate --engine weasyprint --engine chromium \
  --candidate './target/release/pdf-worker --native' --workers 1 2 --jobs 8 --repeat 2 \
  --arrival-rate 8 --audit --output runs/open-invoice
python -m bench compare ledger.json --seed 31 --resamples 10000 --confidence .95 \
  --output runs/paired-comparison
```

To freeze a run before collecting timings, pass `--write-plan plan.json` with the intended `run` flags. Execute the same command with `--plan plan.json` in its place. The plan pins the selected workload, batch order, corpus and tool fingerprints, and visible allocation limits. The run records the plan hash and rejects drift. Keep the plan outside the corpus directory. The plan does not verify runner isolation or replace the fidelity and cost evidence.

For a frozen run, use `python -m bench ledger runs/open-invoice/results.json costs.json coverage.json --output ledger.json` to derive the ledger, including missing batches. Supply a cost array keyed by `case`, `engine`, `workers` and `repeat`, and a case-to-engine coverage map. Supply charges explicitly for every batch used in a comparison.

For evidence-bound coverage, add `--fidelity-contract contract.json` when freezing and running the plan. The JSON array declares each report’s `id`, `reference`, `fixtures` (name to corpus-relative path), `engines`, `options` (`strict`, `dpi`, `pixel_delta`, `max_displacement_pt`, `max_pixel_fraction`) and `min_word_coverage`. Give `ledger` a `--fidelity-report ID=PATH` for each report in place of the manual coverage file. The campaign checks the retained evidence against the plan again. Missing or mismatched records leave coverage unknown.

Use `--cost-policy rates.json` when freezing and running the plan to predeclare a common currency and six rates. Each rate has an `amount` and `unit` under `rates`. Then pass `ledger --usage` and provide batch records with `usage` entries giving a `quantity` and matching `unit` for each component. The campaign recalculates the charges from retained quantities. Supply quantities for every component, including components with zero rates.

For multiple frozen workloads, pass a campaign JSON file and the matching ledgers to `python -m bench campaign campaign.json ledger-a.json ledger-b.json --output runs/campaign`. Declare `candidate`, `reference`, `seed`, `resamples`, `confidence` and `scenarios` before timing. Each scenario supplies `id`, `class`, positive `weight`, `case`, `workers` and its complete frozen `plan`. Prepare a campaign per reference. Include every planned case and worker count. The report gives scenario, class and aggregate intervals from paired repetitions sampled within each scenario. It applies weights to each engine’s scenario cost per valid PDF and mean repetition p95 before dividing. Missing or instrumented evidence leaves the aggregate inconclusive.

To retain both reference comparisons and select the lowest observed weighted cost on one frozen population, replace `reference` with a `references` array in the campaign manifest and use `python -m bench select-reference campaign.json ledger-a.json ledger-b.json --output runs/references`. Unknown compatibility leaves selection inconclusive. Matching strict evidence checks available font inventories and Poppler binaries against the plan.

Run `python -m bench readiness campaign.json ledger.json --output runs/readiness` to inventory planned and observed workload dimensions. Use scenario `workload_classes` for declared populations and `readiness_claims` for declared saturation or sustained loads. Claims require independent evidence.

Use `python -m bench archive runs/campaign --output runs/campaign-index.json` to write an external SHA-256 index of an evidence directory, and `python -m bench archive runs/campaign --verify runs/campaign-index.json` to verify its file bytes and directory entries against post-indexing changes.

For the second command, supply a JSON ledger with `records` and `coverage`. Each record has `case`, `workers`, `repeat`, `engine`, `attempts`, `audited`, `valid`, `p95_ms`, and `costs`. Use `batch_error` for a failed batch. Costs are monetary amounts in one currency and require `startup`, `idle`, `queue`, `processing`, `storage` and `other`. Allocate charges once, including charges for failed attempts. Use the same load, resource policy and latency definition within each ledger. Set `coverage[case][engine]` to true only with fidelity evidence, false for incompatible inputs or null when unknown.

The report compares each reference independently using paired percentile bootstrap intervals for the ratio of pooled cost per valid PDF and the ratio of mean repetition p95. Keep the ledger, raw results, fidelity reports and predeclared parameters. The comparison does not grant milestone approval. A dedicated runner, frozen workload matrix and fidelity evidence for every included document are required by the [validation contract](roadmap/validation.md).

### WPT print reftests

Run the pinned Web Platform Tests (WPT) print reftests (`tests/wpt/manifest.json`) page by page against PDFium with `python -m bench wpt --manifest tests/wpt/manifest.json --engine weasyprint --engine candidate --candidate "./target/release/pdf-worker --native"`. The runner classifies each test as `pass`, `visual_diff`, `unsupported`, or `error` in `wpt-results.json` and `summary.md`, keeping unsupported features distinct from visual regressions. [WPT print reftests](https://web-platform-tests.org/writing-tests/print-reftests.html)

The versioned `tests/fixtures/dynamic/scripted-summary.html` exercises an event, a promise and a DOM text mutation. Generate it with `python -m bench corpus --extended`; its expected text and page count are included in the extended manifest. Chromium is a **delegated reference**, not the native engine. The benchmark uses a fresh browser context per render, blocks service workers and WebSockets, routes HTTP(S) requests to the fixture directory only, waits for load and fonts with 30-second limits, and reports uncaught page exceptions. This is a harness for trusted fixtures, not a security sandbox: it does not constrain every browser network API, CPU, memory, or PDF generation time. External process timeouts still apply. The native worker can execute opt-in JavaScript only for an authorized trusted local file; see [usage](usage.md). Timers, modules, async readiness, network policy, resource quotas and a virtual clock remain open; this case alone does not satisfy M8 or the full M5 performance gate.
