# Static invoice profile (`ferrink-static-invoice-v1`)

**English** · [Português (Brasil)](../invoice-profile.md) · [Español](../es/invoice-profile.md)

This page documents the verifiable static invoice profile defined in [tests/invoice_profile.json](../../tests/invoice_profile.json) and exercised by the expanded versioned corpus in [tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json). This profile makes static invoice rendering reproducible within M4 without reducing the full M4 gate or claiming completion of M8 CSS/bidi/JavaScript milestones.

## Scope and pinned inputs

- **Profile ID:** `ferrink-static-invoice-v1` (version `1.0.0`, license `Apache-2.0`, origin `ferrink-synthetic-corpus`).
- **Mode:** `CompatibilityMode::Strict` (fail-closed on unsupported layout-affecting features or unauthorized resources).
- **Pinned fonts:** [assets/fonts/MANIFEST.json](../../assets/fonts/MANIFEST.json) (`sha256: 5131858e55f68229c37e1a638994d9cb848fe031aea1fcc9466070c0798946e3`): `DejaVu Sans` (400/700), `DejaVu Serif` (400/700), `DejaVu Sans Mono` (400/700/oblique), and `Liberation Sans` (400/700/italic).
- **Subset matrix:** declared in [tests/invoice_profile.json](../../tests/invoice_profile.json), covering HTML document/table elements, CSS cascade/selectors/box-model/pagination properties, `@page` margin boxes with `counter(page)` and `counter(pages)`, SVG primitives (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`), and fixed-layout tables (`border-collapse: collapse|separate`, `border-spacing`, `caption`, repeated `thead`, `colspan`/`rowspan`, split oversized rows).

## Pipeline stage contracts

| Stage | Module | Output | Key invariants |
|---|---|---|---|
| `parse` | [parse.rs](../../crates/core/engine/src/parse.rs) | `ParsedDom` | Explicit/detected encodings, `max_input_bytes`, `max_dom_nodes`, `max_dom_depth`; `CancelToken` is checked between stages in [lib.rs](../../crates/core/engine/src/lib.rs). |
| `normalize` | [normalize.rs](../../crates/core/engine/src/normalize.rs) | `NormalizedDocument` | `DenyAllResolver` by default; `AuthorizedFileResolver::with_directory` for relative assets; blocks traversal and escaping symlinks; extracts metadata, links, and images; delegates SVG DTD/`ENTITY` rejection and `max_svg_nodes` to [svg.rs](../../crates/core/engine/src/svg.rs). |
| `styles` | [styles.rs](../../crates/core/engine/src/styles.rs) | `StyledDocument` | `@import` policy, `@font-face` loading (`max_fonts`), cascade specificity, `!important`, inline styles, inheritance; `IgnoredByStandard` for unknown CSS (`--*`) and invalid values (`var()`/`calc()` currently); `Strict` rejects `display: flex|grid|contents`, `flex*`, `grid*`, and `position`. |
| `layout` | [layout.rs](../../crates/core/engine/src/layout.rs) | `LayoutDocument` | `harfrust` shaping, UAX #9 bidi (`bidi.rs`), UAX #14 line breaking, fixed-layout tables bounded by `max_table_cells` (`200_000`), exact point boxes, DOM ID preservation, `max_glyphs`. |
| `fragment` | [fragment.rs](../../crates/core/engine/src/fragment.rs) | `PaginatedDocument` | `@page` size/margins, `break-before`/`after`/`inside`, `orphans`/`widows`, repeated `thead`, oversized row splitting, `counter(page)`/`counter(pages)`, `max_pages`. |
| `draw` | [draw.rs](../../crates/core/engine/src/draw.rs) | `DisplayList` | Vector paths, clips, gradients, images (`/SMask` alpha), text runs, links, and outlines; drives `LayoutReport` JSON sidecar and SVG previews without reparsing PDF bytes. |
| `pdf` | [pdf.rs](../../crates/core/engine/src/pdf.rs) | `Pdf` | PDF 1.7, embedded Type0/CIDFontType2 + `/ToUnicode` CMaps, FlateDecode, `/Annots` (`/URI`, `/Dest`), `/Outlines`, `/Info`, optional deterministic mode (`font_subset.rs`), `max_pdf_bytes`. |

Programmatic callers can inspect runtime support via `render_core::coverage_matrix()`.

## Expanded versioned corpus

All templates and assets under [tests/corpus/real/](../../tests/corpus/real/) carry `license: "Apache-2.0"`, `origin: "ferrink-synthetic-corpus"`, and SHA-256 digests pinned in [catalog.json](../../tests/corpus/real/catalog.json) and [real_document_thresholds.json](../../tests/real_document_thresholds.json):

| Template | Pages | Features exercised | Visual diff threshold (150 DPI, delta=16) |
|---|---:|---|---:|
| `multipage-invoice` | 3 | PNG alpha `/SMask` logo, external vector SVG seal, repeated `thead`, `colspan` section/subtotal rows, `rowspan` tax groups, `break-inside: avoid` totals, 36 ordered `SKU-*` IDs, internal/external links, `/Outlines`, `/Info` | `<= 0.11` (measured max `0.097561`, word ratio `1.000000`) |
| `enterprise-statement` | 4 | JPEG banner, inline SVG chart (`linearGradient` + `clipPath`), `border-collapse: separate` + `border-spacing`, repeated `thead` ledger with 48 ordered `INV-*` IDs, `orphans`/`widows`, internal/external links, `/Outlines`, `/Info` | `<= 0.10` (measured max `0.086298`, word ratio `1.000000`) |

The baseline single-page `invoice` fixture remains validated by `tests/fidelity/invoice.py`.

## Verification commands

```bash
cargo build --locked --release -p ferrink-worker -p ferrink-cli
python3 tests/real_document_validation.py --output runs/m4-pr1/real-documents.json
python3 tests/iso32000_validation.py --output runs/m4-pr1/iso32000.json --require-qpdf
python3 -m unittest tests/test_real_document_evidence.py -v
```

Reproducible verification evidence (tool versions, hashes, per-template structural, textual, and visual results, ISO 32000 screening, and negative checks) is stored in [tests/evidence/m4-invoice-profile-evidence.json](../../tests/evidence/m4-invoice-profile-evidence.json).

## Limitations and M8 dependencies

- **Limitations:** no JavaScript execution (`<script>` rejected in `Strict` mode), no `table-layout: auto` guarantee, synthetic oblique (`-12 deg`) when a native italic face is absent, no PDF/A/PDF/UA/Factur-X/PAdES output (tracked in M7), and no PNG display-list raster preview export yet.
- **M8 CSS/bidi dependencies (`#35`):** CSS `unicode-bidi` overrides, logical box properties (`margin-inline`, `padding-inline`, `border-inline`, `text-align: start|end`), `display: flex`, `display: grid`, `var(--*)`, `calc()`, and `position: relative|absolute|fixed`.
- **M8 JavaScript dependency (`#36`):** dynamic DOM/JavaScript execution (`scripted-summary`).
