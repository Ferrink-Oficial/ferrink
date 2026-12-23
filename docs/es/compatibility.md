# Matriz de compatibilidad del motor

[English](../en/compatibility.md) · [Português (Brasil)](../compatibility.md) · **Español**

Esta matriz resume las funciones admitidas por el motor nativo `render-core`, las funciones ignoradas según los estándares CSS (`IgnoredByStandard`) y las funciones que permanecen planificadas para hitos posteriores (`CompatibilityMode::Strict` falla de forma cerrada cuando encuentra una función no admitida que afecta al diseño o un recurso no autorizado). Quienes integran la biblioteca pueden consultar la lista versionada que devuelve `render_core::coverage_matrix()`.

> **Nota sobre Bidi:** El motor nativo ahora admite reordenación visual UAX #9 (`unicode-bidi`), shaping RTL mediante `harfrust` (unión contextual y ligaduras árabes), HTML `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl` alineación derecha predeterminada para párrafos RTL y `text-align: start|end` lógico, permitiendo que el fixture `typography` sin modificaciones pase frente a WeasyPrint 70.0. La propiedad CSS `unicode-bidi` y las propiedades lógicas de caja (`margin-inline`, `padding-inline`, `border-inline`) siguen planificadas para el hito de CSS moderno estático y bidi.

> `text-align: start|end` lógico sigue la dirección resuelta de cada párrafo, incluidos valores heredados y `dir="auto"`. Flexbox, Grid, posicionamiento, propiedades CSS personalizadas, `unicode-bidi` y propiedades lógicas de caja siguen incompletos. El modo estricto informa de las funciones no admitidas reconocidas en reglas comunes; los diagnósticos de variables en @page y cajas de margen siguen incompletos; esto no demuestra conformidad WPT ni finalización de M8.


La medición aislada de typography está registrada en [la evidencia](../../tests/evidence/typography-m8.txt); no cierra M8.

## Flex horizontal

Declare display y dirección en la misma regla. El contenedor de tamaño automático debe ser hijo directo de body. Los elementos son bloques hoja con texto, ancho fijo de al menos 1pt, content-box, sin padding, fondo ni bordes. Se admiten anchos diferentes, márgenes, dirección LTR/RTL y gap absoluto. wrap inicia una línea cuando el siguiente elemento no cabe. El salto de página mueve la línea completa y descarta el espacio entre líneas. La reducción necesaria, el desbordamiento horizontal medido y las líneas más altas que la página causan errores. Quedan fuera el crecimiento, la alineación personalizada y los tamaños intrínsecos.

```html
<style>
.cards { display: flex; flex-direction: row; flex-wrap: wrap; gap: 10pt }
.cards div { width: 125pt }
</style>
<section class="cards"><div>Alpha</div><div>Beta</div><div>Gamma</div></section>
```

## Numeración de páginas

En encabezados y pies, los contadores de página y total admiten formatos decimales, romanos y alfabéticos. La numeración es continua. Por encima de 3999 se usa decimal en vez de números romanos. Quedan pendientes las páginas con nombre, los cambios de tamaño por sección y el reinicio por sección.

Use `@page :first { counter-reset: page 8 }` para imprimir 8 en la primera página. Los valores van de 0 a 2147483647. Omitir el entero en la declaración establece cero. Sin la declaración, la numeración comienza en 1. El total, los lados físicos y los destinos de enlaces se conservan.

Los lectores de PDF pueden usar `/PageLabels` para navegar por el valor impreso de `counter(page)`. Ferrink escribe una etiqueta literal por página cuando todas tienen contador y los contadores de cada página coinciden. Excluye el texto circundante y `counter(pages)`. Los valores ausentes o contradictorios y la numeración decimal normal desde 1 conservan la numeración predeterminada del lector.

```css
@page {
  margin: 30pt;
  @bottom-center { content: counter(page, upper-roman) "/" counter(pages, decimal-leading-zero); }
}
```

`decimal`, `decimal-leading-zero`, `lower-roman`, `upper-roman`, `lower-alpha`, `upper-alpha`, `lower-latin`, `upper-latin`.

## Grid estático

El subconjunto `display: grid; grid-template-columns: 1fr 1fr` admite de 2 a 8 pistas literales `1fr` y `gap` de longitud absoluta, por ejemplo `gap: 10pt`. El contenedor debe ser hijo directo de `body`, con elementos de tamaño automático que sean bloques hoja. Los elementos fluyen en filas normales en LTR y RTL. Las filas son atómicas en saltos de página; una fila demasiado alta causa error. Cada elemento requiere texto en línea. No se admiten fondos ni bordes de los elementos, posicionamiento explícito ni spans. El contenido que exceda el ancho de la pista puede causar un error.

