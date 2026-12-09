# Initial M1 breakdown

Each item needs an issue and complete acceptance criteria before execution; this list does not replace the milestone. Order expresses dependencies, not deadlines.

1. **Text metrics:** `01-font-metrics.md`; measure glyphs, wrap by width and test boundaries with independent PDF readers.
2. **Input and errors:** byte input API, encoding, options and structured errors; identify error sources and diagnose unknown features.
3. **Intermediate pipeline:** separate parsing, computed styles, layout, fragmentation, drawing and output, with contracts and integration tests.
4. **Font selection:** pinned fonts, families, fallback, style, weight, license and missing-glyph diagnostics.
5. **Unicode and shaping:** accented and combining text, ligatures, Unicode mapping and negative cases per M1; full bidi depends on M8.
6. **PDF and fonts:** embed fonts and ToUnicode; validate structure, pages, extraction and objects with independent readers.
7. **Security and determinism:** authorized input, deny external assets by default, limits, job isolation and reproducible tests.
8. **Integrated gate:** fixtures, references, micro/macro tests and CI validating the native engine; demonstrate the criteria and dependencies in `docs/roadmap/foundations-invoice-pagination.md`.

Items have cross-dependencies. Refine this breakdown without removing M1 requirements; the list alone does not complete the milestone.
