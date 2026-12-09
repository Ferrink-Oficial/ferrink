# Changelog

## Unreleased

- Repeat table headers and split oversized body rows between cell lines. Report an unsupported-feature error when the header or an indivisible line cannot fit.
- Blocks and boundaries between body rows support `break-before` and `break-after` with `page`, `avoid`, or `avoid-page`. Blocks and tables support `break-inside: avoid`. The legacy `page-break-*` aliases and a single adjacent sibling combinator (`A + B`) are supported.
- The Rust library provides `Engine::render_profiled` for stage timings and document text metrics. Its `measurement_cache` argument enables or disables the bounded, per-render width cache for comparison. Ordinary renders use the cache.