## Candidato PDF/UA-1

Use `ferrink render input.html -o output.pdf --pdfua1-candidate` o configure `RenderOptions::pdfua1_candidate = true`. Este subconjunto acepta solo elementos `h1`–`h6` y `p` hijos directos de `body` con texto sencillo o un solo enlace. Exige título y `lang` en `html`, considera el idioma de cada bloque y rechaza secuencias de texto incompatibles o no admitidas, imágenes, tablas, listas y otros contenidos generados. Emite un árbol marcado `Document` e identificación PDF/UA-1 para validación. Esto no establece conformidad; la revisión técnica humana sigue pendiente.

Un párrafo o título puede contener un `a` como único hijo con texto visible en una sola línea y un solo tramo de texto renderizado. Use un destino interno `#id` inequívoco o una URL HTTPS sencilla. El texto mixto, los elementos anidados y varios enlaces por bloque quedan fuera del alcance. Compruebe manualmente el significado de la etiqueta, el idioma, el foco y el destino con lector de pantalla y teclado. Defina `color:black` en los enlaces porque se rechaza el azul predeterminado. Use identificadores únicos en el documento y URL con prefijo `https://` en minúsculas, host ASCII sencillo, sin credenciales y con escapes porcentuales válidos. El subrayado decorativo del enlace se marca como artefacto.

```html
<p><a style="color:black" href="https://example.com/trains">Train schedules</a></p>
```

El texto sencillo y los contadores de encabezados y pies admitidos en `@page` se marcan como artefactos de paginación fuera del orden de lectura. Mantenga la información esencial en el cuerpo. Las etiquetas del visor siguen la numeración impresa inequívoca. Valide cada PDF externamente y revise el orden de lectura, el contenido repetido y la navegación con lector de pantalla y teclado.

## Identificación candidata PDF/A-3b

Use `ferrink render input.html -o output.pdf --pdfa3b-candidate RGB.icc` para activar explícitamente el candidato. La opción configura `RenderOptions::pdfa3b_rgb_icc` y `RenderOptions::pdfa3b_identification = true`. El XMP refleja los metadatos `/Info` e incluye `pdfaid:part` 3 y `pdfaid:conformance` B solo con identificación explícita. ICC por sí solo no añade identificación. Esto no garantiza conformidad; las validaciones y la revisión especializada siguen pendientes.

## JavaScript confiable en el worker

Compile con `cargo build --locked -p ferrink-worker --features javascript` e inicie `pdf-worker --native --trusted-javascript /ruta/absoluta/archivo.html`. La opción autoriza solo la ruta absoluta exacta aprobada por el operador, con bytes fijados al inicio; se rechazan bytes modificados. Las demás rutas siguen estáticas. La opción no admite assets, perfil, sesión ni delegación. Funciona con los protocolos clásico y `--job-protocol`. Use solo archivos locales confiables; use un supervisor de proceso para la cancelación.

## Estado de soporte

