# Engine compatibility matrix

**English** · [Português (Brasil)](../compatibility.md) · [Español](../es/compatibility.md)

This matrix summarizes the features supported by the native `render-core` engine, features ignored according to CSS standards (`IgnoredByStandard`), and features that remain planned for later milestones (`CompatibilityMode::Strict` fails closed when a layout-affecting unsupported feature or disallowed resource is encountered). Programmatic callers can inspect the versioned list returned by `render_core::coverage_matrix()`.

> **Bidi caveat:** Full approval of the upstream corpus `typography` fixture requires right-to-left (RTL) Arabic bidirectional layout (`dir="rtl"`, Arabic characters). Bidirectional script reordering is planned for the web-compatibility work item; in `CompatibilityMode::Strict`, `dir="rtl"` and RTL scripts fail closed with `bidi-rtl-unsupported`. All Latin/Cyrillic/Greek typography features in `typography_ltr` are supported and verified against WeasyPrint 70.0.

## Support status

| Area | Feature | Status | Notes |
|---|---|---|---|
| Input & encodings | `RenderInput::HtmlBytes`, `HtmlFile` | Supported | UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM, `<meta charset>` |
| HTML structure & text | `html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `a` | Supported | Metadata extracted from `<meta name="author|subject|description|keywords">` |
| HTML tables | `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | Supported | `colspan`, `rowspan`, `border-collapse: collapse\|separate`, `border-spacing`, repeated `thead` headers, split oversized rows |
| Images & assets | `<img>` (PNG, JPEG, SVG), `@font-face`, relative paths, `data:` URIs | Supported | `/SMask` PNG alpha transparency, aspect ratio preservation, content-addressed cache (`AssetCache`) |
| Vector SVG | Inline `<svg>` and external SVG files | Supported | `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (`M/L/H/V/C/S/Q/T/A/Z`), transforms, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`; `<script>` and DTD/`ENTITY` rejected |
| CSS selectors | `*`, type, `.class`, `#id`, lists, combinators (` `, `>`, `+`, `~`), attributes (`=`, `~=`, `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty` | Supported | Cascade specificity, `!important`, inline `style`, inheritance |
| CSS typography & decoration | `font` shorthand, `font-family`, `font-size`, `font-weight`, `font-style`, `line-height`, `white-space`, `text-align` (`left\|center\|right\|justify`), `color`, `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align: sub\|super`, `opacity` | Supported | Bundled fonts (`assets/fonts/MANIFEST.json`) + `@font-face`; synthetic oblique (`-12 deg` skew) when native italic face is absent |
| CSS layout & pagination | `display` (`block\|inline\|inline-block\|list-item\|table\|none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background-color`, `border*` (`solid\|dashed\|dotted\|double`), `border-radius`, `orphans`, `widows`, `column-count`, `column-width`, `column-gap`, `column-rule`, `break-before/after/inside` (`auto\|avoid\|page`), `@page` margin boxes | Supported | `@page size`, margins, `@top-*`/`@bottom-*` with `counter(page)` and `counter(pages)`; legacy `page-break-*` aliases |
| CSS ignored features | Unknown CSS properties and invalid property values | IgnoredByStandard | Recorded as diagnostics without failing `Strict` mode |
| PDF navigation & output | Links, bookmarks, metadata, fonts | Supported | Internal `#id` (`/Dest`) and external `https://`, `http://`, `mailto:` (`/URI`) annotations; hierarchical `/Outlines` from `h1`–`h6`; `/Info` metadata; embedded Type0/CIDFontType2 + `/ToUnicode`; `javascript:` and broken `#id` fail in `Strict` mode |
| Security & limits | Resource policy & cooperative limits | Supported | `DenyAllResolver` default; `AuthorizedFileResolver::with_directory` canonical directory confinement; traversal, oversized decoded images, SVG recursion, and DOM/CSS/glyph/page bounds enforced |
| CSS Flexbox & Grid | `display: flex`, `display: grid` | Planned | Diagnosed as `Unsupported`; fails closed in `Strict` mode |
| Complex Bidi / RTL | `dir="rtl"`, Arabic/Hebrew bidirectional reordering | Planned | Diagnosed as `bidi-rtl-unsupported`; fails closed in `Strict` mode |
| Scripting & interactive media | `<script>`, `<canvas>`, `<video>`, `<audio>`, `<form>`, `<input>`, `<iframe>` | Planned | Diagnosed as `Unsupported`; fails closed in `Strict` mode |
| Specialized PDF profiles | PDF/A (1–4) and PDF/UA (1–2) compliance | Planned | Archival conformance and tagged accessibility tree remain planned |

## Validation evidence

Native capabilities are verified against two independent PDF readers (`pypdf` 7.3.1 strict mode and `pypdfium2` 5.15.2) and calibrated against WeasyPrint 70.0:

- `python tests/native_pdf_validation.py`
- `python tests/invoice_validation.py --output runs/invoice/report.json`
- `python tests/table_validation.py --output runs/tables`
- `python tests/table_fidelity.py --output runs/table-fidelity`
- `python tests/real_document_validation.py --output runs/real-documents/report.json`

The versioned real-document catalog lives in [corpus/real/catalog.json](../../corpus/real/catalog.json) with frozen differential and negative-check gates in [tests/real_document_thresholds.json](../../tests/real_document_thresholds.json).
