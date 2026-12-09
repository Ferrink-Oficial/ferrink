# Changelog

## Unreleased

- Add `--fallback-engine`/`--fallback-candidate` tracking, `started_unknown` timeout/crash accounting, full-audit metadata (`mode`, `sampling_rule`), and `python -m pdfbench archive` SHA-256 evidence indexing.
- Add opt-in per-job native pipeline timings to the worker protocol and benchmark.
- Add seeded open workloads, dual-reader PDF auditing and paired cost and latency comparison for M5.
- Add real-document capabilities: PNG/JPEG images (`/SMask` alpha), content-addressed `AssetCache`, `@font-face` and relative stylesheet/asset loading under `AuthorizedFileResolver::with_directory` (`pdf-worker --native --allow-asset-dir DIR`), keeping `DenyAllResolver` as the default.
- Implement pure-vector inline and external SVG rendering (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, transforms, `clipPath`, `linearGradient`/`radialGradient`, `<use>`, `text`/`tspan`).
- Implement long-document layout and selectors: `orphans`/`widows`, `display: inline-block`, multi-column (`column-count`/`column-width`/`column-gap`/`column-rule`), `ul`/`ol`/`li`/`dl`, `caption`, `border-spacing`, section-scoped `colspan`/`rowspan`, CSS combinators (` `, `>`, `+`, `~`), attribute/structural pseudo selectors, `text-align: justify`, `border-radius`, `dashed`/`dotted`/`double` borders, and `opacity`.
- Implement internal `#id` (`/Dest`) and external `https://`/`http://`/`mailto:` (`/URI`) PDF link annotations, hierarchical `/Outlines` bookmarks from headings, full `/Info` metadata (`subject`, `keywords`, `author`), and synthetic oblique (`-12 deg`) when native italic is absent.
- Add the versioned real-document corpus (`corpus/real/catalog.json`), frozen calibration gate (`tests/real_document_validation.py` + `tests/real_document_thresholds.json`), CI integration, updated `coverage_matrix()`, and compatibility matrix docs (`docs/en/compatibility.md`, `docs/compatibility.md`, `docs/es/compatibility.md`). Arabic RTL (`bidi-rtl-unsupported`) stays strict-rejected pending web-compatibility bidi support.
- Repeat table headers and split oversized body rows between cell lines. Report an unsupported-feature error when the header or an indivisible line cannot fit.
- Blocks and boundaries between body rows support `break-before` and `break-after` with `page`, `avoid`, or `avoid-page`. Blocks and tables support `break-inside: avoid`. The legacy `page-break-*` aliases and a single adjacent sibling combinator (`A + B`) are supported.
- The Rust library provides `Engine::render_profiled` for stage timings and document text metrics. Its `measurement_cache` argument enables or disables the bounded, per-render width cache for comparison. Ordinary renders use the cache.
