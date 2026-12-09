# real documents through PDF profiles: documents, performance, production and PDF

Items are mandatory and follow the [validation contract](validation.md). Values not yet defined must be approved and versioned before execution; their absence keeps the item open.

## Real-document capabilities

**Goal:** render the corpus document and media cases and representative real templates with specified behavior.

- [x] **Images and assets:** PNG, JPEG, transparency, dimensions, aspect ratio, fonts and relative paths; content-addressed cache and resolution policy. **Micro:** dimensions, corruption, limits and missing resources; **macro:** `images` and fixtures with local assets pass visual comparison, links and limits, without unauthorized access.
- [x] **SVG:** shapes, paths, transforms, text, clipping, gradients and fonts per conformance fixtures. **Micro:** geometry and properties of each primitive; **macro:** `svg` and cases with combinations, borders and breaks pass raster comparison and vector content verification where required.
- [x] **Document text and layout:** long paragraphs, lists, sections, alignment, orphans/widows, unbreakable blocks, explicit breaks, columns, labels and tables with `rowspan`/`colspan`. **Micro:** minimal cases per rule and boundary interactions; **macro:** `contract`, `page-breaks`, `table-spans`, `columns` and `labels` pass without loss, with expected pages, geometry and text.
- [ ] **Typography and navigation:** families, weights, italics, internal/external links, bookmarks and metadata; preserved semantics. **Micro:** selection/fallback and destinations; **macro:** `typography` for declared features and navigation documents are extracted and opened in independent readers. Complex bidi must satisfy web compatibility. *(Status: families, weights, native/oblique italics, `typography_ltr`, `#id`/`https://`/`http://`/`mailto:` links, `/Outlines` bookmarks and `/Info` metadata are implemented and pass `tests/real_document_validation.py`; complex Arabic RTL in unmodified `typography` stays strict-rejected (`bidi-rtl-unsupported`) pending web-compatibility bidi support.)*
- [x] **Real corpus and coverage:** version a non-empty catalog of anonymized templates, fonts, resources, expectations and tolerances, covering short, long and graphical documents. **Micro:** negative cases per feature; **macro:** each template passes gates; publish compliance matrix and pending cases. Documenting selection alone does not complete this item. (`corpus/real/catalog.json`, `tests/real_document_thresholds.json`, `tests/real_document_validation.py`, [compatibility matrix](../compatibility.md).)

**Completion:** all cited items and fixtures pass, including required text components; coverage matrix and reports are published. Where the `typography` fixture requires bidi, its full approval depends on web compatibility and cannot be declared beforehand.

## Performance and scale

**Goal:** prove advantage for a defined population without sacrificing correctness.

- [x] **Instrumentation:** identify job, attempts, errors, fallback, phase, CPU, memory, queues and time per stage; audit structural and semantic validity. **Micro:** simulated clock, failure counter and aggregation with known cases; **macro:** inject corruption, timeout and fallback and verify denominator and costs, ensuring they do not disappear from the report. (`pdfbench/performance.py`, `pdfbench/audit.py`, `pdfbench/ledger.py`, `tests/test_benchmark_instrumentation.py`, `tests/test_benchmark_profile_protocol.py`, `tests/test_benchmark_closed_timeout.py`, `tests/test_audit.py`.)
- [x] **Load:** open/closed workloads, variable concurrency, saturation, burst, cold/warm and sustained execution. **Micro:** seeded arrival simulator and exact aggregation; **macro:** report of useful throughput, queue and service latencies, p50/p95/p99, cgroup memory and failures for each class, with raw data. (`pdfbench/performance.py`, `pdfbench/cgroup.py`, `pdfbench/readiness.py`, `tests/test_benchmark_load_macro.py`, `tests/test_benchmark_cold.py`, `tests/test_cgroup.py`.)
- [ ] **Comparison and cost:** execute the statistical protocol from [validation](validation.md), pinned fonts/versions/allocations, paired repetition, full costs and audited correctness. **Micro:** fixtures with known cost calculations and intervals; **macro:** compare both compatible references and document each one's coverage. Shared CI does not approve the performance gate. *(Status: frozen plans, provenance, 6-component cost policy, evidence-bound strict fidelity coverage, paired bootstrap comparison, weighted campaign aggregation, reference selection, readiness inventory and SHA-256 archive indexing are implemented and unit-tested; macro approval remains open pending dedicated-runner execution and full-population fidelity coverage.)*
- [ ] **Target:** 20% lower cost per thousand valid PDFs than the lowest-cost compatible reference, with no worse p95, applying confidence intervals and scope pre-fixed in the contract. **Eval:** approval requires fidelity for every document, statistical evidence and no improper exclusion of failures; when the condition is not demonstrated it remains open. *(Status: open pending full-population fidelity approval—including the M8 JavaScript runtime for `scripted-summary`—and dedicated-runner statistical evidence meeting `cost_ratio_interval[1] <= 0.8` and `p95_ratio_interval[1] <= 1.0`.)*

