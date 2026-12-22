# Perfil estático de factura (`ferrink-static-invoice-v1`)

[English](../en/invoice-profile.md) · [Português (Brasil)](../invoice-profile.md) · **Español**

Esta página documenta el perfil estático verificable de facturas definido en [tests/invoice_profile.json](../../tests/invoice_profile.json) y ejercitado por el corpus versionado ampliado en [tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json). Este perfil hace reproducible el renderizado estático de facturas dentro de M4 sin reducir la puerta integral de M4 ni declarar completados los hitos de CSS/bidi/JavaScript de M8.

## Alcance y entradas fijadas

- **ID del perfil:** `ferrink-static-invoice-v1` (versión `1.0.0`, licencia `Apache-2.0`, origen `ferrink-synthetic-corpus`).
- **Modo:** `CompatibilityMode::Strict` (fallo cerrado ante funciones no admitidas que afecten al diseño o recursos no autorizados).
- **Fuentes fijadas:** [assets/fonts/MANIFEST.json](../../assets/fonts/MANIFEST.json) (`sha256: 5131858e55f68229c37e1a638994d9cb848fe031aea1fcc9466070c0798946e3`): `DejaVu Sans` (400/700), `DejaVu Serif` (400/700), `DejaVu Sans Mono` (400/700/oblique) y `Liberation Sans` (400/700/italic).
- **Matriz del subconjunto:** declarada en [tests/invoice_profile.json](../../tests/invoice_profile.json), cubriendo elementos HTML de documento/tabla, cascada/selectores/modelo de caja/paginación CSS, cajas de margen `@page` con `counter(page)` y `counter(pages)`, primitivas SVG (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`) y tablas de diseño fijo (`border-collapse: collapse|separate`, `border-spacing`, `caption`, repetición de `thead`, `colspan`/`rowspan`, división de filas altas).

## Contratos por etapa del pipeline

| Etapa | Módulo | Salida | Invariantes principales |
|---|---|---|---|
| `parse` | [parse.rs](../../crates/core/engine/src/parse.rs) | `ParsedDom` | Codificaciones explícitas/detectadas, `max_input_bytes`, `max_dom_nodes`, `max_dom_depth`; `CancelToken` se verifica entre etapas en [lib.rs](../../crates/core/engine/src/lib.rs). |
| `normalize` | [normalize.rs](../../crates/core/engine/src/normalize.rs) | `NormalizedDocument` | `DenyAllResolver` por defecto; `AuthorizedFileResolver::with_directory` para recursos relativos; bloquea traversal y symlinks fuera del directorio; extrae metadatos, enlaces e imágenes; delega el rechazo de DTD/`ENTITY` en SVG y `max_svg_nodes` a [svg.rs](../../crates/core/engine/src/svg.rs). |
| `styles` | [styles.rs](../../crates/core/engine/src/styles.rs) | `StyledDocument` | Política de `@import`, carga de `@font-face` (`max_fonts`), especificidad en cascada, `!important`, estilo en línea y herencia; `IgnoredByStandard` para CSS desconocido (`--*`) y valores inválidos (`var()`/`calc()` actualmente); `Strict` rechaza `display: flex|grid|contents`, `flex*`, `grid*` y `position`. |
| `layout` | [layout.rs](../../crates/core/engine/src/layout.rs) | `LayoutDocument` | Shaping con `harfrust`, bidi UAX #9 (`bidi.rs`), salto de línea UAX #14, tablas fijas limitadas por `max_table_cells` (`200_000`), cajas exactas en puntos, preservación de IDs del DOM, `max_glyphs`. |
| `fragment` | [fragment.rs](../../crates/core/engine/src/fragment.rs) | `PaginatedDocument` | Tamaño/márgenes `@page`, `break-before`/`after`/`inside`, `orphans`/`widows`, repetición de `thead`, división de filas altas, `counter(page)`/`counter(pages)`, `max_pages`. |
| `draw` | [draw.rs](../../crates/core/engine/src/draw.rs) | `DisplayList` | Rutas vectoriales, recortes, degradados, imágenes (alfa `/SMask`), runs de texto, enlaces y outlines; alimenta el sidecar JSON `LayoutReport` y vistas previas SVG sin reparsear bytes PDF. |
| `pdf` | [pdf.rs](../../crates/core/engine/src/pdf.rs) | `Pdf` | PDF 1.7, fuentes Type0/CIDFontType2 + CMaps `/ToUnicode`, FlateDecode, `/Annots` (`/URI`, `/Dest`), `/Outlines`, `/Info`, modo determinista opcional (`font_subset.rs`), `max_pdf_bytes`. |

Quienes integran la biblioteca pueden consultar el soporte en tiempo de ejecución mediante `render_core::coverage_matrix()`.

## Corpus versionado ampliado

Todas las plantillas y recursos en [tests/corpus/real/](../../tests/corpus/real/) declaran `license: "Apache-2.0"`, `origin: "ferrink-synthetic-corpus"` y digests SHA-256 fijados en [catalog.json](../../tests/corpus/real/catalog.json) y [real_document_thresholds.json](../../tests/real_document_thresholds.json):

| Plantilla | Páginas | Funciones ejercitadas | Umbral visual (150 DPI, delta=16) |
|---|---:|---|---:|
| `multipage-invoice` | 3 | Logo PNG con alfa `/SMask`, sello SVG vectorial externo, repetición de `thead`, filas de sección/subtotal con `colspan`, grupos fiscales con `rowspan`, totales con `break-inside: avoid`, 36 IDs `SKU-*` ordenados, enlaces internos/externos, `/Outlines`, `/Info` | `<= 0.11` (máximo medido `0.097561`, proporción de palabras `1.000000`) |
| `enterprise-statement` | 4 | Banner JPEG, gráfico SVG en línea (`linearGradient` + `clipPath`), `border-collapse: separate` + `border-spacing`, libro con `thead` repetido y 48 IDs `INV-*` ordenados, `orphans`/`widows`, enlaces internos/externos, `/Outlines`, `/Info` | `<= 0.10` (máximo medido `0.086298`, proporción de palabras `1.000000`) |

El fixture base de una sola página `invoice` sigue validándose mediante `tests/fidelity/invoice.py`.

## Comandos de verificación

```bash
cargo build --locked --release -p ferrink-worker -p ferrink-cli
python3 tests/real_document_validation.py --output runs/m4-pr1/real-documents.json
python3 tests/iso32000_validation.py --output runs/m4-pr1/iso32000.json --require-qpdf
python3 -m unittest tests/test_real_document_evidence.py -v
```

Las evidencias reproducibles (versiones de herramientas, hashes, resultados estructurales, textuales y visuales por plantilla, cribado ISO 32000 y verificaciones negativas) se almacenan en [tests/evidence/m4-invoice-profile-evidence.json](../../tests/evidence/m4-invoice-profile-evidence.json).

## Limitaciones y dependencias de M8

- **Limitaciones:** sin ejecución de JavaScript (`<script>` rechazado en modo `Strict`), sin garantía para `table-layout: auto`, inclinación oblicua sintética (`-12 deg`) cuando falta la fuente cursiva nativa, sin emisión PDF/A/PDF/UA/Factur-X/PAdES (seguimiento en M7) y sin exportación raster PNG de la display list todavía.
- **Dependencias CSS/bidi de M8 (`#35`):** sobrescrituras CSS `unicode-bidi`, propiedades lógicas de caja (`margin-inline`, `padding-inline`, `border-inline`, `text-align: start|end`), `display: flex`, `display: grid`, `var(--*)`, `calc()` y `position: relative|absolute|fixed`.
- **Dependencia JavaScript de M8 (`#36`):** ejecución dinámica de DOM/JavaScript (`scripted-summary`).
