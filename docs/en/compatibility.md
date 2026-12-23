# Engine compatibility matrix

**English** · [Português (Brasil)](../compatibility.md) · [Español](../es/compatibility.md)

This matrix summarizes the features supported by the native `render-core` engine, features ignored according to CSS standards (`IgnoredByStandard`), and features that remain planned for later milestones (`CompatibilityMode::Strict` fails closed when a layout-affecting unsupported feature or disallowed resource is encountered). Programmatic callers can inspect the versioned list returned by `render_core::coverage_matrix()`.

> **Bidi note:** The native engine now supports UAX #9 visual run reordering (`unicode-bidi`), `harfrust` RTL shaping (Arabic contextual joining/ligatures), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl`, default right alignment for RTL paragraphs, and logical `text-align: start|end`, allowing the unmodified corpus `typography` fixture to pass against WeasyPrint 70.0. CSS `unicode-bidi` overrides and logical box properties (`margin-inline`, `padding-inline`, `border-inline`) remain planned for the modern static CSS and bidi milestone.

> Logical `text-align: start|end` follows each paragraph’s resolved direction, including inherited values and `dir="auto"`. Flexbox, Grid, positioned boxes, CSS custom properties, `unicode-bidi` and logical box properties remain incomplete. Strict mode reports recognized unsupported features in ordinary style rules; @page and margin-box variable diagnostics remain incomplete; this does not establish WPT or full M8 conformance.


The isolated typography measurement is recorded in [the evidence](../../tests/evidence/typography-m8.txt); it does not close M8.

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

Use `ferrink render input.html -o output.pdf --pdfua1-candidate` or set `RenderOptions::pdfua1_candidate = true`. This subset accepts plain or single-link `h1`–`h6` and `p` elements directly under `body`. It requires a title and `html` `lang`, considers each block’s language, and rejects unsupported or mismatched text runs, images, tables, lists and other generated content. It emits a marked `Document` tree and PDF/UA-1 identification for validation. This does not establish conformance; human technical review remains pending.

A paragraph or heading can contain one `a` as its sole child with visible text in a single line and one painted text run. Use an unambiguous internal `#id` or a simple HTTPS URL. Mixed text, nested elements and multiple links per block are outside this subset. Check label meaning, language, focus and destination manually with a screen reader and keyboard. Set `color:black` on links because the default blue is rejected. Use unique document IDs and URLs with a lowercase `https://` prefix, simple ASCII host, no credentials and valid percent escapes. Decorative link underlines are marked as artifacts.

```html
<p><a style="color:black" href="https://example.com/trains">Train schedules</a></p>
```

Simple text and counters in supported `@page` header and footer boxes are marked as pagination artifacts outside the reading order. Keep essential information in the body. Viewer page labels still follow unambiguous printed folios. Validate each PDF externally and review the reading order, repeated content and navigation with a screen reader and keyboard.

## PDF/A-3b candidate identification

Use `ferrink render input.html -o output.pdf --pdfa3b-candidate RGB.icc` to explicitly enable the candidate. The option sets `RenderOptions::pdfa3b_rgb_icc` and `RenderOptions::pdfa3b_identification = true`. XMP mirrors `/Info` metadata and includes `pdfaid:part` 3 and `pdfaid:conformance` B only with explicit identification. ICC alone adds no identification. This does not guarantee conformance; validation and specialist review gates remain open.

## Trusted JavaScript in the worker

Build with `cargo build --locked -p ferrink-worker --features javascript` and start `pdf-worker --native --trusted-javascript /absolute/path/file.html`. The option authorizes only the exact absolute path approved by the operator, with bytes pinned at startup; changed bytes are denied. Other paths remain static. Assets, profile, session and delegation cannot be combined with this option. Both classic and `--job-protocol` modes are supported. Use trusted local files only; use a process supervisor for cancellation.

## Support status

