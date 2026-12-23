# Uso actual del motor

La **engine** es el motor de renderización; la **biblioteca** lo expone a programas Rust; el **worker** es un proceso con protocolo de entrada y salida enmarcado. Esta guía describe el motor nativo y sus límites actuales. Las funciones planeadas se siguen en la [hoja de ruta](roadmap.md).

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

Use `ferrink render input.html -o output.pdf --pdfua1-candidate` o configure `RenderOptions::pdfua1_candidate = true`. Este subconjunto acepta solo elementos `h1`–`h6` y `p` hijos directos de `body` con texto sencillo o un solo enlace. Exige título y `lang` en `html`, considera el idioma de cada bloque y rechaza secuencias de texto incompatibles o no admitidas, imágenes, tablas, listas y otros contenidos generados. Emite un árbol marcado `Document` e identificación PDF/UA-1 para validación. Esto no establece conformidad; la revisión técnica humana sigue pendiente. Solo se acepta texto negro sobre una página blanca sin pintura. Cada documento requiere validación externa y revisión humana con lector de pantalla y teclado. Esta restricción no verifica el contraste general ni el significado. Este subconjunto exige al menos 6 pt. Las comprobaciones de avance y bandas rechazan superposiciones y posiciones fuera de página, pero no miden los contornos ni garantizan legibilidad. Cada bloque debe contener al menos un glifo con caja de contorno no vacía asociado a contenido distinto de controles o caracteres ignorables. Esto no demuestra tinta rasterizada ni extracción completa.

Un párrafo o título puede contener un `a` como único hijo con texto visible en una sola línea y un solo tramo de texto renderizado. Use un destino interno `#id` inequívoco o una URL HTTPS sencilla. El texto mixto, los elementos anidados y varios enlaces por bloque quedan fuera del alcance. Compruebe manualmente el significado de la etiqueta, el idioma, el foco y el destino con lector de pantalla y teclado. Defina `color:black` en los enlaces porque se rechaza el azul predeterminado. Use identificadores únicos en el documento y URL con prefijo `https://` en minúsculas, host ASCII sencillo, sin credenciales y con escapes porcentuales válidos. El subrayado decorativo del enlace se marca como artefacto.

```html
<p><a style="color:black" href="https://example.com/trains">Train schedules</a></p>
```

El texto sencillo y los contadores de encabezados y pies admitidos en `@page` se marcan como artefactos de paginación fuera del orden de lectura. Mantenga la información esencial en el cuerpo. Las etiquetas del visor siguen la numeración impresa inequívoca. Valide cada PDF externamente y revise el orden de lectura, el contenido repetido y la navegación con lector de pantalla y teclado.

## Identificación candidata PDF/A-3b

Use `ferrink render input.html -o output.pdf --pdfa3b-candidate RGB.icc` para activar explícitamente el candidato. La opción configura `RenderOptions::pdfa3b_rgb_icc` y `RenderOptions::pdfa3b_identification = true`. El XMP refleja los metadatos `/Info` e incluye `pdfaid:part` 3 y `pdfaid:conformance` B solo con identificación explícita. ICC por sí solo no añade identificación. Esto no garantiza conformidad; las validaciones y la revisión especializada siguen pendientes.

## JavaScript confiable en el worker

Compile con `cargo build --locked -p ferrink-worker --features javascript` e inicie `pdf-worker --native --trusted-javascript /ruta/absoluta/archivo.html`. La opción autoriza solo la ruta absoluta exacta aprobada por el operador, con bytes fijados al inicio; se rechazan bytes modificados. Las demás rutas siguen estáticas. La opción no admite assets, perfil, sesión ni delegación. Funciona con los protocolos clásico y `--job-protocol`. Use solo archivos locales confiables; use un supervisor de proceso para la cancelación.

## Sello de texto fijo

