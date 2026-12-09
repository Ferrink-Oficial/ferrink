# web compatibility through distributed scale: web platform, publishing and ecosystem

Each item is mandatory and follows the [common contract](validation.md). For broad standards, completion requires a versioned matrix of specifications, versions, tests and exceptions: passing a few examples does not mean full support.

## Broad web compatibility

**Goal:** execute and print web platform documents, including dynamic pages, with demonstrable compatibility.

- [ ] **HTML and DOM:** HTML5 parsing, error recovery, namespaces, tree and mutations, forms, media and DOM APIs needed for page execution. **Micro:** conformance tests and invalid cases; **macro:** real documents and selected WPT suites for fast per-specification CI with reproducible results; the full applicable suite is required at the completion gate, with no failures in declared capabilities.
- [ ] **Browser CSS:** cascade, selectors, units, inline/block layout, flex, grid, tables, floats, positioning, multi-column, transforms, backgrounds, fonts, media queries and CSSOM. **Micro:** per-property tests and interactions, including page breaks; **macro:** WPT, extended corpus and comparison against Chromium and WeasyPrint where applicable, with pre-defined metrics.
- [ ] **Internationalization:** Unicode, bidi, shaping, fallback, vertical text, combining characters, ligatures, languages and variable fonts. **Micro:** versioned official Unicode tests, Arabic, Hebrew, Greek, Cyrillic, CJK scripts and combinations; **macro:** raster, visual order and logical extraction in independent readers.
- [ ] **JavaScript and lifecycle:** runtime and web APIs, timers, events, modules, network, DOM/CSS mutations, async loading and print condition. Define virtual clock, scheduling, resource policy, available APIs and termination. **Micro:** events, exceptions, promises, timers and limits with a fixed clock; **macro:** dynamic applications with local servers, deterministic data, printing before/after readiness and comparison against Chromium.
- [ ] **Graphics and media:** 2D canvas, WebGL, images, SVG, videos and web fonts in a defined print state. **Micro:** operations and colors; **macro:** render fixed frames, compare against reference with approved tolerances and detect blocked or missing resources.
- [ ] **Full compliance:** maintain explicit inventory of the target platform, specifications, versions and WPT results, differences and unsupported cases; expand until covering the declared target. **Eval:** run the full applicable suite and regression tests in a pinned environment; failure, exclusion and not-executed are reported and block claiming full compliance.

**Completion:** all matrices and versions of the target platform must be defined before the gate; all items and the target platform version matrix are implemented and validated. A subset can be delivered earlier, but does not complete web compatibility or support a promise of full parity.

## Advanced publishing

**Goal:** serve complex typesetting beyond basic browser printing.

- [ ] **Paged media:** named pages, sizes and orientations, left/right pages, margin boxes, running headers, footnotes, page floats and cross-references. **Micro:** each rule and interaction with fragmentation; **macro:** test books with headers, table of contents and notes validated page by page.
- [ ] **Tables and long documents:** cell fragmentation, headers/footers, rows taller than a page, complex spans, tables of contents, indexes, references and numbering. **Micro:** boundary cases and reference cycles; **macro:** thousands of pages without loss/duplication, with measured timings and memory.
- [ ] **Print production:** colors and ICC profiles, CMYK, bleed, crop marks, transparency, resolution, metadata and font embedding. **Micro:** PDF objects and color transformations with test vectors; **macro:** validate files with independent professional tools and compare raster proofs and separations against fixed parameters.
- [ ] **Advanced documents:** forms, attachments, digital signatures, encryption and metadata where applicable, observing compatibility with PDF profiles. **Micro:** structure, cryptographic validation and profile rules; **macro:** open, fill, verify and validate in independent readers and test invalid inputs.

**Completion:** items, positive and negative cases and reference documents pass; supported details and normative constraints are published.

## Distributed scale and evolution

**Goal:** provide engine and library for efficient use by multiple clients and languages, with safe evolution.

- [ ] **Distributed execution:** queues, priorities, per-client isolation, backpressure, autoscaling, cancellation, idempotency, retries and recovery. **Micro:** state machine and scheduling with deterministic simulation; **macro:** open-load test, node failures, duplicate messages and partitions; verify limits, fairness and integrity.
- [ ] **Libraries and integrations:** Rust API, CLI, protocol and SDKs/bindings for C ABI, Python, JavaScript/TypeScript, Java, Go and .NET; define memory management and errors in each contract. **Micro:** type conversion, ownership and errors; **macro:** run examples and the same fixture matrix in each supported language and platform, without improper memory usage.
- [ ] **Portability:** Linux, Windows and macOS, supported architectures, packaging and fonts; reproduce behavior with pinned resources. **Micro:** path, clock and encoding conversions; **macro:** native CI matrix on each platform and approved semantic/visual comparison.
- [ ] **Versioning and operations:** compatibility, migrations, telemetry, logs, traceability, dependencies and supply chain. **Micro:** contract tests and API snapshots; **macro:** version upgrade/rollback and workload resumption with injected faults, preserving promised compatibility.
- [ ] **Documentation and examples:** fully satisfy [documentation and experience](documentation-experience.md), including APIs and bindings for all declared languages. **Macro:** pipelines build documentation and run examples in clean environments.

**Completion:** distributed platform and all listed integrations pass tests and contracts, without claiming support on unvalidated platforms or versions.
