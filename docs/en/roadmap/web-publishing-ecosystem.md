# web compatibility through distributed scale: web platform, publishing and ecosystem

Each item is mandatory and follows the [common contract](validation.md). For broad standards, completion requires a versioned matrix of specifications, versions, tests and exceptions: passing a few examples does not mean full support.

## Modern static CSS and bidi

**Goal:** cover modern static enterprise and commercial templates (`Flexbox`, essential `Grid`, custom properties, positioned boxes, and bidirectional RTL scripts) without requiring a JavaScript browser runtime.

- [ ] **Flexbox and pagination:** `display: flex | inline-flex`, main/cross axes, `flex-direction`, `flex-wrap`, `flex`, `gap`, `justify-content`, `align-items`, `align-self`, intrinsic sizing, and multi-page flex fragmentation (`break-inside`, `break-before/after`). **Micro:** axis resolution, flex growth/shrinkage, baselines, and page-boundary splits; **macro:** WPT flex print reftests and real multi-page invoice/report templates compared against WeasyPrint and Chromium.
- [ ] **Essential CSS Grid and pagination:** `display: grid`, explicit and implicit tracks, `fr`, `minmax()`, `repeat()`, `grid-column`/`grid-row` spans, `gap`, alignment, and paginated row fragmentation. **Micro:** track sizing, span placement, and row break rules; **macro:** extended corpus grid fixtures and WPT grid print cases pass structural, geometric, and visual gates.
- [ ] **Modern CSS values and positioning:** custom properties (`--*`, `var()` with fallbacks and cycle detection), math functions (`calc()`, `min()`, `max()`, `clamp()`), `position: relative | absolute | fixed` (repeated page watermarks, stamps, and badges), `z-index` stacking, and `box-shadow` / 2D `transform`. **Micro:** cyclic variable resolution, containing-block geometry, and stacking order; **macro:** commercial templates using design tokens and fixed watermarks render identically across pages without clipping.
- [ ] **Bidirectional text (UAX #9) and RTL layout:** Unicode Bidirectional Algorithm (UAX #9), `dir="rtl" | "ltr" | "auto"`, `direction`, `unicode-bidi`, logical box properties (`margin-inline`, `padding-inline`, `border-inline`, `text-align: start | end`), and Arabic/Hebrew OpenType shaping with logical character extraction. **Micro:** official Unicode UAX #9 test vectors, mixed LTR/RTL runs, and mirrored brackets; **macro:** unmodified `typography` fixture and RTL business documents pass visual comparison and logical copy/search in two independent PDF readers.

**Completion:** all static modern CSS and UAX #9 bidi items pass WPT print subsets and differential gates, unblocking the full `typography` fixture without enabling scripting.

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
- [ ] **Advanced documents and digital signatures (PAdES / ICP-Brasil):** AcroForms, attachments, PAdES digital signatures (ETSI EN 319 142, CMS RFC 5652, RFC 3161 timestamps, LTV Document Security Store, and ICP-Brasil certificate profiles) with deterministic byte-range preparation and protection against incremental-update shadow ambiguity, plus modern encryption (ISO 32000-2 / AES) and metadata observing PDF profile constraints. **Micro:** signature dictionary structure, byte-range invariants, cryptographic validation, shadow-modification rejection, and profile rules; **macro:** sign, verify, open, and validate in independent readers and official signature validators, testing tampered and invalid inputs.

**Completion:** items, positive and negative cases and reference documents pass; supported details and normative constraints are published.

## Distributed scale and evolution

**Goal:** provide engine and library for efficient use by multiple clients and languages, with safe evolution.

- [ ] **Distributed execution:** queues, priorities, per-client isolation, backpressure, autoscaling, cancellation, idempotency, retries and recovery. **Micro:** state machine and scheduling with deterministic simulation; **macro:** open-load test, node failures, duplicate messages and partitions; verify limits, fairness and integrity.
- [ ] **Libraries and integrations:** Rust API, CLI, protocol and SDKs/bindings for WebAssembly (`wasm32-unknown-unknown` and WASI), C ABI, Python, JavaScript/TypeScript, Java, Go and .NET; define memory management, sandboxing, and errors in each contract. **Micro:** type conversion, ownership, WASM linear-memory bounds, and errors; **macro:** run examples and the same fixture matrix in each supported language, browser/edge WASM runtime, and platform, without improper memory usage.
- [ ] **Portability and WebAssembly:** Linux, Windows, macOS, and WebAssembly (`wasm32` browser, edge workers, and WASI), supported architectures, zero-C-dependency packaging, and explicit font/asset injection; reproduce behavior with pinned resources. **Micro:** path, virtual filesystem, clock, and encoding conversions; **macro:** native and WASM CI matrix across targets with approved semantic, visual, and deterministic binary comparison.
- [ ] **Versioning and operations:** compatibility, migrations, telemetry, logs, traceability, dependencies and supply chain. **Micro:** contract tests and API snapshots; **macro:** version upgrade/rollback and workload resumption with injected faults, preserving promised compatibility.
- [ ] **Documentation and examples:** fully satisfy [documentation and experience](documentation-experience.md), including APIs and bindings for all declared languages. **Macro:** pipelines build documentation and run examples in clean environments.

**Completion:** distributed platform and all listed integrations pass tests and contracts, without claiming support on unvalidated platforms or versions.

## Future PDF inspection and manipulation horizon

**Goal:** keep memory-safe ingestion, inspection, comparison, and rasterization of existing PDFs on the long-term roadmap strictly after the core `HTML/CSS → PDF` engine milestones are consolidated, without diluting MVP scope.

- [ ] **Memory-safe PDF parser and structural audit:** read PDF 1.4–2.0 cross-reference tables/streams, object streams, and incremental updates in `Strict` and bounded `Compatible` recovery modes, diagnosing structural anomalies and shadow-update risks. **Micro:** malformed `xref`, object cycles, and decompression limits; **macro:** parse public corpora (PDF Association, veraPDF, PDF.js regressions) with zero panics or unbounded memory growth.
- [ ] **Native visual/structural diffing and document assembly:** compare two PDF versions structurally and visually, extract coordinates/text/tables with source-object provenance, merge/split pages (`ferrink merge`, external-PDF `ferrink inspect` / `ferrink validate`), and verify existing PAdES signatures. **Micro:** object-level delta detection and coordinate extraction; **macro:** differential benchmarking against PDFium, MuPDF, and Poppler on curated public test suites.
- [ ] **Pure-Rust page rasterizer and WebGPU evaluation:** evaluate a pure-Rust CPU reference rasterizer (and optional GPU/WebGPU acceleration when visual equivalence is proven) for viewing external PDFs across native and WebAssembly targets. **Micro:** blend modes, clipping, and font formats; **macro:** Ghent Output Suite and differential pixel/SSIM validation against reference PDF renderers.

**Completion:** gated as a post-consolidation expansion track; none of these items may be claimed or mixed into `HTML/CSS → PDF` core readiness before dedicated implementation and differential corpus evidence exist.
