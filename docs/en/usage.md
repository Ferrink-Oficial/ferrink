# Current engine usage

The **engine** is the rendering motor; the **library** exposes it to Rust programs; the **worker** is a process using a framed input/output protocol. This guide describes the native engine and its current limits. Planned features are tracked in the [roadmap](roadmap.md).

## Horizontal flex

Declare display and direction in the same rule. The auto-sized container must be a direct child of body. Items are leaf text blocks with fixed widths of at least 1pt, content-box sizing and no padding, background or borders. Unequal widths, margins, LTR/RTL direction and absolute gaps are supported. wrap starts a line when the next item does not fit. Page breaks move the whole line and discard the inter-line gap. Required shrinking, measured horizontal overflow and lines taller than a page cause errors. Growth, custom alignment and intrinsic sizing are outside this subset.

```html
<style>
.cards { display: flex; flex-direction: row; flex-wrap: wrap; gap: 10pt }
.cards div { width: 125pt }
</style>
<section class="cards"><div>Alpha</div><div>Beta</div><div>Gamma</div></section>
```

## Page numbering

In headers and footers, page and total counters accept decimal, Roman and alphabetic formats. Numbering is continuous. Roman numerals fall back to decimal above 3999. Named pages, per-section size changes and per-section counter resets remain pending.

Use `@page :first { counter-reset: page 8 }` to print 8 on the first page. Values range from 0 to 2147483647. Omitting the integer in the declaration sets zero. Without the declaration, numbering starts at 1. The total, physical sides and link destinations stay the same.

PDF viewers can use `/PageLabels` to navigate by the printed `counter(page)` value. Ferrink writes a literal label per page when every page has a counter and all its page counters agree. It excludes surrounding text and `counter(pages)`. Missing or conflicting values and ordinary decimal numbering from 1 leave the default viewer numbering intact.

```css
@page {
  margin: 30pt;
  @bottom-center { content: counter(page, upper-roman) "/" counter(pages, decimal-leading-zero); }
}
```

`decimal`, `decimal-leading-zero`, `lower-roman`, `upper-roman`, `lower-alpha`, `upper-alpha`, `lower-latin`, `upper-latin`.

## Static Grid

The `display: grid; grid-template-columns: 1fr 1fr` subset accepts 2–8 literal `1fr` tracks and an absolute-length `gap`, for example `gap: 10pt`. The container must be a direct child of `body`, with auto-sized leaf block items. Items flow in normal rows in LTR and RTL. Rows are atomic across page breaks; an oversized row fails. Each item requires inline text. Item backgrounds and borders, explicit placement and spans are unsupported. Content exceeding the track width can cause an error.

## PDF/UA-1 candidate

Use `ferrink render input.html -o output.pdf --pdfua1-candidate` or set `RenderOptions::pdfua1_candidate = true`. This subset accepts plain or single-link `h1`–`h6` and `p` elements directly under `body`. It requires a title and `html` `lang`, considers each block’s language, and rejects unsupported or mismatched text runs, images, tables, lists and other generated content. It emits a marked `Document` tree and PDF/UA-1 identification for validation. This does not establish conformance; human technical review remains pending. Only black text on an unpainted white page is accepted. Each document requires external validation and human review with a screen reader and keyboard. This restriction does not verify general contrast or meaning. This subset requires at least 6 pt. Advance and line-band checks reject overlap and off-page positions, but do not measure glyph outlines or guarantee legibility. Each block must contain at least one glyph with a nonempty outline box associated with content other than controls or default-ignorable characters. This does not prove rasterized ink or complete extraction.

A paragraph or heading can contain one `a` as its sole child with visible text in a single line and one painted text run. Use an unambiguous internal `#id` or a simple HTTPS URL. Mixed text, nested elements and multiple links per block are outside this subset. Check label meaning, language, focus and destination manually with a screen reader and keyboard. Set `color:black` on links because the default blue is rejected. Use unique document IDs and URLs with a lowercase `https://` prefix, simple ASCII host, no credentials and valid percent escapes. Decorative link underlines are marked as artifacts.

```html
<p><a style="color:black" href="https://example.com/trains">Train schedules</a></p>
```

Simple text and counters in supported `@page` header and footer boxes are marked as pagination artifacts outside the reading order. Keep essential information in the body. Viewer page labels still follow unambiguous printed folios. Validate each PDF externally and review the reading order, repeated content and navigation with a screen reader and keyboard.