Repita un sello de texto sencillo en cada página sin reservar espacio en el flujo. Use un bloque `div` hijo directo de `body` con `left` y `top` explícitos en medidas absolutas no negativas desde el área útil de cada página, respetando los márgenes alternos. La única línea alineada a la izquierda debe caber. Use tamaño automático, márgenes y relleno cero, sin decoración, ID, elementos hijos, columnas, saltos ni desplazamientos opuestos. El modo estricto rechaza geometría incompatible del sello. El modo compatible registra el diagnóstico y mantiene el bloque en el flujo. El texto se repite en la extracción y puede superponerse al contenido. Sin apilamiento general, transparencia ni rotación. Agrupe el resto del contenido de `body` en bloques. Use un `body` sin ID, márgenes, relleno ni fondo.

```sh
echo '<div style="position:fixed;left:120pt;top:5pt;color:red">DRAFT</div><p>A</p><p style="break-before:page">B</p>' | ferrink render - -o stamp.pdf --strict
python tests/fixed_stamp.py target/debug/ferrink
```

## Posicionamiento relativo

Añade `position: relative` en bloques hijos directos de `body` con contenido en línea (#35). Cada fragmento se desplaza sin alterar los saltos ni la posición de los hermanos. Use `top`, `right`, `bottom` y `left` con `auto`, cero o medidas absolutas con signo. Los bloques anidados, columnas, porcentajes, apilamiento, Flex, Grid y posiciones absoluta y fija quedan fuera del alcance. Puede haber superposición o recorte en el borde de la página.

```sh
echo '<div style="position:relative;left:16px;top:6pt">A</div><div>B</div>' | ferrink inspect - --strict
```

## Contenido de cajas por página

Las reglas `@page :first`, `@page :left` y `@page :right` permiten cambiar solo `content` en seis cajas: `@top-left`, `@top-center`, `@top-right`, `@bottom-left`, `@bottom-center` y `@bottom-right`. Se admiten literales y `counter(page)`/`counter(pages)`; `none` y `normal` suprimen la caja. El estilo procede de la caja base. La precedencia es `:first` > lado > base; dentro del mismo selector prevalece la última regla. Use reglas separadas de las de márgenes enfrentados. Los lados requieren raíz LTR (#49); no se admite `!important` en los cambios. Las declaraciones de estilo con !important en cajas de margen base no están soportadas y se diagnostican.

```sh
echo '<style>@page {margin:30pt; @bottom-center {content:counter(page)}} @page :first {@bottom-center {content:none}} @page :left {@top-left {content:"Book"}} @page :right {@top-right {content:"Chapter"}} p {break-before:page}</style><p>A</p><p>B</p><p>C</p>' | ferrink render - -o book.pdf --strict --deterministic

```

## JavaScript inline opt-in

Compile con `cargo build --locked -p ferrink-cli --features javascript` y use `--javascript` con `render` o `inspect`; en la biblioteca compile con la feature y configure `RenderOptions.javascript = true`. Use solo entradas confiables. Tras el parseo, QuickJS integrado ejecuta scripts clásicos inline en orden del documento y vacía las microtareas tras cada script. `document.getElementById` permite cambiar `textContent` solo en elementos existentes `div`, `span` o `p` vacíos o con un nodo de texto. Los eventos locales usan `new Event(tipo)`, `addEventListener(tipo, función)` y `dispatchEvent` sin propagación. Se rechazan scripts externos. No hay red, archivos, temporizadores, módulos, `Date` ni `Math.random`. El rechazo de una promesa sin manejo inmediato detiene el trabajo. Cada documento recibe un runtime nuevo, con interrupción cooperativa de 250 ms, heap JS de 16 MiB y stack de 256 KiB. Esto no es una sandbox de producción; el worker requiere autorización explícita para JavaScript.

```sh
cargo build --locked -p ferrink-cli --features javascript
printf '%s' '<p id="name">Before</p><script>document.getElementById("name").textContent = "After";</script>' > inline.html
target/debug/ferrink render inline.html -o inline.pdf --javascript
```

## Flex en columna

El subconjunto `display: flex; flex-direction: column` exige ambas declaraciones en el mismo bloque. El contenedor debe ser hijo directo de `body`, con hijos directos que sean bloques hoja con contenido en línea y tamaños automáticos. `gap` acepta longitudes absolutas. Crecimiento, contracción, ajuste de línea, dirección en fila, alineación y Grid quedan fuera de este subconjunto (#35).

```sh
cat > flex.html <<'HTML'
<style>.stack { display: flex; flex-direction: column; gap: 10pt; } .stack > div { margin: 0; }</style>
<div class="stack"><div>First</div><div>Second</div></div>
HTML
ferrink render flex.html -o flex.pdf --strict
```

## Biblioteca Rust y CLI `ferrink`

El crate `ferrink` ofrece la fachada pública reducida en Rust (`render_html`, `Engine`, `EngineBuilder`, `RenderInput`, `RenderOptions`, `CompatibilityMode::{Strict, Compatible}`, `LayoutReport`, `validate_pdf`, `coverage_matrix`) sin exponer las representaciones internas de las etapas del pipeline:

```rust
use ferrink::{Engine, RenderInput, RenderOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = ferrink::render_html("<h1>¡Hola, Ferrink!</h1>")?;
    std::fs::write("hello.pdf", pdf.as_bytes())?;

    let engine = Engine::builder().build();
    let input = RenderInput::from_bytes("<p>Renderizado configurado</p>".as_bytes());
    let output = engine.render(&input, &RenderOptions::default())?;
    std::fs::write("output.pdf", output.pdf.as_bytes())?;
    Ok(())
}
```

La fachada pública expone `CancelToken`, `Engine::render_isolated` y políticas en `security`. La inspección respeta la cancelación, los plazos y el aislamiento de caché por inquilino.

La CLI autónoma `ferrink` ofrece subcomandos para conversión de documentos, inspección del sidecar JSON de diseño, comprobación básica de PDF y consulta de la matriz de cobertura:

```bash
cargo run --locked -p ferrink-cli -- render input.html -o output.pdf --strict \
  --diagnostics-json diag.json --layout-json layout.json --preview-svg-dir previews/
cargo run --locked -p ferrink-cli -- inspect input.html -o layout.json --compatible
cargo run --locked -p ferrink-cli -- validate output.pdf --json
cargo run --locked -p ferrink-cli -- validate output.pdf --iso32000 --json
cargo run --locked -p ferrink-cli -- coverage --json
```

Para renderizar e inspeccionar con la CLI, la entrada estándar respeta el límite predeterminado de 16 MiB para HTML. El comando de comprobación de PDF lee como máximo 256 MiB desde archivo o entrada estándar.

Las vistas SVG son aproximadas: se omiten recortes, las imágenes que no son JPEG usan marcadores, los degradados son aproximados y el texto usa fuentes del visor. Los diagnósticos de vista indican las tres primeras limitaciones; el PDF no se ve afectado.

`validate` comprueba solo el encuadre y los desplazamientos de referencias cruzadas clásicas. Un resultado positivo no demuestra validez estructural ni conformidad; los flujos xref se rechazan. Use lectores PDF independientes para validar. Añada `--iso32000` para analizar estructuralmente la cadena de referencias cruzadas (tablas y flujos), los flujos de objetos, las longitudes de flujos, las referencias, el árbol de páginas y los descriptores de fuentes; véase la [guía de conformidad ISO 32000](iso32000-conformance.md).


Dentro del workspace, `render-core` permanece como el crate interno de implementación (`Engine::render` libera representaciones intermedias entre etapas; `Engine::render_debug` conserva `PipelineArtifacts` para pruebas micro/macro). Los crates mantienen `publish = false` y API pre-1.0 hasta la etiqueta de publicación `v0.1`. `NativeRenderer` implementa `Renderer` para una ruta de archivo autorizada explícitamente y reutiliza un `FontCatalog` inmutable y una caché mutable limitada y direccionada por contenido entre trabajos comunes; los renderizados aislados o por inquilino usan una caché nueva.

### Capacidades de nativo y límites explícitos

- **Pipeline:** 8 etapas separadas (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`) que producen snapshots de representación intermedia (`PipelineArtifacts`) y errores tipados (`RenderError` con `ErrorCode`, `PipelineStage`, `SourceLocation` y lista de `Diagnostic`).
- **Entradas y codificaciones:** `RenderInput::HtmlBytes` y `RenderInput::HtmlFile` con codificaciones explícitas o detectadas automáticamente (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), detección de BOM y lectura de `<meta charset>`. Codificaciones inválidas, bytes NUL y caracteres de control no admitidos fallan con error tipado.
- **Diagnósticos y modo estricto:** distingue `Supported`, `IgnoredByStandard` (propiedades CSS desconocidas y valores CSS inválidos ignorados según la especificación CSS), `Unsupported` (funciones web válidas fuera del alcance admitido, incluidas declaraciones no aplicadas cuyo selector no coincide con ningún elemento) y `Error`. `CompatibilityMode::Strict` (por defecto) falla de forma cerrada ante cualquier diagnóstico `Error` o `Unsupported` que afecte al diseño.
- **Subconjunto HTML y CSS (nativo):** cubre elementos documentales, de texto, listas y tablas (`html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `img`, `svg`, `a`, `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` con `colspan`/`rowspan`), selectores (`*`, tipo, `.class`, `#id`, combinadores ` `, `>`, `+`, `~`, atributos, `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty`), `style` en línea, especificidad, `!important`, herencia, abreviatura `font`, `font-family`, `font-size` (`pt`/`px`/`mm`/`cm`/`in`/`em`/`%`), `font-weight`, `font-style` (además de oblicuo sintético `-12 deg`), `line-height`, `white-space`, `text-align` (`left`/`center`/`right`/`justify`), `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align` (incluido `sub`/`super`), `color`, `opacity`, `display` (`block`/`inline`/`inline-block`/`list-item`/`table`/`none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background`/`background-color`, `border*` (`solid`/`dashed`/`dotted`/`double`), `border-radius`, `border-collapse`, `border-spacing`, `orphans`, `widows`, `column-count`/`column-width`/`column-gap`/`column-rule`, `table-layout`, `break-before`/`break-after`/`break-inside: auto|avoid|page`, `@page` (`size`, `margin`, `@top-*`/`@bottom-*` con `counter(page)` y `counter(pages)`), `@font-face` y `direction: ltr`. Consulte `render_core::coverage_matrix()` o la [matriz de compatibilidad](compatibility.md).
- **Fuentes, medios, navegación y PDF:** incluye 11 fuentes TrueType fijadas de licencia abierta (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) registradas en [assets/fonts/MANIFEST.json](../../assets/fonts/MANIFEST.json) más `@font-face`. Aplica shaping con `harfrust`, saltos de línea UAX #14 (`unicode-linebreak`), incrusta imágenes PNG (incluida transparencia `/SMask`) y JPEG, emite SVG vectorial puro (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, transformaciones, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`), incrusta todas las fuentes usadas comprimidas con `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`) y emite mapas `/ToUnicode`, enlaces internos (`#id`) y externos (`https://`, `http://`, `mailto:`) en `/Annots`, marcadores jerárquicos `/Outlines` (`PageOptions::generate_bookmarks`) y metadatos `/Info` (`author`, `subject`, `keywords`) usando `RenderOptions::clock`.
- **Seguridad y límites:** los recursos externos se deniegan por defecto (`DenyAllResolver`); `AuthorizedFileResolver` permite solo rutas canónicas autorizadas explícitamente o ámbitos de directorio mediante `AuthorizedFileResolver::with_directory`. Límites cooperativos (`RenderLimits`) acotan bytes de entrada (16 MiB), nodos DOM (200 000), profundidad DOM (256), CSS (2 MiB), páginas (1 000), glifos (2 000 000), nodos/profundidad SVG, imágenes descomprimidas, PDF (128 MiB) y recursos secundarios (4 MiB). Sigue siendo necesario aislamiento a nivel de sistema operativo para entradas no confiables.

El paginador repite encabezados de tabla y divide filas altas del cuerpo entre líneas de texto de las celdas, respetando `orphans`/`widows`, el equilibrio multicolumna y los flujos `display: inline-block`. La paginación devuelve un error de funcionalidad no compatible si el encabezado repetido no deja espacio para el cuerpo o si una línea de texto no cabe debajo. Las funciones restantes incluyen Flex más allá del subconjunto en columna, Grid más allá de este subconjunto, scripts fuera del subconjunto inline/formularios/canvas, perfiles PDF/A y PDF/UA y bidi Unicode completo.

Los bloques y los límites entre filas del cuerpo admiten `break-before` y `break-after` con `page`, `avoid` o `avoid-page`. Los bloques y las tablas admiten `break-inside: avoid`. También se admiten los alias antiguos `page-break-*` y un único combinador de hermanos adyacentes (`A + B`).

Para ejecutar el gate independiente de PDF y el gate diferencial de `invoice` frente a WeasyPrint, instale `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`, `weasyprint==70.0`) en un entorno aislado, compile `pdf-worker` y ejecute:

```bash
cargo build --locked --release -p ferrink-worker
python tests/native_pdf_validation.py
python tests/fidelity/invoice.py --output runs/invoice-report.json
python tests/fidelity/table.py --output runs/tables
python tests/table_fidelity.py --output runs/table-fidelity
python tests/real_document_validation.py --output runs/real-documents-report.json
```

Los gates validan estructura, fuentes incrustadas, `/ToUnicode`, imágenes (`/SMask`), operadores vectoriales SVG, enlaces (`/Annots`), marcadores (`/Outlines`), metadatos `/Info`, extracción y búsqueda de texto, paridad visual, rechazo de PDFs truncados/corruptos en ambos lectores, rechazos en modo estrito y determinismo en sesión persistente con `pypdf` y Google PDFium (`pypdfium2`), además de Poppler `pdftotext` cuando está instalado.

## Worker persistente

Compile con `cargo build --locked -p ferrink-worker` e inicie `target/debug/pdf-worker --native` (pase `--allow-asset-dir DIR` solo cuando hojas de estilo relativas, imágenes o fuentes `@font-face` dentro de `DIR` sean explícitamente confiables). En el modo predeterminado de benchmark, envíe líneas JSON con rutas absolutas y lea la longitud decimal y los bytes PDF según el [protocolo](worker-protocol.md); un error de entrada o renderización termina el proceso. Pase `--job-protocol` (`target/debug/pdf-worker --native --job-protocol`) para usar el protocolo resiliente por trabajo (`ferrink-job-v1`), que devuelve encabezados estructurados de error y diagnósticos sin terminar la sesión del worker. `--delegate` integra otro proceso y no es renderización nativa.

## Otros lenguajes

Los bindings para Python, JavaScript/TypeScript, C, Java, Go y .NET están planeados, pero todavía no disponibles. Cualquier lenguaje capaz de iniciar subprocesos puede implementar el protocolo documentado; eso no constituye un SDK oficial. Se añadirán y probarán ejemplos para cada integración.

La biblioteca Rust ofrece `Engine::render_profiled` para medir las etapas y el procesamiento de texto del documento. El argumento `measurement_cache` activa o desactiva, para comparar, la caché de anchos acotada a cada renderizado. Los renderizados normales usan la caché.

El texto de los márgenes de página debe caber en el margen superior o inferior y en su espacio horizontal. El renderizador devuelve un error de fragmentación si el texto desborda ese espacio o se solapa con otra caja del mismo margen.

## Worker de producción, sandbox y herramientas de publicación

Para integración persistente en producción con recuperación de errores por trabajo, backpressure, cancelación, salida determinista, reintentos, métricas Prometheus/JSON y registros JSON sanitizados, use el protocolo de sesión (`--session`) o ejecute dentro del sandbox del SO (`--sandbox`):

```bash
target/release/ferrink render input.html -o output.pdf --deterministic
target/release/pdf-worker --session --native --max-in-flight 4 --log-json --deterministic \
  --ops-max-attempts 2 --metrics-file runs/metrics.json --metrics-prometheus-file runs/metrics.prom
target/release/pdf-worker --sandbox --job-dir /tmp/job1 --require-net-ns -- target/release/pdf-worker --native
python -m bench.release generate-sbom --output runs/sbom.cdx.json
python -m bench.release rollout --binary target/release/pdf-worker --output runs/rollout-audit.json
```

En Rust, `RenderOptions::subset_fonts` es `true` por defecto e incrusta subconjuntos TrueType deterministas que contienen solo los glifos usados y sus dependencias compuestas (las fuentes no TrueType o malformadas recurren a la incrustación completa; defina `subset_fonts = false` para incrustar fuentes completas cuando `deterministic` es `false`). Defina `RenderOptions::deterministic = true` para salida reproducible bit a bit (ordenación canónica de recursos mediante `BTreeMap`, eliminación de marcas de tiempo volátiles, `/Producer` y `/Creator` normalizados, `/ID` determinista con SHA-256 y subsetting TrueType determinista obligatorio). Use `ferrink::security::sanitize_for_log` para ocultar credenciales, tokens, URIs, correos electrónicos, CPF, SSN y tarjetas válidas según Luhn antes de emitir registros operativos.

Consulte [Resiliencia e Integración de Producción](resilience-production.md) para políticas de seguridad, límites y SLOs.

## Páginas enfrentadas

El subconjunto de `@page :left` y `@page :right` admite un par explícito de `margin-left` y `margin-right` en cada regla, con longitudes absolutas no negativas. La suma horizontal de cada regla debe ser igual a la de la regla base. En progresión LTR, las páginas impares son `:right` y las pares son `:left`. Los contadores y cajas de margen de la regla base siguen aplicándose. No se admiten cambios de margen vertical o tamaño, otros estilos en cajas de margen laterales ni páginas con nombre. Esto no completa M9 (#9).

Las reglas laterales con `!important` se diagnostican como no admitidas. Con dirección raíz RTL, `dir="auto"` o cascada indeterminada, el modo estricto falla y el compatible usa márgenes base con diagnóstico.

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

## Tamaño de página

El `@page size` nativo acepta `auto`, `portrait` o `landscape` usando el tamaño configurado; una longitud positiva produce un cuadrado y dos definen ancho y alto. Los tamaños con nombre son `A3`, `A4`, `A5`, `B4`, `B5`, `JIS-B4`, `JIS-B5`, `letter`, `legal` y `ledger`; la orientación puede preceder o seguir al nombre. Los valores inválidos se ignoran con un diagnóstico. Los selectores de página con nombre siguen sin admitirse. Véase el [ejemplo ejecutable](https://github.com/Ferrink-Oficial/ferrink/blob/main/crates/core/engine/examples/publishing/page-size.html).

```sh
ferrink render crates/core/engine/examples/publishing/page-size.html -o page-size.pdf
```

## Geometría de impresión (API de Rust)

Configure `options.page.print` con `PrintOptions { bleed_pt: 9.0, crop_marks: true }` (importe `ferrink::options::PrintOptions`). El tamaño de página es el tamaño de corte. Un sangrado uniforme de 0–144 pt amplía `/BleedBox`; las marcas de corte agregan 18.125 pt fuera del sangrado, con líneas negras de 12 pt separadas 6 pt del borde del sangrado. Se aplica a todas las páginas sin cambiar la paginación ni las coordenadas de enlaces. Un sangrado inválido o no finito causa un error. El motor no extiende el arte fuera del borde de corte; no se debe suponer que esto crea sangrado imprimible. CSS `bleed` y `marks`, conversión mediante ICC, conversión CMYK, separaciones y preflight profesional siguen sin soporte. Esto no afirma conformidad con PDF/X ni con producción de impresión.

```rust
use ferrink::options::{PrintOptions, RenderOptions};

let mut options = RenderOptions::default();
options.page.print = PrintOptions { bleed_pt: 9.0, crop_marks: true };
```

## Adjunto XML opcional en Rust

Configure `RenderOptions::xml_attachment` con un `XmlAttachment` que contenga un nombre ASCII simple terminado en `.xml`, bytes no vacíos y un `XmlRelationship` (`Source`, `Data`, `Alternative` o `Supplement`). El nombre solo admite letras ASCII, dígitos, `.`, `_` o `-` y hasta 255 bytes. Los bytes están limitados por `max_resource_bytes` y `max_pdf_bytes`. El emisor conserva los bytes, añade un árbol de nombres de archivos incrustados y `/AF` en el catálogo, y conserva los destinos nombrados. El llamador debe validar XML, esquema, semántica fiscal y la relación requerida. Esto no implementa un perfil Factur-X/ZUGFeRD. Faltan comprobaciones de perfil y evidencia independiente con veraPDF y un validador fiscal. No se declara conformidad.

Para un candidato experimental PDF/A-3b, configure `RenderOptions::pdfa3b_rgb_icc` con bytes ICC RGB suministrados por el llamador. Esto emite XMP y una intención de salida ICC; ICC por sí solo omite la identificación PDF/A. Solo se comprueba la cabecera ICC; valide el perfil y cada documento de forma independiente. Esto no demuestra conformidad PDF/A. Ejemplo ejecutable: `cargo run -p render-core --example pdfa3b_candidate -- RGB.icc invoice.xml output.pdf`.

En Linux, verifique 2000 páginas numeradas en horizontal con dos lectores y registre el tiempo y el pico de memoria en un directorio nuevo.

```bash
cargo build --locked -p render-core --example long_document
python tests/long_document_validation.py target/debug/examples/long_document runs/book
```

`text-align: start|end` lógico sigue la dirección resuelta de cada párrafo, incluidos valores heredados y `dir="auto"`. Flexbox, Grid, posicionamiento, propiedades CSS personalizadas, `unicode-bidi` y propiedades lógicas de caja siguen incompletos. El modo estricto informa de las funciones no admitidas reconocidas en reglas comunes; los diagnósticos de variables en @page y cajas de margen siguen incompletos; esto no demuestra conformidad WPT ni finalización de M8.

```html
<p dir="rtl" style="text-align: start">שלום Hello</p>
```

## Variables CSS

Use propiedades personalizadas en reglas comunes y estilos en línea. `color`, `font-size`, `width`, `margin-left`.

Declare tokens globales en `:root`, `html:root` o `html`. La pseudoclase solo selecciona el elemento raíz y tiene la especificidad de una clase. Los descendientes heredan las variables, el color y el tamaño de fuente calculados en la raíz. El motor no crea una caja para la raíz. Los selectores que usan `:root` con combinadores y las dimensiones de la raíz mediante `var()` reciben diagnóstico. El modo estricto rechaza los usos diagnosticados como no admitidos. El modo compatible los informa y continúa.

`font-size: ...rem` aún no está admitido. Si la declaración gana la cascada, el modo estricto la rechaza y el compatible registra un diagnóstico y hereda el tamaño del padre. Las declaraciones sobrescritas no generan este diagnóstico.

```css
:root { --brand: #004488; --size: 12pt; color: var(--brand); font-size: var(--size) }
p { color: var(--accent, var(--brand)); font-size: var(--size) }
```

Los nombres distinguen mayúsculas y minúsculas. La cascada considera la especificidad, el orden y `!important`. Cada elemento hereda los valores ya calculados en su padre. Las referencias en alternativas sin usar también cuentan en la detección de ciclos. Un ciclo invalida a sus miembros. Una variable ausente o cíclica usa la alternativa disponible. Un valor definido de tipo incorrecto omite la alternativa. Si la declaración ganadora resulta inválida al calcularla, se heredan el color y el tamaño de fuente, el ancho pasa a `auto` y el margen izquierdo a cero.

Use un solo valor simple o una llamada completa a `var()`. Los límites son 64 nombres por elemento, 128 bytes por nombre ASCII, 1.024 bytes por valor y 16 llamadas anidadas por expresión. La integración excluye concatenación, listas, `calc()`, dirección, `@page` y cajas de margen. Mantenga estas declaraciones literales.

Compare dos páginas con Chromium, incluido un sello fijo, enlaces y colores.

```sh
python tests/design_tokens.py target/debug/ferrink
python tests/design_tokens.py target/debug/ferrink --root
```
