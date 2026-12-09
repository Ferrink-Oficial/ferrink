# Validation contract

## Evidence and determinism

- Each feature has minimal positive and negative cases, boundaries, interactions with other features and reproducible regression tests. Each fixture records input, assets and hashes, fonts/licenses, configuration, engine version, reference, expected output and command. Personal data never enters the corpus.
- Micro tests: minimal input, exact result in AST, computed style, geometry in fixed units, display list or PDF structure. A case that intentionally removes or alters the expected result must fail. Property tests use fixed seeds and record seeds and inputs on failure; continuous fuzzing preserves minimized reproductions.
- Macro tests: a real worker processes complete documents and multiple jobs; independent PDF readers verify structure, text, pages, metadata and links. Pixel/geometry differences are measured against a versioned reference and in critical regions; inspect images when necessary. Order, exact count and bookmark integrity are verified independently of visual comparison.
- Pin locale, timezone, clock, seeds, fonts, assets, library versions, rasterizer, DPI, print options and environment. Whenever possible, compare output without volatile metadata; binary difference does not replace semantic validation. Forbid external network access in deterministic fixtures; use a controlled local server in network tests.
- Define before execution the reference, population, critical zones, difference limits, minimum word coverage, geometry, color and antialiasing policy per fixture and version. A missing metric, NaN, unmatched word or tool that did not execute does not imply success. Record artifacts, command, hashes, logs and environment for reproduction. Changing a reference requires review, not blind snapshot updates.
- Behavioral determinism means the same semantic output and validation result under pinned conditions. Timing, scheduling and rasterization can vary: benchmarks use a pre-defined statistical design, not exact duration equality. Isolation tests verify invariants, not unpredictable ordering between processes.

## CI and evals

- PR: formatting, lint, unit and integration tests, negative cases, license checks, security and reduced corpus, including at least one native document per completed feature. Every failure must block the applicable gate.
- Full corpus in separate CI: relevant web standards, synthetic and anonymized real documents, regressions, semantics, raster and structure. Publish PDFs, reports and diffs with appropriate retention; sensitive data never goes into public artifacts.
- Evals record the matrix feature × fixture × engine × version × result × evidence and criteria pinned before the run. Partial coverage, error, not applicable and not executed are distinct states. A feature is only supported when all declared behaviors and expected interactions pass, including adversarial examples.
- Shared-runner CI detects functional regressions and generates performance diagnostics; the performance gate requires a dedicated, controlled machine. Simulate defective tests and missing references to verify that gates fail closed.

## Benchmarking protocol

Before the run, version the corpus, mix, weights, targets and hypotheses; pin hardware, quotas, system, versions, fonts, cache, resource policy, parallelism, rates and configuration. Compare engines only where the same documents and fidelity requirements are satisfied; also publish coverage differences and results for each reference. Comparisons of isolated processing and end-to-end processing are kept separate.

Account for all attempts, structurally and semantically valid successes, failures, timeouts, retries, fallbacks and associated costs. Audit the validity of outputs identified by job outside the timed path, without excluding failures from the denominator. Measure arrival, queue, start and end latency, p50/p95/p99, useful throughput, CPU, cgroup memory, PDF size and cost including idle, startup, queue, storage and allocated resources. Record whether the audit was full or sampled and its rule; for the performance and scale quantitative gate, audit 100% of outputs counted as valid.

Run closed and open loads, ramps, bursts, saturation, concurrency, cold/warm and sustained runs; include invoices, long tables, images, real documents, JavaScript and the published mix. Run paired repetitions in randomized order with a seed and pre-defined confidence intervals; archive raw data and failures. Do not select only the best run. Regressions and variability are reported by class as well as in the weighted aggregate.

performance and scale requires at least a 20% cost reduction per thousand valid PDFs against the lowest-cost compatible reference, with p95 no worse and fidelity approved. The statistical rule, rates, allocations and population must be frozen before the test; the upper bound of the confidence interval of the cost ratio must be at or below 0.8 and that of the p95 ratio at or below 1.0. If the evidence does not support that conclusion, the milestone remains open. Superior performance across all scenarios cannot be inferred from this result.