## PDF/A-3b candidate identification

Use `ferrink render input.html -o output.pdf --pdfa3b-candidate RGB.icc` to explicitly enable the candidate. The option sets `RenderOptions::pdfa3b_rgb_icc` and `RenderOptions::pdfa3b_identification = true`. XMP mirrors `/Info` metadata and includes `pdfaid:part` 3 and `pdfaid:conformance` B only with explicit identification. ICC alone adds no identification. This does not guarantee conformance; validation and specialist review gates remain open.

## Trusted JavaScript in the worker

Build with `cargo build --locked -p ferrink-worker --features javascript` and start `pdf-worker --native --trusted-javascript /absolute/path/file.html`. The option authorizes only the exact absolute path approved by the operator, with bytes pinned at startup; changed bytes are denied. Other paths remain static. Assets, profile, session and delegation cannot be combined with this option. Both classic and `--job-protocol` modes are supported. Use trusted local files only; use a process supervisor for cancellation.

## Fixed text stamp

Repeat a plain text stamp on every page without reserving space in the flow. Use a direct block `div` child of `body` with explicit nonnegative absolute `left` and `top` offsets from each page’s content area, including facing margins. The single left-aligned line must fit. Use automatic sizing, zero margins and padding, no decoration, ID, child elements, columns, breaks or opposite offsets. Strict mode rejects unsupported stamp geometry. Compatible mode diagnoses it and keeps the block in flow. Text repeats in extraction and can overlap content. No general stacking, transparency or rotation. Keep other body content in blocks. Use a plain `body` without an ID, margins, padding or background.

```sh
echo '<div style="position:fixed;left:120pt;top:5pt;color:red">DRAFT</div><p>A</p><p style="break-before:page">B</p>' | ferrink render - -o stamp.pdf --strict
python tests/fixed_stamp.py target/debug/ferrink
```

## Relative positioning

