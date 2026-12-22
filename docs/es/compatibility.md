# Matriz de compatibilidad del motor

[English](../en/compatibility.md) · [Português (Brasil)](../compatibility.md) · **Español**

Esta matriz resume las funciones admitidas por el motor nativo `render-core`, las funciones ignoradas según los estándares CSS (`IgnoredByStandard`) y las funciones que permanecen planificadas para hitos posteriores (`CompatibilityMode::Strict` falla de forma cerrada cuando encuentra una función no admitida que afecta al diseño o un recurso no autorizado). Quienes integran la biblioteca pueden consultar la lista versionada que devuelve `render_core::coverage_matrix()`.

> **Nota sobre Bidi:** El motor nativo ahora admite reordenación visual UAX #9 (`unicode-bidi`), shaping RTL mediante `harfrust` (unión contextual y ligaduras árabes), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl` y alineación derecha predeterminada para párrafos RTL, permitiendo que el fixture `typography` sin modificaciones pase frente a WeasyPrint 70.0. La propiedad CSS `unicode-bidi` y las propiedades lógicas de caja (`margin-inline`, `padding-inline`, `border-inline`) siguen planificadas para el hito de CSS moderno estático y bidi.

> `text-align: start|end` lógico sigue la dirección resuelta de cada párrafo, incluidos valores heredados y `dir="auto"`. Flexbox, Grid, posicionamiento, propiedades CSS personalizadas, `unicode-bidi` y propiedades lógicas de caja siguen incompletos. El modo estricto informa de las funciones no admitidas reconocidas en reglas comunes; los diagnósticos de variables en @page y cajas de margen siguen incompletos; esto no demuestra conformidad WPT ni finalización de M8.


La medición aislada de typography está registrada en [la evidencia](../../tests/evidence/typography-m8.txt); no cierra M8.

## Estado de soporte