| Area | Feature | Status | Notes |
|---|---|---|---|
| Input & encodings | `RenderInput::HtmlBytes`, `HtmlFile` | Supported | UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM, `<meta charset>` |
| HTML structure & text | `html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `a` | Supported | Metadata extracted from `<meta name="author|subject|description|keywords">` |
| HTML tables | `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | Supported | `colspan`, `rowspan`, `border-collapse: collapse\|separate`, `border-spacing`, repeated `thead` headers, split oversized rows |
| Images & assets | `<img>` (PNG, JPEG, SVG), `@font-face`, relative paths, `data:` URIs | Supported | `/SMask` PNG alpha transparency, aspect ratio preservation, content-addressed cache (`AssetCache`) |
| Vector SVG | Inline `<svg>` and external SVG files | Supported | `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (`M/L/H/V/C/S/Q/T/A/Z`), transforms, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`; `<script>` and DTD/`ENTITY` rejected |
| Opt-in inline JavaScript | `<script>` | Partial | Build with `cargo build --locked -p ferrink-cli --features javascript` and pass `--javascript` to `render` or `inspect`; for the library, build with the feature and set `RenderOptions.javascript = true`. Use trusted inputs only. After parsing, embedded QuickJS runs classic inline scripts in document order and drains microtasks after each script. `document.getElementById` can change `textContent` only on existing `div`, `span` or `p` elements with zero children or one text node. Local events use `new Event(type)`, `addEventListener(type, callback)` and `dispatchEvent` without propagation. External scripts are rejected. Network, files, timers, modules, `Date` and `Math.random` are unavailable. A promise rejection without an immediate handler fails the job. Each document gets a fresh runtime with a 250 ms cooperative interrupt, 16 MiB JS heap and 256 KiB stack. This is not a production sandbox; the worker requires explicit authorization for JavaScript. [CLI](usage.md) |
| CSS selectors | `*`, type, `.class`, `#id`, lists, combinators (` `, `>`, `+`, `~`), attributes (`=`, `~=`, `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty` | Supported | Cascade specificity, `!important`, inline `style`, inheritance |
| CSS typography & decoration | `font` shorthand, `font-family`, `font-size`, `font-weight`, `font-style`, `line-height`, `white-space`, `text-align` (`left\|center\|right\|justify\|start\|end`), `color`, `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align: sub\|super`, `opacity` | Supported | Bundled fonts (`assets/fonts/MANIFEST.json`) + `@font-face`; synthetic oblique (`-12 deg` skew) when native italic face is absent |
| CSS layout & pagination | `display` (`block\|inline\|inline-block\|list-item\|table\|none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background-color`, `border*` (`solid\|dashed\|dotted\|double`), `border-radius`, `orphans`, `widows`, `column-count`, `column-width`, `column-gap`, `column-rule`, `break-before/after/inside` (`auto\|avoid\|page`), `@page` margin boxes | Supported | `@page size`, margins, `@top-*`/`@bottom-*` with `counter(page)` and `counter(pages)`; legacy `page-break-*` aliases |
| CSS ignored features | Unknown CSS properties and invalid property values | IgnoredByStandard | Recorded as diagnostics without failing `Strict` mode |
| PDF navigation & output | Links, bookmarks, metadata, fonts | Supported | Internal `#id` (`/Dest`) and external `https://`, `http://`, `mailto:` (`/URI`) annotations; hierarchical `/Outlines` from `h1`–`h6`; `/Info` metadata; embedded Type0/CIDFontType2 (subsetted by default via `RenderOptions::subset_fonts`) + `/ToUnicode`; `javascript:` and broken `#id` fail in `Strict` mode |
| Security & limits | Resource policy & cooperative limits | Supported | `DenyAllResolver` default; `AuthorizedFileResolver::with_directory` canonical directory confinement; traversal, oversized decoded images, SVG recursion, `max_table_cells` (200,000), and DOM/CSS/glyph/page bounds enforced; 5 `cargo-fuzz` targets with corpora, stable regressions, and OSS-Fuzz config under `fuzz/` |
| Deterministic mode & privacy by design | `RenderOptions::deterministic`, `ferrink render --deterministic`, `sanitize_for_log` | Supported | Pure-Rust deterministic TrueType subsetting, canonical `BTreeMap` resource ordering, volatile timestamp stripping, SHA-256 `/ID`, offline-by-default execution, and LGPD/GDPR redaction verified locally on Linux and byte-identical across Linux, Windows, macOS, and `wasm32-wasip1` in CI run `51025106528`; separate textual/structural/visual fidelity audited in `tests/evidence/pilot-report.json` |
| Facing pages | `@page :left`, `@page :right` | Partial | An explicit pair of nonnegative absolute horizontal margins per rule; total must match the base. Odd pages are right and even pages left in LTR progression; no vertical or size overrides, other side-box styles, or named pages. [CLI](usage.md) |
| Fixed text stamp | `position: fixed` | Partial | Repeat a plain text stamp on every page without reserving space in the flow. `body > div`, `left` + `top`. [CLI](usage.md) |
| Relative positioning | `position: relative` | Partial | Each fragment moves without changing breaks or sibling positions. Use `top`, `right`, `bottom` and `left` with `auto`, zero or signed absolute lengths. Nested blocks, columns, percentages, stacking, Flex, Grid and absolute and fixed positioning remain out of scope. Overlap or clipping at page edges is possible. [CLI](usage.md) |
| Column flex | `display: flex; flex-direction: column` | Partial | The `display: flex; flex-direction: column` subset requires both declarations in the same declaration block. The container must be a direct child of `body`, with direct leaf block children containing inline content and automatic sizes. `gap` accepts absolute lengths. Growth, shrinkage, wrapping, row direction, alignment and Grid are outside this column-flex subset (horizontal flex wrap and equal-track Grid have their own documented subsets above; `#35`). [CLI](usage.md) |
| CSS Flexbox, Grid & modern static CSS | `display: grid`, `var(--*)`, `calc()`, `position: absolute\|fixed` | Partial | Single-value variables in four properties. See [usage](usage.md). Math functions and page rule diagnostics remain incomplete. `:root` The root supports tokens and passes computed `color` and `font-size` to descendants. |
| Bidi / RTL | `dir="ltr\|rtl\|auto"`, CSS `direction: ltr\|rtl`, Arabic/Hebrew UAX #9 run reordering | Partial | Visual run reordering (`unicode-bidi`), `harfrust` RTL shaping, and default right alignment pass unmodified `typography` against WeasyPrint 70.0; CSS `unicode-bidi` and logical box properties (`margin-inline`, `padding-inline`, `border-inline`) remain planned |
| Compatibility modes & layout sidecar | `CompatibilityMode::Strict`, `CompatibilityMode::Compatible`, structured JSON `LayoutReport` sidecar, approximate display-list `SVG` page previews | Partial | Available via `ferrink` facade and `ferrink render` / `ferrink inspect`; `PNG` raster preview export remains planned |
| Public Rust facade, CLI & worker recovery | `ferrink` crate (`render_html`, `Engine::builder`), `ferrink` CLI (`render`, `inspect`, `validate`, `coverage`), `pdf-worker --job-protocol` | Supported | Crates keep `publish = false` prior to `v0.1`; external-PDF `ferrink merge` remains planned post-consolidation |
| Scripting & interactive media | `<canvas>`, `<video>`, `<audio>`, `<form>`, `<input>`, `<iframe>` | Planned | Diagnosed as `Unsupported`; fails closed in `Strict` mode |
| ISO 32000 structural screening | `validate_pdf_iso32000`, `ferrink validate --iso32000` | Partial | Classic xref tables/streams, object streams, `/Prev` chains, stream lengths, references, trailer `/Size`, page-tree counts, font descriptors, and color spaces; see the [ISO 32000 conformance guide](iso32000-conformance.md). Full clause conformance remains planned. The clause matrix covers native findings. The macro gate checks selected mandatory Arlington entries in both editions. |
| Specialized PDF & fiscal profiles | PDF/A (1–4), Factur-X/ZUGFeRD XML, PDF/UA (1–2 / EAA), PAdES signatures | Planned | Archival, regulatory accessibility, hybrid fiscal XML, and digital signature workflows remain planned |
| WebAssembly & language bindings | `wasm32` / WASI, C ABI, Ferrink SDK (Python, JS/TS, Java, Go, .NET) | Planned | Rust `ferrink`, `render-core`, and `pdf-worker` run today; WASM, C ABI, and language bindings remain planned |

## Page-specific margin-box content

Rules `@page :first`, `@page :left` and `@page :right` can override only `content` in six boxes: `@top-left`, `@top-center`, `@top-right`, `@bottom-left`, `@bottom-center` and `@bottom-right`. Literals and `counter(page)`/`counter(pages)` are accepted; `none` and `normal` suppress the box. Style comes from the base box. Precedence is `:first` > side > base; the last rule wins within a selector. Use separate rules from facing margins. Sides require an LTR root (#49); `!important` on overrides is unsupported.

## Validation evidence

Native capabilities are verified against two independent PDF readers (`pypdf` 7.3.1 strict mode and `pypdfium2` 5.15.2) and calibrated against WeasyPrint 70.0:

- `python tests/native_pdf_validation.py`
- `python tests/fidelity/invoice.py --output runs/invoice/report.json`
- `python tests/fidelity/table.py --output runs/tables`
- `python tests/table_fidelity.py --output runs/table-fidelity`
- `python tests/real_document_validation.py --output runs/real-documents/report.json`

The versioned real-document catalog lives in [tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json) with frozen differential and negative-check gates in [tests/real_document_thresholds.json](../../tests/real_document_thresholds.json) and the static invoice profile matrix in [tests/invoice_profile.json](../../tests/invoice_profile.json) (see [static invoice profile](invoice-profile.md)).

## Facing pages

The `@page :left` and `@page :right` subset accepts an explicit `margin-left` and `margin-right` pair in each rule, using nonnegative absolute lengths. Each rule’s horizontal total must equal the base margin total. With LTR progression, odd pages are `:right` and even pages are `:left`. Base-rule counters and margin boxes continue to apply. Vertical margin or size overrides, other styles in side margin boxes, and named pages are unsupported. This does not complete M9 (#9).

## Page size

The native `@page size` accepts `auto`, `portrait` or `landscape` using the configured page size; one positive length produces a square, and two positive lengths set width and height. Named sizes are `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal`, and `ledger`; an orientation may precede or follow a name. Invalid values are ignored with a diagnostic. Named page selectors remain unsupported. See the [runnable example](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

## Print geometry (Rust API)

Set `options.page.print` to `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (import `ferrink::options::PrintOptions`). The page size is the trim size. A uniform bleed of 0–144 pt expands `/BleedBox`; crop marks add 18.125 pt outside the bleed, with 12 pt black lines separated from the bleed edge by 6 pt. These settings apply to every page and leave pagination and link coordinates unchanged. Invalid or non-finite bleed fails rendering. The engine does not extend artwork beyond the trim edge; authors must not assume this creates printable bleed. CSS `bleed` and `marks`, ICC color conversion, CMYK conversion, separations and professional preflight remain unsupported. This is not a PDF/X or print-production compliance claim.

Set `RenderOptions::xml_attachment` to an `XmlAttachment` containing a plain ASCII `.xml` filename, nonempty bytes, and an `XmlRelationship` (`Source`, `Data`, `Alternative`, or `Supplement`). The filename must contain only ASCII letters, digits, `.`, `_`, or `-` and be at most 255 bytes. Attachment bytes are limited by `max_resource_bytes` and `max_pdf_bytes`. The emitter stores bytes unchanged, adds an embedded-file name tree and catalog `/AF`, and retains named destinations. The caller must validate XML, schema, invoice semantics, and the required relationship. This does not implement a Factur-X/ZUGFeRD profile. Profile checks and independent veraPDF and fiscal-validator evidence are still required. No conformance is claimed.

For an experimental PDF/A-3b candidate, set `RenderOptions::pdfa3b_rgb_icc` to caller-supplied RGB ICC bytes. This emits XMP and an ICC output intent; ICC alone omits PDF/A identification. Only the ICC header is checked; validate the profile and each resulting document independently. This does not establish PDF/A conformance. `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf` is a runnable example.
