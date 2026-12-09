# Current engine usage

The **engine** is the rendering motor; the **library** exposes it to Rust programs; the **worker** is a process using a framed input/output protocol. This guide describes the native engine and its current limits. Planned features are tracked in the [roadmap](roadmap.md).

## Rust library

Within the workspace, `render-core` exposes the `Engine` facade (`RenderInput`, `InputEncoding`, `RenderOptions`, `PageOptions`, `CompatibilityMode`, `RenderLimits`, `DenyAllResolver`, `AuthorizedFileResolver`, `FontCatalog`, `coverage_matrix`) as well as the compatibility helpers `native::render_html` and `native::NativeRenderer`:

```rust
use render_core::{Engine, RenderInput, RenderOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let engine = Engine::default();
    let input = RenderInput::from_bytes("<p>Olá, mundo!</p>".as_bytes());
    let output = engine.render(&input, &RenderOptions::default())?;
    std::fs::write("output.pdf", output.pdf.as_bytes())?;
    Ok(())
}
```

The simple text compatibility helper also works for UTF-8 HTML strings:

```rust
use render_core::native::render_html;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = render_html("<p>Olá, mundo!</p>")?;
    std::fs::write("saida.pdf", pdf.as_bytes())?;
    Ok(())
}
```

The crate is not published and its API is pre-1.0. `NativeRenderer` implements `Renderer` for an explicitly authorized file path and shares an immutable bundled `FontCatalog` across jobs with zero mutable cross-job state.

### native capabilities and explicit limits

- **Pipeline:** 8 separated stages (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`) producing inspectable IR snapshots (`PipelineArtifacts`) and typed errors (`RenderError` with `ErrorCode`, `PipelineStage`, `SourceLocation`, and `Diagnostic` list).
- **Inputs & encodings:** `RenderInput::HtmlBytes` and `RenderInput::HtmlFile` with explicit or auto-detected encodings (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), BOM detection, and `<meta charset>` scanning. Invalid encodings, NUL bytes, and unsupported control characters fail with typed errors.
- **Diagnostics & strict mode:** distinguishes `Supported`, `IgnoredByStandard` (unknown CSS properties and invalid CSS values ignored per CSS specification), `Unsupported` (valid web features outside the supported scope, including unapplied declarations whose selector matches zero elements), and `Error`. `CompatibilityMode::Strict` (the default) fails closed on any layout-affecting `Unsupported` or `Error` diagnostic.
- **HTML & CSS subset (native):** covers document, text, and table elements (`html`, `head`, `meta`, `title`, `style`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `table`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` with `colspan="1"`/`rowspan="1"`), simple selectors (`*`, type, `.class`, `#id`, selector lists), inline `style`, specificity, `!important`, inheritance, `font` shorthand, `font-family`, `font-size` (`pt`/`px`/`mm`/`cm`/`in`/`em`/`%`), `font-weight`, `font-style`, `line-height`, `white-space`, `text-align`, `color`, `display`, `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background`/`background-color`, solid `border*`, `border-collapse`, `table-layout`, `vertical-align`, `break-after`/`break-inside: auto|avoid`, `@page` (`size`, `margin`, `@top-*`/`@bottom-*` with `counter(page)` and `counter(pages)`), and `direction: ltr`. Query `render_core::coverage_matrix()` for the versioned native matrix.
- **Fonts, shaping & PDF:** bundles 11 pinned open-license TrueType faces (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) recorded in [assets/fonts/MANIFEST.json](../../assets/fonts/MANIFEST.json). Shapes text with `harfrust` (kerning, OpenType ligatures, NFC/NFD combining clusters, per-character fallback), breaks lines with UAX #14 (`unicode-linebreak`), splits oversized words at cluster boundaries without losing or duplicating text, emits vector fills (`re f`) and border strokes (`m l S`), embeds every used TrueType font compressed with `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`), and emits ISO 32000-2 `/ToUnicode` CMaps and deterministic `/Info` metadata using `RenderOptions::clock`.
- **Security & limits:** external resources are denied by default (`DenyAllResolver`); `AuthorizedFileResolver` permits only explicitly whitelisted canonical file paths. Cooperative bounds (`RenderLimits`) cap input bytes (16 MiB), DOM nodes (200,000), DOM depth (256), CSS bytes (2 MiB), pages (1,000), shaped glyphs (2,000,000), PDF bytes (128 MiB), and secondary resources (4 MiB). OS-level sandboxing is still required when processing untrusted inputs.

The paginator repeats table headers and splits oversized body rows between cell lines. Pagination returns an unsupported-feature error if a repeated header leaves no room for the body or if an individual line cannot fit below it. The CI fidelity gate checks both long tables against WeasyPrint in two readers. Other later features include `orphans`, `widows`, flex/grid, columns, cell spans, images, SVG, and full Unicode bidi.

Blocks and boundaries between body rows support `break-before` and `break-after` with `page`, `avoid`, or `avoid-page`. Blocks and tables support `break-inside: avoid`. The legacy `page-break-*` aliases and a single adjacent sibling combinator (`A + B`) are supported.

For the independent two-reader PDF gate and `invoice` differential gate against WeasyPrint, install `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`, `weasyprint==70.0`) in an isolated environment, build `pdf-worker`, and run:

```bash
cargo build --locked --release -p pdf-worker
python tests/native_pdf_validation.py
python tests/invoice_validation.py --output runs/invoice-report.json
```

The gate validates structure, embedded fonts, `/ToUnicode`, text extraction, search, raster ink, zero margin overflow, negative reader failures on truncated/corrupted PDFs, strict-mode rejections, and persistent-session determinism across `pypdf` and Google PDFium (`pypdfium2`), plus Poppler `pdftotext` when installed.

## Persistent worker

Build with `cargo build --locked -p pdf-worker`, then start `target/debug/pdf-worker --native`. Send JSON lines with absolute paths and read the decimal length and PDF bytes as specified in the [protocol](worker-protocol.md). Standard output contains framed binary data, not a PDF file directly. An input or rendering failure terminates the process. `--delegate` integrates another process and is not native rendering.

## Other languages

Bindings for Python, JavaScript/TypeScript, C, Java, Go and .NET are planned and unavailable. Any language that can start subprocesses can implement the documented protocol; this is not an official SDK. Language-specific examples will be added and tested with each integration.

The Rust library provides `Engine::render_profiled` for stage timings and document text metrics. Its `measurement_cache` argument enables or disables the bounded, per-render width cache for comparison. Ordinary renders use the cache.

Page margin text must fit its top or bottom margin and its horizontal space. The renderer reports a fragmentation error if margin text would overflow or overlap another box in the same margin.