| Área | Función | Estado | Notas |
|---|---|---|---|
| Entrada y codificaciones | `RenderInput::HtmlBytes`, `HtmlFile` | Admitido | UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM, `<meta charset>` |
| Estructura HTML y texto | `html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `a` | Admitido | Metadatos extraídos de `<meta name="author|subject|description|keywords">` |
| Tablas HTML | `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | Admitido | `colspan`, `rowspan`, `border-collapse: collapse\|separate`, `border-spacing`, repetición de `thead`, división de filas altas del cuerpo |
| Imágenes y recursos | `<img>` (PNG, JPEG, SVG), `@font-face`, rutas relativas, URIs `data:` | Admitido | Canal alfa PNG (`/SMask`), conservación de relación de aspecto, caché direccionada por contenido (`AssetCache`) |
| SVG vectorial | `<svg>` en línea y archivos SVG externos | Admitido | `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (`M/L/H/V/C/S/Q/T/A/Z`), transformaciones, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`; `<script>` y DTD/`ENTITY` se rechazan |
| Selectores CSS | `*`, tipo, `.class`, `#id`, listas, combinadores (` `, `>`, `+`, `~`), atributos (`=`, `~=`, `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty` | Admitido | Especificidad en cascada, `!important`, `style` en línea, herencia |
| Tipografía y decoración CSS | Abreviatura `font`, `font-family`, `font-size`, `font-weight`, `font-style`, `line-height`, `white-space`, `text-align` (`left\|center\|right\|justify\|start\|end`), `color`, `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align: sub\|super`, `opacity` | Admitido | Fuentes incluidas (`assets/fonts/MANIFEST.json`) + `@font-face`; inclinación oblicua sintética (`-12 deg`) cuando no hay fuente cursiva nativa |
| Diseño y paginación CSS | `display` (`block\|inline\|inline-block\|list-item\|table\|none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background-color`, `border*` (`solid\|dashed\|dotted\|double`), `border-radius`, `orphans`, `widows`, `column-count`, `column-width`, `column-gap`, `column-rule`, `break-before/after/inside` (`auto\|avoid\|page`), cajas de margen `@page` | Admitido | `@page size`, márgenes, `@top-*`/`@bottom-*` con `counter(page)` y `counter(pages)`; alias heredados `page-break-*` |
| Funciones CSS ignoradas | Propiedades CSS desconocidas y valores no válidos | IgnoredByStandard | Registradas como diagnósticos sin hacer fallar el modo `Strict` |
| Navegación y salida PDF | Enlaces, marcadores, metadatos, fuentes | Admitido | Anotaciones internas `#id` (`/Dest`) y externas `https://`, `http://`, `mailto:` (`/URI`); `/Outlines` jerárquico desde `h1`–`h6`; metadatos `/Info`; Type0/CIDFontType2 + `/ToUnicode`; `javascript:` y `#id` roto fallan en modo `Strict` |
| Seguridad y límites | Política de recursos y límites cooperativos | Admitido | `DenyAllResolver` por defecto; `AuthorizedFileResolver::with_directory` con confinamiento canónico de directorio; bloqueo de traversal, límites para imágenes descomprimidas, recursión SVG, `max_table_cells` (200 000), DOM, CSS, glifos y páginas; 5 objetivos `cargo-fuzz` con corpus, regresiones en Rust estable y config OSS-Fuzz en `fuzz/` |
| Modo determinista y privacidad por diseño | `RenderOptions::deterministic`, `ferrink render --deterministic`, `sanitize_for_log` | Parcial | Subsetting TrueType determinista en Rust puro, ordenación canónica `BTreeMap`, eliminación de marcas de tiempo volátiles, `/ID` con SHA-256, ejecución offline por defecto y ocultamiento LGPD/GDPR verificados localmente en Linux; paridad byte a byte en CI Windows/macOS/`wasm32-wasip1` (`determinism.yml`) pendiente de ejecución |
| CSS Flexbox, Grid y CSS moderno estático | `display: flex`, `display: grid`, `var(--*)`, `calc()`, `position: relative\|absolute\|fixed` | Planificado | Incompleto; las propiedades no admitidas reconocidas y las propiedades personalizadas en reglas comunes se diagnostican en modo `Strict`; los diagnósticos de variables en @page y cajas de margen siguen incompletos; las funciones matemáticas CSS y otras construcciones no reconocidas no se diagnostican exhaustivamente |
| Bidi / RTL | `dir="ltr\|rtl\|auto"`, CSS `direction: ltr\|rtl`, reordenación UAX #9 árabe/hebreo | Parcial | La reordenación visual (`unicode-bidi`), shaping RTL con `harfrust` y alineación derecha predeterminada pasan el fixture `typography` sin modificaciones frente a WeasyPrint 70.0; CSS `unicode-bidi` y las propiedades lógicas de caja (`margin-inline`, `padding-inline`, `border-inline`) siguen planificadas |
| Modos de compatibilidad y sidecar de diseño | `CompatibilityMode::Strict`, `CompatibilityMode::Compatible`, sidecar JSON estructurado `LayoutReport`, vistas previas `SVG` aproximadas por página de la display list | Parcial | Disponibles en la fachada y CLI `ferrink` (`render`, `inspect`); la exportación raster `PNG` sigue planificada |
| Fachada Rust pública, CLI y recuperación del worker | Crate `ferrink` (`render_html`, `Engine::builder`), CLI `ferrink` (`render`, `inspect`, `validate`, `coverage`), `pdf-worker --job-protocol` | Admitido | Los crates mantienen `publish = false` antes de `v0.1`; `ferrink merge` para PDFs externos sigue planificado posconsolidación |
| Scripting y medios interactivos | `<script>`, `<canvas>`, `<video>`, `<audio>`, `<form>`, `<input>`, `<iframe>` | Planificado | Diagnosticado como `Unsupported`; falla de forma cerrada en modo `Strict` |
| Cribado estructural ISO 32000 | `validate_pdf_iso32000`, `ferrink validate --iso32000` | Parcial | Tablas y flujos xref clásicos, flujos de objetos, cadenas `/Prev`, longitudes de flujos, referencias, `/Size` del tráiler, conteos del árbol de páginas, descriptores de fuentes y espacios de color; véase la [guía de conformidad ISO 32000](iso32000-conformance.md). La conformidad completa por cláusula sigue planificada. La matriz de cláusulas cubre los diagnósticos nativos. La prueba macro verifica entradas obligatorias seleccionadas de Arlington en ambas ediciones. |
| Perfiles PDF especializados y fiscales | PDF/A (1–4), Factur-X/ZUGFeRD XML, PDF/UA (1–2 / EAA), firmas PAdES | Planificado | El archivado, la accesibilidad regulatoria, el XML fiscal híbrido y las firmas digitales siguen planificados |
| WebAssembly y bindings de lenguajes | `wasm32` / WASI, ABI C, Ferrink SDK (Python, JS/TS, Java, Go, .NET) | Planificado | `ferrink`, `render-core` y `pdf-worker` en Rust funcionan hoy; WASM, ABI C y bindings siguen planificados |

## Evidencias de validación

Las capacidades nativas se verifican con dos lectores PDF independientes (`pypdf` 7.3.1 en modo estricto y `pypdfium2` 5.15.2) y se calibran frente a WeasyPrint 70.0:

- `python tests/native_pdf_validation.py`
- `python tests/fidelity/invoice.py --output runs/invoice/report.json`
- `python tests/fidelity/table.py --output runs/tables`
- `python tests/table_fidelity.py --output runs/table-fidelity`
- `python tests/real_document_validation.py --output runs/real-documents/report.json`

El catálogo versionado de documentos reales se encuentra en [tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json) con sus umbrales diferenciales y pruebas negativas congelados en [tests/real_document_thresholds.json](../../tests/real_document_thresholds.json).

## Tamaño de página

El `@page size` nativo acepta `auto`, `portrait` o `landscape` usando el tamaño configurado; una longitud positiva produce un cuadrado y dos definen ancho y alto. Los tamaños con nombre son `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal` y `ledger`; la orientación puede preceder o seguir al nombre. Los valores inválidos se ignoran con un diagnóstico. Los selectores de página con nombre siguen sin admitirse. Véase el [ejemplo ejecutable](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

## Geometría de impresión (API de Rust)

Configure `options.page.print` con `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (importe `ferrink::options::PrintOptions`). El tamaño de página es el tamaño de corte. Un sangrado uniforme de 0–144 pt amplía `/BleedBox`; las marcas de corte agregan 18.125 pt fuera del sangrado, con líneas negras de 12 pt separadas 6 pt del borde del sangrado. Se aplica a todas las páginas sin cambiar la paginación ni las coordenadas de enlaces. Un sangrado inválido o no finito causa un error. El motor no extiende el arte fuera del borde de corte; no se debe suponer que esto crea sangrado imprimible. CSS `bleed` y `marks`, conversión mediante ICC, conversión CMYK, separaciones y preflight profesional siguen sin soporte. Esto no afirma conformidad con PDF/X ni con producción de impresión.

Configure `RenderOptions::xml_attachment` con un `XmlAttachment` que contenga un nombre ASCII simple terminado en `.xml`, bytes no vacíos y un `XmlRelationship` (`Source`, `Data`, `Alternative` o `Supplement`). El nombre solo admite letras ASCII, dígitos, `.`, `_` o `-` y hasta 255 bytes. Los bytes están limitados por `max_resource_bytes` y `max_pdf_bytes`. El emisor conserva los bytes, añade un árbol de nombres de archivos incrustados y `/AF` en el catálogo, y conserva los destinos nombrados. El llamador debe validar XML, esquema, semántica fiscal y la relación requerida. Esto no implementa un perfil Factur-X/ZUGFeRD. Faltan comprobaciones de perfil y evidencia independiente con veraPDF y un validador fiscal. No se declara conformidad.

Para un candidato experimental PDF/A-3b, configure `RenderOptions::pdfa3b_rgb_icc` con bytes ICC RGB suministrados por el llamador. Esto emite XMP básico y una intención de salida ICC, pero omite deliberadamente la identificación PDF/A. Solo se comprueba la cabecera ICC; valide el perfil y cada documento de forma independiente. El documento no declara conformidad PDF/A. Ejemplo ejecutable: `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf`.