| Área | Función | Estado | Notas |
|---|---|---|---|
| Entrada y codificaciones | `RenderInput::HtmlBytes`, `HtmlFile` | Admitido | UTF-8, UTF-16LE/BE, Windows-1252, ISO-8859-1, BOM, `<meta charset>` |
| Estructura HTML y texto | `html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `a` | Admitido | Metadatos extraídos de `<meta name="author|subject|description|keywords">` |
| Tablas HTML | `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | Admitido | `colspan`, `rowspan`, `border-collapse: collapse\|separate`, `border-spacing`, repetición de `thead`, división de filas altas del cuerpo |
| Imágenes y recursos | `<img>` (PNG, JPEG, SVG), `@font-face`, rutas relativas, URIs `data:` | Admitido | Canal alfa PNG (`/SMask`), conservación de relación de aspecto, caché direccionada por contenido (`AssetCache`) |
| SVG vectorial | `<svg>` en línea y archivos SVG externos | Admitido | `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path` (`M/L/H/V/C/S/Q/T/A/Z`), transformaciones, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`; `<script>` y DTD/`ENTITY` se rechazan |
| JavaScript inline opt-in | `<script>` | Parcial | Compile con `cargo build --locked -p ferrink-cli --features javascript` y use `--javascript` con `render` o `inspect`; en la biblioteca compile con la feature y configure `RenderOptions.javascript = true`. Use solo entradas confiables. Tras el parseo, QuickJS integrado ejecuta scripts clásicos inline en orden del documento y vacía las microtareas tras cada script. `document.getElementById` permite cambiar `textContent` solo en elementos existentes `div`, `span` o `p` vacíos o con un nodo de texto. Los eventos locales usan `new Event(tipo)`, `addEventListener(tipo, función)` y `dispatchEvent` sin propagación. Se rechazan scripts externos. No hay red, archivos, temporizadores, módulos, `Date` ni `Math.random`. El rechazo de una promesa sin manejo inmediato detiene el trabajo. Cada documento recibe un runtime nuevo, con interrupción cooperativa de 250 ms, heap JS de 16 MiB y stack de 256 KiB. Esto no es una sandbox de producción; el worker requiere autorización explícita para JavaScript. [CLI](usage.md) |
| Selectores CSS | `*`, tipo, `.class`, `#id`, listas, combinadores (` `, `>`, `+`, `~`), atributos (`=`, `~=`, `|=`, `^=`, `$=`, `*=`), `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty` | Admitido | Especificidad en cascada, `!important`, `style` en línea, herencia |
| Tipografía y decoración CSS | Abreviatura `font`, `font-family`, `font-size`, `font-weight`, `font-style`, `line-height`, `white-space`, `text-align` (`left\|center\|right\|justify\|start\|end`), `color`, `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align: sub\|super`, `opacity` | Admitido | Fuentes incluidas (`assets/fonts/MANIFEST.json`) + `@font-face`; inclinación oblicua sintética (`-12 deg`) cuando no hay fuente cursiva nativa |
| Diseño y paginación CSS | `display` (`block\|inline\|inline-block\|list-item\|table\|none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background-color`, `border*` (`solid\|dashed\|dotted\|double`), `border-radius`, `orphans`, `widows`, `column-count`, `column-width`, `column-gap`, `column-rule`, `break-before/after/inside` (`auto\|avoid\|page`), cajas de margen `@page` | Admitido | `@page size`, márgenes, `@top-*`/`@bottom-*` con `counter(page)` y `counter(pages)`; alias heredados `page-break-*` |
| Funciones CSS ignoradas | Propiedades CSS desconocidas y valores no válidos | IgnoredByStandard | Registradas como diagnósticos sin hacer fallar el modo `Strict` |
| Navegación y salida PDF | Enlaces, marcadores, metadatos, fuentes | Admitido | Anotaciones internas `#id` (`/Dest`) y externas `https://`, `http://`, `mailto:` (`/URI`); `/Outlines` jerárquico desde `h1`–`h6`; metadatos `/Info`; Type0/CIDFontType2 (con subsetting por defecto mediante `RenderOptions::subset_fonts`) + `/ToUnicode`; `javascript:` y `#id` roto fallan en modo `Strict` |
| Seguridad y límites | Política de recursos y límites cooperativos | Admitido | `DenyAllResolver` por defecto; `AuthorizedFileResolver::with_directory` con confinamiento canónico de directorio; bloqueo de traversal, límites para imágenes descomprimidas, recursión SVG, `max_table_cells` (200 000), DOM, CSS, glifos y páginas; 5 objetivos `cargo-fuzz` con corpus, regresiones en Rust estable y config OSS-Fuzz en `fuzz/` |
| Modo determinista y privacidad por diseño | `RenderOptions::deterministic`, `ferrink render --deterministic`, `sanitize_for_log` | Admitido | Subsetting TrueType determinista en Rust puro, ordenación canónica `BTreeMap`, eliminación de marcas de tiempo volátiles, `/ID` con SHA-256, ejecución offline por defecto y ocultamiento LGPD/GDPR verificados localmente en Linux e idénticos byte a byte entre Linux, Windows, macOS y `wasm32-wasip1` en la ejecución CI `51025106528`; fidelidad textual/estructural/visual auditada por separado en `tests/evidence/pilot-report.json` |
| Páginas enfrentadas | `@page :left`, `@page :right` | Parcial | Par explícito de márgenes horizontales absolutos no negativos por regla; la suma debe coincidir con la base. Impares a la derecha y pares a la izquierda en progresión LTR; sin cambios verticales o de tamaño, otros estilos en cajas laterales ni páginas con nombre. [CLI](usage.md) |
| Sello de texto fijo | `position: fixed` | Parcial | Repita un sello de texto sencillo en cada página sin reservar espacio en el flujo. `body > div`, `left` + `top`. [CLI](usage.md) |
| Posicionamiento relativo | `position: relative` | Parcial | Cada fragmento se desplaza sin alterar los saltos ni la posición de los hermanos. Use `top`, `right`, `bottom` y `left` con `auto`, cero o medidas absolutas con signo. Los bloques anidados, columnas, porcentajes, apilamiento, Flex, Grid y posiciones absoluta y fija quedan fuera del alcance. Puede haber superposición o recorte en el borde de la página. [CLI](usage.md) |
| Flex en columna | `display: flex; flex-direction: column` | Parcial | El subconjunto `display: flex; flex-direction: column` exige ambas declaraciones en el mismo bloque. El contenedor debe ser hijo directo de `body`, con hijos directos que sean bloques hoja con contenido en línea y tamaños automáticos. `gap` acepta longitudes absolutas. Crecimiento, contracción, ajuste de línea, dirección en fila, alineación y Grid quedan fuera de este subconjunto de columna (el flex horizontal con ajuste y Grid de pistas iguales tienen sus propios subconjuntos documentados arriba; `#35`). [CLI](usage.md) |
| CSS Flexbox, Grid y CSS moderno estático | `display: grid`, `var(--*)`, `calc()`, `position: absolute\|fixed` | Parcial | Variables de un solo valor en cuatro propiedades. Consulte [uso](usage.md). Las funciones matemáticas y los diagnósticos en reglas de página siguen incompletos. `:root` La raíz admite tokens y transmite `color` y `font-size` calculados. |
| Bidi / RTL | `dir="ltr\|rtl\|auto"`, CSS `direction: ltr\|rtl`, reordenación UAX #9 árabe/hebreo | Parcial | La reordenación visual (`unicode-bidi`), shaping RTL con `harfrust` y alineación derecha predeterminada pasan el fixture `typography` sin modificaciones frente a WeasyPrint 70.0; CSS `unicode-bidi` y las propiedades lógicas de caja (`margin-inline`, `padding-inline`, `border-inline`) siguen planificadas |
| Modos de compatibilidad y sidecar de diseño | `CompatibilityMode::Strict`, `CompatibilityMode::Compatible`, sidecar JSON estructurado `LayoutReport`, vistas previas `SVG` aproximadas por página de la display list | Parcial | Disponibles en la fachada y CLI `ferrink` (`render`, `inspect`); la exportación raster `PNG` sigue planificada |
| Fachada Rust pública, CLI y recuperación del worker | Crate `ferrink` (`render_html`, `Engine::builder`), CLI `ferrink` (`render`, `inspect`, `validate`, `coverage`), `pdf-worker --job-protocol` | Admitido | Los crates mantienen `publish = false` antes de `v0.1`; `ferrink merge` para PDFs externos sigue planificado posconsolidación |
| Scripting y medios interactivos | `<canvas>`, `<video>`, `<audio>`, `<form>`, `<input>`, `<iframe>` | Planificado | Diagnosticado como `Unsupported`; falla de forma cerrada en modo `Strict` |
| Cribado estructural ISO 32000 | `validate_pdf_iso32000`, `ferrink validate --iso32000` | Parcial | Tablas y flujos xref clásicos, flujos de objetos, cadenas `/Prev`, longitudes de flujos, referencias, `/Size` del tráiler, conteos del árbol de páginas, descriptores de fuentes y espacios de color; véase la [guía de conformidad ISO 32000](iso32000-conformance.md). La conformidad completa por cláusula sigue planificada. La matriz de cláusulas cubre los diagnósticos nativos. La prueba macro verifica entradas obligatorias seleccionadas de Arlington en ambas ediciones. |
| Perfiles PDF especializados y fiscales | PDF/A (1–4), Factur-X/ZUGFeRD XML, PDF/UA (1–2 / EAA), firmas PAdES | Planificado | El archivado, la accesibilidad regulatoria, el XML fiscal híbrido y las firmas digitales siguen planificados |
| WebAssembly y bindings de lenguajes | `wasm32` / WASI, ABI C, Ferrink SDK (Python, JS/TS, Java, Go, .NET) | Planificado | `ferrink`, `render-core` y `pdf-worker` en Rust funcionan hoy; WASM, ABI C y bindings siguen planificados |

## Contenido de cajas por página

Las reglas `@page :first`, `@page :left` y `@page :right` permiten cambiar solo `content` en seis cajas: `@top-left`, `@top-center`, `@top-right`, `@bottom-left`, `@bottom-center` y `@bottom-right`. Se admiten literales y `counter(page)`/`counter(pages)`; `none` y `normal` suprimen la caja. El estilo procede de la caja base. La precedencia es `:first` > lado > base; dentro del mismo selector prevalece la última regla. Use reglas separadas de las de márgenes enfrentados. Los lados requieren raíz LTR (#49); no se admite `!important` en los cambios.

## Evidencias de validación

Las capacidades nativas se verifican con dos lectores PDF independientes (`pypdf` 7.3.1 en modo estricto y `pypdfium2` 5.15.2) y se calibran frente a WeasyPrint 70.0:

- `python tests/native_pdf_validation.py`
- `python tests/fidelity/invoice.py --output runs/invoice/report.json`
- `python tests/fidelity/table.py --output runs/tables`
- `python tests/table_fidelity.py --output runs/table-fidelity`
- `python tests/real_document_validation.py --output runs/real-documents/report.json`

El catálogo versionado de documentos reales se encuentra en [tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json) con sus umbrales diferenciales y pruebas negativas congelados en [tests/real_document_thresholds.json](../../tests/real_document_thresholds.json) y la matriz del perfil estático de factura en [tests/invoice_profile.json](../../tests/invoice_profile.json) (véase el [perfil estático de factura](invoice-profile.md)).

## Páginas enfrentadas

El subconjunto de `@page :left` y `@page :right` admite un par explícito de `margin-left` y `margin-right` en cada regla, con longitudes absolutas no negativas. La suma horizontal de cada regla debe ser igual a la de la regla base. En progresión LTR, las páginas impares son `:right` y las pares son `:left`. Los contadores y cajas de margen de la regla base siguen aplicándose. No se admiten cambios de margen vertical o tamaño, otros estilos en cajas de margen laterales ni páginas con nombre. Esto no completa M9 (#9).

## Tamaño de página

El `@page size` nativo acepta `auto`, `portrait` o `landscape` usando el tamaño configurado; una longitud positiva produce un cuadrado y dos definen ancho y alto. Los tamaños con nombre son `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal` y `ledger`; la orientación puede preceder o seguir al nombre. Los valores inválidos se ignoran con un diagnóstico. Los selectores de página con nombre siguen sin admitirse. Véase el [ejemplo ejecutable](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

## Geometría de impresión (API de Rust)

Configure `options.page.print` con `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (importe `ferrink::options::PrintOptions`). El tamaño de página es el tamaño de corte. Un sangrado uniforme de 0–144 pt amplía `/BleedBox`; las marcas de corte agregan 18.125 pt fuera del sangrado, con líneas negras de 12 pt separadas 6 pt del borde del sangrado. Se aplica a todas las páginas sin cambiar la paginación ni las coordenadas de enlaces. Un sangrado inválido o no finito causa un error. El motor no extiende el arte fuera del borde de corte; no se debe suponer que esto crea sangrado imprimible. CSS `bleed` y `marks`, conversión mediante ICC, conversión CMYK, separaciones y preflight profesional siguen sin soporte. Esto no afirma conformidad con PDF/X ni con producción de impresión.

Configure `RenderOptions::xml_attachment` con un `XmlAttachment` que contenga un nombre ASCII simple terminado en `.xml`, bytes no vacíos y un `XmlRelationship` (`Source`, `Data`, `Alternative` o `Supplement`). El nombre solo admite letras ASCII, dígitos, `.`, `_` o `-` y hasta 255 bytes. Los bytes están limitados por `max_resource_bytes` y `max_pdf_bytes`. El emisor conserva los bytes, añade un árbol de nombres de archivos incrustados y `/AF` en el catálogo, y conserva los destinos nombrados. El llamador debe validar XML, esquema, semántica fiscal y la relación requerida. Esto no implementa un perfil Factur-X/ZUGFeRD. Faltan comprobaciones de perfil y evidencia independiente con veraPDF y un validador fiscal. No se declara conformidad.

Para un candidato experimental PDF/A-3b, configure `RenderOptions::pdfa3b_rgb_icc` con bytes ICC RGB suministrados por el llamador. Esto emite XMP y una intención de salida ICC; ICC por sí solo omite la identificación PDF/A. Solo se comprueba la cabecera ICC; valide el perfil y cada documento de forma independiente. Esto no demuestra conformidad PDF/A. Ejemplo ejecutable: `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf`.