**Completion:** all items and the quantitative gate pass on a dedicated runner and complete evidence is available. Gain limited to the measured population does not mean universal supremacy.

## Resilience and production

**Goal:** execute with security, predictability, diagnostics and recovery, including on untrusted inputs.

- [ ] **Threats and isolation:** model malicious HTML/CSS/JS/assets; deny access by default to network and arbitrary files, isolate jobs/tenants and resolve authorized assets. **Micro:** traversal, symlink, URLs, redirects, DNS rebinding and SSRF attempts; **macro:** sandbox in an isolated process with effective OS restrictions demonstrates no reading of another job and no unauthorized external access, including in fallback.
- [ ] **Limits:** input size, DOM, CSS, recursion, fonts, decompressed images, pages, output, CPU, memory and externally enforced deadline. **Micro:** on each limit test below, exactly at and above; **macro:** processes with loops, decompression bombs, excessive memory and timeout are terminated and resources recovered, without harming the next job.
- [ ] **Library and protocol contract:** versions, framing, backpressure, structured per-job error messages, cancellation, EOF and post-failure behavior; maintain compatibility or explicit migration. **Micro:** invalid/truncated frames and limits; **macro:** multiple jobs including error and cancellation verify ordering and recovery, with real subprocesses. The current protocol terminates on error and does not satisfy this item.
- [ ] **Operations:** logs without sensitive content, metrics and tracing; atomic publication, idempotency bound to immutable specification, retry and isolation. **Micro:** race on key and specification comparison; **macro:** kill worker before/after writing and committing, deliver duplicates and verify one correct result and no leaked data.
- [ ] **Release:** SBOM, provenance, reproducible versions, dependency policy, canary, shadow and rollback; SLOs and limits fixed before the pilot. **Micro:** manifest and rollback validation; **macro:** fault injection and audited canary/rollback exercise. Validate core without depending on a provider; Azure integration is an additional scenario when an environment exists.

**Completion:** pre-approved limits and SLOs are met, adversarial and recovery tests pass and shadow/canary pilot with rollback produces evidence. Documentation without execution does not close the milestone.

## Specialized PDF

**Goal:** produce accessible and archivable PDFs for identified profiles, with technical and human evidence.

- [ ] **PDF/A:** implement and explicitly declare PDF/A-1, 2, 3 and 4, supported variants and respective requirements for fonts, color, metadata and attachments. **Micro:** valid fixtures and individual violations; **macro:** validate each declared profile with veraPDF and another appropriate tool, with cases that prove validator failure.
- [ ] **PDF/UA:** implement PDF/UA-1 and PDF/UA-2, structure tree, tags, logical order, language, headers, tables, links, text alternatives and artifact marking. **Micro:** structure relations and intentional failures; **macro:** automated validation per profile and human review with screen reader and keyboard navigation, including tables, images and links. Text extraction alone does not prove accessibility.
- [ ] **Interoperability:** attachments, forms, metadata, links and bookmarks, versions and profile restrictions. **Micro:** structure and destinations; **macro:** opening and operation in independent readers and validation of the corresponding profiles.

**Completion:** each listed profile and feature has positive/negative tests, independent validation and, for accessibility, human review evidence. An automated validator does not cover all semantic requirements.
