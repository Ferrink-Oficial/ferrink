# Matriz de compatibilidad del motor

[English](../en/compatibility.md) · [Português (Brasil)](../compatibility.md) · **Español**

Esta matriz resume las funciones admitidas por el motor nativo `render-core`, las funciones ignoradas según los estándares CSS (`IgnoredByStandard`) y las funciones que permanecen planificadas para hitos posteriores (`CompatibilityMode::Strict` falla de forma cerrada cuando encuentra una función no admitida que afecta al diseño o un recurso no autorizado). Quienes integran la biblioteca pueden consultar la lista versionada que devuelve `render_core::coverage_matrix()`.

> **Salvedad sobre Bidi:** La aprobación completa del fixture `typography` del corpus requiere ordenamiento bidireccional árabe de derecha a izquierda (`dir="rtl"`, caracteres árabes). La reordenación bidireccional de escritura está planificada para el elemento de compatibilidad web; en `CompatibilityMode::Strict`, `dir="rtl"` y los scripts RTL fallan de forma cerrada con `bidi-rtl-unsupported`. Todas las funciones tipográficas latinas, cirílicas y griegas en `typography_ltr` están admitidas y verificadas frente a WeasyPrint 70.0.

## Estado de soporte

| Área | Función | Estado | Notas |
|---|---|---|---|
| Entrada y codificaciones | `RenderInput::HtmlBytes`, `HtmlFile` | Admitido | UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM, `<meta charset>` |
| Estructura HTML y texto | `html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `a` | Admitido | Metadatos extraídos de `<meta name="author|subject|description|keywords">` |
| Tablas HTML | `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | Admitido | `colspan`, `rowspan`, `border-collapse: collapse\|separate`, `border-spacing`, repetición de `thead`, división de filas altas del cuerpo |
| Imágenes y recursos | `<img>` (PNG, JPEG, SVG), `@font-face`, rutas relativas, URIs `data:` | Admitido | Canal alfa PNG (`/SMask`), conservación de relación de aspecto, caché direccionada por contenido (`AssetCache`) |
| SVG vectorial | `<svg>` en línea y archivos SVG externos | Admitido | `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (`M/L/H/V/C/S/Q/T/A/Z`), transformaciones, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`; `<script>` y DTD/`ENTITY` se rechazan |
| Selectores CSS | `*`, tipo, `.class`, `#id`, listas, combinadores (` `, `>`, `+`, `~`), atributos (`=`, `~=`, `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty` | Admitido | Especificidad en cascada, `!important`, `style` en línea, herencia |
| Tipografía y decoración CSS | Abreviatura `font`, `font-family`, `font-size`, `font-weight`, `font-style`, `line-height`, `white-space`, `text-align` (`left\|center\|right\|justify`), `color`, `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align: sub\|super`, `opacity` | Admitido | Fuentes incluidas (`assets/fonts/MANIFEST.json`) + `@font-face`; inclinación oblicua sintética (`-12 deg`) cuando no hay fuente cursiva nativa |
| Diseño y paginación CSS | `display` (`block\|inline\|inline-block\|list-item\|table\|none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background-color`, `border*` (`solid\|dashed\|dotted\|double`), `border-radius`, `orphans`, `widows`, `column-count`, `column-width`, `column-gap`, `column-rule`, `break-before/after/inside` (`auto\|avoid\|page`), cajas de margen `@page` | Admitido | `@page size`, márgenes, `@top-*`/`@bottom-*` con `counter(page)` y `counter(pages)`; alias heredados `page-break-*` |
| Funciones CSS ignoradas | Propiedades CSS desconocidas y valores no válidos | IgnoredByStandard | Registradas como diagnósticos sin hacer fallar el modo `Strict` |
| Navegación y salida PDF | Enlaces, marcadores, metadatos, fuentes | Admitido | Anotaciones internas `#id` (`/Dest`) y externas `https://`, `http://`, `mailto:` (`/URI`); `/Outlines` jerárquico desde `h1`–`h6`; metadatos `/Info`; Type0/CIDFontType2 + `/ToUnicode`; `javascript:` y `#id` roto fallan en modo `Strict` |
| Seguridad y límites | Política de recursos y límites cooperativos | Admitido | `DenyAllResolver` por defecto; `AuthorizedFileResolver::with_directory` con confinamiento canónico de directorio; bloqueo de traversal, límites para imágenes descomprimidas, recursión SVG, DOM, CSS, glifos y páginas |
| CSS Flexbox y Grid | `display: flex`, `display: grid` | Planificado | Diagnosticado como `Unsupported`; falla de forma cerrada en modo `Strict` |
| Bidi / RTL complejo | `dir="rtl"`, ordenamiento bidireccional árabe/hebreo | Planificado | Diagnosticado como `bidi-rtl-unsupported`; falla de forma cerrada en modo `Strict` |
| Scripting y medios interactivos | `<script>`, `<canvas>`, `<video>`, `<audio>`, `<form>`, `<input>`, `<iframe>` | Planificado | Diagnosticado como `Unsupported`; falla de forma cerrada en modo `Strict` |
| Perfiles PDF especializados | Conformidad PDF/A (1–4) y PDF/UA (1–2) | Planificado | El archivado y el árbol estructurado de accesibilidad siguen planificados |

## Evidencias de validación

Las capacidades nativas se verifican con dos lectores PDF independientes (`pypdf` 7.3.1 en modo estricto y `pypdfium2` 5.15.2) y se calibran frente a WeasyPrint 70.0:

- `python tests/native_pdf_validation.py`
- `python tests/invoice_validation.py --output runs/invoice/report.json`
- `python tests/table_validation.py --output runs/tables`
- `python tests/table_fidelity.py --output runs/table-fidelity`
- `python tests/real_document_validation.py --output runs/real-documents/report.json`

El catálogo versionado de documentos reales se encuentra en [corpus/real/catalog.json](../../corpus/real/catalog.json) con sus umbrales diferenciales y pruebas negativas congelados en [tests/real_document_thresholds.json](../../tests/real_document_thresholds.json).