Adds `position: relative` on direct children of `body` that are blocks with inline content (#35). Each fragment moves without changing breaks or sibling positions. Use `top`, `right`, `bottom` and `left` with `auto`, zero or signed absolute lengths. Nested blocks, columns, percentages, stacking, Flex, Grid and absolute and fixed positioning remain out of scope. Overlap or clipping at page edges is possible.

```sh
echo '<div style="position:relative;left:16px;top:6pt">A</div><div>B</div>' | ferrink inspect - --strict
```

## Page-specific margin-box content

Rules `@page :first`, `@page :left` and `@page :right` can override only `content` in six boxes: `@top-left`, `@top-center`, `@top-right`, `@bottom-left`, `@bottom-center` and `@bottom-right`. Literals and `counter(page)`/`counter(pages)` are accepted; `none` and `normal` suppress the box. Style comes from the base box. Precedence is `:first` > side > base; the last rule wins within a selector. Use separate rules from facing margins. Sides require an LTR root (#49); `!important` on overrides is unsupported. Important style declarations inside base margin boxes are unsupported and diagnosed.

```sh
echo '<style>@page {margin:30pt; @bottom-center {content:counter(page)}} @page :first {@bottom-center {content:none}} @page :left {@top-left {content:"Book"}} @page :right {@top-right {content:"Chapter"}} p {break-before:page}</style><p>A</p><p>B</p><p>C</p>' | ferrink render - -o book.pdf --strict --deterministic

```

## Opt-in inline JavaScript

Build with `cargo build --locked -p ferrink-cli --features javascript` and pass `--javascript` to `render` or `inspect`; for the library, build with the feature and set `RenderOptions.javascript = true`. Use trusted inputs only. After parsing, embedded QuickJS runs classic inline scripts in document order and drains microtasks after each script. `document.getElementById` can change `textContent` only on existing `div`, `span` or `p` elements with zero children or one text node. Local events use `new Event(type)`, `addEventListener(type, callback)` and `dispatchEvent` without propagation. External scripts are rejected. Network, files, timers, modules, `Date` and `Math.random` are unavailable. A promise rejection without an immediate handler fails the job. Each document gets a fresh runtime with a 250 ms cooperative interrupt, 16 MiB JS heap and 256 KiB stack. This is not a production sandbox; the worker requires explicit authorization for JavaScript.

```sh
cargo build --locked -p ferrink-cli --features javascript
printf '%s' '<p id="name">Before</p><script>document.getElementById("name").textContent = "After";</script>' > inline.html
target/debug/ferrink render inline.html -o inline.pdf --javascript
```

## Column flex

The `display: flex; flex-direction: column` subset requires both declarations in the same declaration block. The container must be a direct child of `body`, with direct leaf block children containing inline content and automatic sizes. `gap` accepts absolute lengths. Growth, shrinkage, wrapping, row direction, alignment and Grid are outside this subset (#35).

```sh
cat > flex.html <<'HTML'
<style>.stack { display: flex; flex-direction: column; gap: 10pt; } .stack > div { margin: 0; }</style>
<div class="stack"><div>First</div><div>Second</div></div>
HTML
ferrink render flex.html -o flex.pdf --strict
```

## Rust library and `ferrink` CLI

The `ferrink` crate provides the narrow public Rust facade (`render_html`, `Engine`, `EngineBuilder`, `RenderInput`, `RenderOptions`, `CompatibilityMode::{Strict, Compatible}`, `LayoutReport`, `validate_pdf`, `coverage_matrix`) without exposing internal pipeline representations:

```rust
use ferrink::{Engine, RenderInput, RenderOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = ferrink::render_html("<h1>Olá, Ferrink!</h1>")?;
    std::fs::write("hello.pdf", pdf.as_bytes())?;

    let engine = Engine::builder().build();
    let input = RenderInput::from_bytes("<p>Configured render</p>".as_bytes());
    let output = engine.render(&input, &RenderOptions::default())?;
    std::fs::write("output.pdf", output.pdf.as_bytes())?;
    Ok(())
}
```

The public facade exposes `CancelToken`, `Engine::render_isolated`, and `security` policies. Inspection honors cancellation, deadlines, and tenant cache isolation.

The standalone `ferrink` CLI offers subcommands for single-document conversion, layout sidecar inspection, basic PDF screening, and capability coverage:

```bash
cargo run --locked -p ferrink-cli -- render input.html -o output.pdf --strict \
  --diagnostics-json diag.json --layout-json layout.json --preview-svg-dir previews/
cargo run --locked -p ferrink-cli -- inspect input.html -o layout.json --compatible
cargo run --locked -p ferrink-cli -- validate output.pdf --json
cargo run --locked -p ferrink-cli -- validate output.pdf --iso32000 --json
cargo run --locked -p ferrink-cli -- coverage --json
```

SVG previews are approximate: clipping is omitted, non-JPEG images use placeholders, gradients are approximated, and text uses viewer fonts. Preview diagnostics report the first three limitations; PDF output is unaffected.

`validate` screens framing and classic cross-reference offsets only. A passing report does not prove structural validity or standards conformance; xref streams are rejected. Use independent PDF readers for validation. Add `--iso32000` to parse the cross-reference chain (tables and streams), object streams, stream lengths, references, the page tree, and font descriptors structurally; see the [ISO 32000 conformance guide](iso32000-conformance.md).

For CLI rendering and inspection, stdin is bounded by the default 16 MiB HTML input limit. The PDF screening command reads at most 256 MiB from a file or stdin.

Within the workspace, `render-core` remains the internal implementation crate (`Engine::render` drops intermediate representations between stages; `Engine::render_debug` retains `PipelineArtifacts` for micro/macro IR tests). Crates remain unpublished (`publish = false`) and pre-1.0 prior to the tagged `v0.1` release. `NativeRenderer` implements `Renderer` for an explicitly authorized file path and shares an immutable bundled `FontCatalog` and a bounded content-addressed mutable cache across ordinary jobs; tenant-scoped and isolated renders use a fresh cache.

### native capabilities and explicit limits

- **Pipeline:** 8 separated stages (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`) producing inspectable IR snapshots (`PipelineArtifacts`) and typed errors (`RenderError` with `ErrorCode`, `PipelineStage`, `SourceLocation`, and `Diagnostic` list).
- **Inputs & encodings:** `RenderInput::HtmlBytes` and `RenderInput::HtmlFile` with explicit or auto-detected encodings (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), BOM detection, and `<meta charset>` scanning. Invalid encodings, NUL bytes, and unsupported control characters fail with typed errors.
- **Diagnostics & strict mode:** distinguishes `Supported`, `IgnoredByStandard` (unknown CSS properties and invalid CSS values ignored per CSS specification), `Unsupported` (valid web features outside the supported scope, including unapplied declarations whose selector matches zero elements), and `Error`. `CompatibilityMode::Strict` (the default) fails closed on any layout-affecting `Unsupported` or `Error` diagnostic.
- **HTML & CSS subset (native):** covers document, text, list, and table elements (`html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `img`, `svg`, `a`, `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` with `colspan`/`rowspan`), selectors (`*`, type, `.class`, `#id`, combinators ` `, `>`, `+`, `~`, attributes, `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty`), inline `style`, specificity, `!important`, inheritance, `font` shorthand, `font-family`, `font-size` (`pt`/`px`/`mm`/`cm`/`in`/`em`/`%`), `font-weight`, `font-style` (plus synthetic oblique `-12 deg`), `line-height`, `white-space`, `text-align` (`left`/`center`/`right`/`justify`), `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align` (including `sub`/`super`), `color`, `opacity`, `display` (`block`/`inline`/`inline-block`/`list-item`/`table`/`none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background`/`background-color`, `border*` (`solid`/`dashed`/`dotted`/`double`), `border-radius`, `border-collapse`, `border-spacing`, `orphans`, `widows`, `column-count`/`column-width`/`column-gap`/`column-rule`, `table-layout`, `break-before`/`break-after`/`break-inside: auto|avoid|page`, `@page` (`size`, `margin`, `@top-*`/`@bottom-*` with `counter(page)` and `counter(pages)`), `@font-face`, and `direction: ltr`. Query `render_core::coverage_matrix()` or see the [compatibility matrix](compatibility.md).
- **Fonts, media, navigation & PDF:** bundles 11 pinned open-license TrueType faces (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) recorded in [assets/fonts/MANIFEST.json](../../assets/fonts/MANIFEST.json) plus custom `@font-face` faces. Shapes text with `harfrust`, breaks lines with UAX #14 (`unicode-linebreak`), embeds PNG (including `/SMask` alpha transparency) and JPEG images, emits pure-vector SVG graphics (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, transforms, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`), embeds every used font compressed with `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`), and emits ISO 32000-2 `/ToUnicode` CMaps, internal (`#id`) and external (`https://`, `http://`, `mailto:`) `/Annots` links, hierarchical `/Outlines` bookmarks (controlled by `PageOptions::generate_bookmarks`), and `/Info` metadata (`author`, `subject`, `keywords`) using `RenderOptions::clock`.
- **Security & limits:** external resources are denied by default (`DenyAllResolver`); `AuthorizedFileResolver` permits only explicitly whitelisted canonical file paths or directory scopes via `AuthorizedFileResolver::with_directory`. Cooperative bounds (`RenderLimits`) cap input bytes (16 MiB), DOM nodes (200,000), DOM depth (256), CSS bytes (2 MiB), pages (1,000), shaped glyphs (2,000,000), SVG nodes/depth, decompressed images, PDF bytes (128 MiB), and secondary resources (4 MiB). OS-level sandboxing is still required when processing untrusted inputs.

The paginator repeats table headers and splits oversized body rows between cell lines, honoring `orphans`/`widows`, multi-column balancing, and `display: inline-block` flows. Pagination returns an unsupported-feature error if a repeated header leaves no room for the body or if an individual line cannot fit below it. Remaining features include Flex beyond the column subset, Grid beyond this subset, scripts beyond the inline subset/forms/canvas, PDF/A and PDF/UA profiles, and full Unicode bidi.

Blocks and boundaries between body rows support `break-before` and `break-after` with `page`, `avoid`, or `avoid-page`. Blocks and tables support `break-inside: avoid`. The legacy `page-break-*` aliases and a single adjacent sibling combinator (`A + B`) are supported.

For the independent two-reader PDF gate and `invoice` differential gate against WeasyPrint, install `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`, `weasyprint==70.0`) in an isolated environment, build `pdf-worker`, and run:

```bash
cargo build --locked --release -p ferrink-worker
python tests/native_pdf_validation.py
python tests/fidelity/invoice.py --output runs/invoice-report.json
python tests/fidelity/table.py --output runs/tables
python tests/table_fidelity.py --output runs/table-fidelity
python tests/real_document_validation.py --output runs/real-documents-report.json
```

The gates validate structure, embedded fonts, `/ToUnicode`, images (`/SMask`), vector SVG operators, `/Annots` links, `/Outlines` bookmarks, `/Info` metadata, text extraction, search, raster parity, negative reader failures, strict-mode rejections, and persistent-session determinism across `pypdf` and Google PDFium (`pypdfium2`), plus Poppler `pdftotext` when installed.

## Persistent worker

Build with `cargo build --locked -p ferrink-worker`, then start `target/debug/pdf-worker --native` (pass `--allow-asset-dir DIR` only when local relative stylesheets, images, or `@font-face` files inside `DIR` are explicitly trusted). In the default benchmark mode, send JSON lines with absolute paths and read the decimal length and PDF bytes as specified in the [protocol](worker-protocol.md); an input or rendering failure terminates the process. Pass `--job-protocol` (`target/debug/pdf-worker --native --job-protocol`) to use the resilient per-job framing (`ferrink-job-v1`), which returns structured per-job error and diagnostic headers without terminating the worker session. `--delegate` integrates another process and is not native rendering.

## Other languages

Bindings for Python, JavaScript/TypeScript, C, Java, Go and .NET are planned and unavailable. Any language that can start subprocesses can implement the documented protocol; this is not an official SDK. Language-specific examples will be added and tested with each integration.

The Rust library provides `Engine::render_profiled` for stage timings and document text metrics. Its `measurement_cache` argument enables or disables the bounded, per-render width cache for comparison. Ordinary renders use the cache.

Page margin text must fit its top or bottom margin and its horizontal space. The renderer reports a fragmentation error if margin text would overflow or overlap another box in the same margin.

## Production worker, sandbox, and release tools

For persistent production integration with per-job error recovery, backpressure, cancellation, deterministic output, retries, Prometheus/JSON metrics, and sanitized JSON logging, run the session protocol (`--session`) or wrap execution in the OS sandbox (`--sandbox`):

```bash
target/release/ferrink render input.html -o output.pdf --deterministic
target/release/pdf-worker --session --native --max-in-flight 4 --log-json --deterministic \
  --ops-max-attempts 2 --metrics-file runs/metrics.json --metrics-prometheus-file runs/metrics.prom
target/release/pdf-worker --sandbox --job-dir /tmp/job1 --require-net-ns -- target/release/pdf-worker --native
python -m bench.release generate-sbom --output runs/sbom.cdx.json
python -m bench.release rollout --binary target/release/pdf-worker --output runs/rollout-audit.json
```

In Rust, `RenderOptions::subset_fonts` defaults to `true`, embedding deterministic TrueType font subsets containing only used glyphs and composite dependencies (non-TrueType or malformed fonts fall back to full embedding; set `subset_fonts = false` to embed full fonts when `deterministic` is `false`). Set `RenderOptions::deterministic = true` for bit-reproducible output (canonical `BTreeMap` resource ordering, volatile timestamp stripping, normalized `/Producer` and `/Creator`, deterministic SHA-256 `/ID`, and forced deterministic TrueType subsetting). Use `ferrink::security::sanitize_for_log` to redact credentials, tokens, URIs, emails, CPFs, SSNs, and Luhn-valid card numbers before emitting operational logs.

See [Resilience and Production Integration](resilience-production.md) for security policies, limits, and SLOs.

## Facing pages

The `@page :left` and `@page :right` subset accepts an explicit `margin-left` and `margin-right` pair in each rule, using nonnegative absolute lengths. Each rule’s horizontal total must equal the base margin total. With LTR progression, odd pages are `:right` and even pages are `:left`. Base-rule counters and margin boxes continue to apply. Vertical margin or size overrides, other styles in side margin boxes, and named pages are unsupported. This does not complete M9 (#9).

Side rules with `!important` are diagnosed as unsupported. With RTL root direction, `dir="auto"` or an uncertain cascade, strict mode fails and compatible mode uses base margins with a diagnostic.

```sh
cat > facing.html <<'HTML'
<style>
@page { margin: 20pt; }
@page :left { margin-left: 30pt; margin-right: 10pt; }
@page :right { margin-left: 10pt; margin-right: 30pt; }
</style>
<p>Page 1</p><p style="break-before: page">Page 2</p>
HTML
ferrink render facing.html -o facing.pdf --strict
```

## Page size

The native `@page size` accepts `auto`, `portrait` or `landscape` using the configured page size; one positive length produces a square, and two positive lengths set width and height. Named sizes are `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal`, and `ledger`; an orientation may precede or follow a name. Invalid values are ignored with a diagnostic. Named page selectors remain unsupported. See the [runnable example](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

```sh
ferrink render crates/core/engine/examples/publishing/page-size.html -o page-size.pdf
```

## Print geometry (Rust API)

Set `options.page.print` to `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (import `ferrink::options::PrintOptions`). The page size is the trim size. A uniform bleed of 0–144 pt expands `/BleedBox`; crop marks add 18.125 pt outside the bleed, with 12 pt black lines separated from the bleed edge by 6 pt. These settings apply to every page and leave pagination and link coordinates unchanged. Invalid or non-finite bleed fails rendering. The engine does not extend artwork beyond the trim edge; authors must not assume this creates printable bleed. CSS `bleed` and `marks`, ICC color conversion, CMYK conversion, separations and professional preflight remain unsupported. This is not a PDF/X or print-production compliance claim.

```rust
use ferrink::options::{PrintOptions, RenderOptions};

let mut options = RenderOptions::default();
options.page.print = PrintOptions { bleed_pt: 9.0, crop_marks: true };
```

## Optional Rust XML attachment

Set `RenderOptions::xml_attachment` to an `XmlAttachment` containing a plain ASCII `.xml` filename, nonempty bytes, and an `XmlRelationship` (`Source`, `Data`, `Alternative`, or `Supplement`). The filename must contain only ASCII letters, digits, `.`, `_`, or `-` and be at most 255 bytes. Attachment bytes are limited by `max_resource_bytes` and `max_pdf_bytes`. The emitter stores bytes unchanged, adds an embedded-file name tree and catalog `/AF`, and retains named destinations. The caller must validate XML, schema, invoice semantics, and the required relationship. This does not implement a Factur-X/ZUGFeRD profile. Profile checks and independent veraPDF and fiscal-validator evidence are still required. No conformance is claimed.

For an experimental PDF/A-3b candidate, set `RenderOptions::pdfa3b_rgb_icc` to caller-supplied RGB ICC bytes. This emits XMP and an ICC output intent; ICC alone omits PDF/A identification. Only the ICC header is checked; validate the profile and each resulting document independently. This does not establish PDF/A conformance. `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf` is a runnable example.

On Linux, verify 2,000 numbered landscape pages with two readers and record elapsed time and peak memory in a new directory.

```bash
cargo build --locked -p render-core --example long_document
python tests/long_document_validation.py target/debug/examples/long_document runs/book
```

Logical `text-align: start|end` follows each paragraph’s resolved direction, including inherited values and `dir="auto"`. Flexbox, Grid, positioned boxes, CSS custom properties, `unicode-bidi` and logical box properties remain incomplete. Strict mode reports recognized unsupported features in ordinary style rules; @page and margin-box variable diagnostics remain incomplete; this does not establish WPT or full M8 conformance.

```html
<p dir="rtl" style="text-align: start">שלום Hello</p>
```

## CSS variables

Use custom properties in ordinary rules and inline styles. `color`, `font-size`, `width`, `margin-left`.

Define global tokens on `:root`, `html:root` or `html`. The pseudo-class matches only the document element and has class specificity. Descendants inherit computed tokens, color and font size from the root. The engine creates no root layout box. Selectors combining `:root` with combinators and root dimensions using `var()` receive diagnostics. Strict mode rejects uses diagnosed as unsupported. Compatible mode reports them and continues.

`font-size: ...rem` is not yet supported. When that declaration wins the cascade, strict mode rejects it and compatible mode reports a diagnostic and inherits the parent font size. Overridden declarations do not produce this diagnostic.

```css
:root { --brand: #004488; --size: 12pt; color: var(--brand); font-size: var(--size) }
p { color: var(--accent, var(--brand)); font-size: var(--size) }
```

Names are case sensitive. The cascade accounts for specificity, order and `!important`. Each element inherits values already computed on its parent. Even references in unused fallbacks count toward cycle detection. A cycle invalidates its members. A missing or cyclic variable takes the available fallback. A defined value of the wrong type bypasses the fallback. If the winning declaration is invalid at computed-value time, color and font size inherit, width becomes `auto` and the left margin becomes zero.

Use one simple value or a complete `var()` call. Limits are 64 names per element, 128 bytes per ASCII name, 1,024 bytes per value and 16 nested calls per expression. The integration excludes concatenation, lists, `calc()`, direction, `@page` and margin boxes. Keep these declarations literal.

Compare two pages with Chromium, including a fixed stamp, links and colors.

```sh
python tests/design_tokens.py target/debug/ferrink
python tests/design_tokens.py target/debug/ferrink --root
```
