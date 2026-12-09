# Uso actual del motor

La **engine** es el motor de renderización; la **biblioteca** lo expone a programas Rust; el **worker** es un proceso con protocolo de entrada y salida enmarcado. Esta guía describe el motor nativo y sus límites actuales. Las funciones planeadas se siguen en la [hoja de ruta](roadmap.md).

## Biblioteca Rust

En el workspace, `render-core` expone la fachada `Engine` (`RenderInput`, `InputEncoding`, `RenderOptions`, `PageOptions`, `CompatibilityMode`, `RenderLimits`, `DenyAllResolver`, `AuthorizedFileResolver`, `FontCatalog`, `coverage_matrix`), además de los auxiliares de compatibilidad `native::render_html` y `native::NativeRenderer`:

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

El auxiliar de compatibilidad para texto simple sigue funcionando para cadenas HTML UTF-8:

```rust
use render_core::native::render_html;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pdf = render_html("<p>Olá, mundo!</p>")?;
    std::fs::write("saida.pdf", pdf.as_bytes())?;
    Ok(())
}
```

El crate no está publicado y su API es pre-1.0. `NativeRenderer` implementa `Renderer` para una ruta de archivo autorizada explícitamente y reutiliza un `FontCatalog` inmutable entre trabajos sin estado mutable compartido.

### Capacidades de nativo y límites explícitos

- **Pipeline:** 8 etapas separadas (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`) que producen snapshots de representación intermedia (`PipelineArtifacts`) y errores tipados (`RenderError` con `ErrorCode`, `PipelineStage`, `SourceLocation` y lista de `Diagnostic`).
- **Entradas y codificaciones:** `RenderInput::HtmlBytes` y `RenderInput::HtmlFile` con codificaciones explícitas o detectadas automáticamente (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), detección de BOM y lectura de `<meta charset>`. Codificaciones inválidas, bytes NUL y caracteres de control no admitidos fallan con error tipado.
- **Diagnósticos y modo estricto:** distingue `Supported`, `IgnoredByStandard` (propiedades CSS desconocidas y valores CSS inválidos ignorados según la especificación CSS), `Unsupported` (funciones web válidas fuera del alcance admitido, incluidas declaraciones no aplicadas cuyo selector no coincide con ningún elemento) y `Error`. `CompatibilityMode::Strict` (por defecto) falla de forma cerrada ante cualquier diagnóstico `Error` o `Unsupported` que afecte al diseño.
- **Subconjunto HTML y CSS (nativo):** cubre elementos documentales, de texto, listas y tablas (`html`, `head`, `meta`, `title`, `style`, `link[rel=stylesheet]`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`, `aside`, `nav`, `address`, `blockquote`, `hr`, `small`, `sub`, `sup`, `u`, `s`, `del`, `mark`, `ul`, `ol`, `li`, `dl`, `dt`, `dd`, `figure`, `figcaption`, `img`, `svg`, `a`, `table`, `caption`, `colgroup`, `col`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` con `colspan`/`rowspan`), selectores (`*`, tipo, `.class`, `#id`, combinadores ` `, `>`, `+`, `~`, atributos, `:first-child`, `:last-child`, `:only-child`, `:nth-child`, `:empty`), `style` en línea, especificidad, `!important`, herencia, abreviatura `font`, `font-family`, `font-size` (`pt`/`px`/`mm`/`cm`/`in`/`em`/`%`), `font-weight`, `font-style` (además de oblicuo sintético `-12 deg`), `line-height`, `white-space`, `text-align` (`left`/`center`/`right`/`justify`), `text-decoration`, `text-transform`, `letter-spacing`, `text-indent`, `vertical-align` (incluido `sub`/`super`), `color`, `opacity`, `display` (`block`/`inline`/`inline-block`/`list-item`/`table`/`none`), `box-sizing`, `width`, `height`, `padding*`, `margin*`, `background`/`background-color`, `border*` (`solid`/`dashed`/`dotted`/`double`), `border-radius`, `border-collapse`, `border-spacing`, `orphans`, `widows`, `column-count`/`column-width`/`column-gap`/`column-rule`, `table-layout`, `break-before`/`break-after`/`break-inside: auto|avoid|page`, `@page` (`size`, `margin`, `@top-*`/`@bottom-*` con `counter(page)` y `counter(pages)`), `@font-face` y `direction: ltr`. Consulte `render_core::coverage_matrix()` o la [matriz de compatibilidad](compatibility.md).
- **Fuentes, medios, navegación y PDF:** incluye 11 fuentes TrueType fijadas de licencia abierta (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) registradas en [assets/fonts/MANIFEST.json](../../assets/fonts/MANIFEST.json) más `@font-face`. Aplica shaping con `harfrust`, saltos de línea UAX #14 (`unicode-linebreak`), incrusta imágenes PNG (incluida transparencia `/SMask`) y JPEG, emite SVG vectorial puro (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, transformaciones, `clipPath`, `linearGradient`, `radialGradient`, `<use>`, `text`/`tspan`), incrusta todas las fuentes usadas comprimidas con `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`) y emite mapas `/ToUnicode`, enlaces internos (`#id`) y externos (`https://`, `http://`, `mailto:`) en `/Annots`, marcadores jerárquicos `/Outlines` (`PageOptions::generate_bookmarks`) y metadatos `/Info` (`author`, `subject`, `keywords`) usando `RenderOptions::clock`.
- **Seguridad y límites:** los recursos externos se deniegan por defecto (`DenyAllResolver`); `AuthorizedFileResolver` permite solo rutas canónicas autorizadas explícitamente o ámbitos de directorio mediante `AuthorizedFileResolver::with_directory`. Límites cooperativos (`RenderLimits`) acotan bytes de entrada (16 MiB), nodos DOM (200 000), profundidad DOM (256), CSS (2 MiB), páginas (1 000), glifos (2 000 000), nodos/profundidad SVG, imágenes descomprimidas, PDF (128 MiB) y recursos secundarios (4 MiB). Sigue siendo necesario aislamiento a nivel de sistema operativo para entradas no confiables.

El paginador repite encabezados de tabla y divide filas altas del cuerpo entre líneas de texto de las celdas, respetando `orphans`/`widows`, el equilibrio multicolumna y los flujos `display: inline-block`. La paginación devuelve un error de funcionalidad no compatible si el encabezado repetido no deja espacio para el cuerpo o si una línea de texto no cabe debajo. Entre las funciones posteriores restantes están `display: flex`, `display: grid`, scripts/formularios/canvas, perfiles PDF/A y PDF/UA y bidi Unicode completo (`dir="rtl"` y árabe RTL fallan de forma cerrada en modo `Strict`).

Los bloques y los límites entre filas del cuerpo admiten `break-before` y `break-after` con `page`, `avoid` o `avoid-page`. Los bloques y las tablas admiten `break-inside: avoid`. También se admiten los alias antiguos `page-break-*` y un único combinador de hermanos adyacentes (`A + B`).

Para ejecutar el gate independiente de PDF y el gate diferencial de `invoice` frente a WeasyPrint, instale `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`, `weasyprint==70.0`) en un entorno aislado, compile `pdf-worker` y ejecute:

```bash
cargo build --locked --release -p pdf-worker
python tests/native_pdf_validation.py
python tests/invoice_validation.py --output runs/invoice-report.json
python tests/table_validation.py --output runs/tables
python tests/table_fidelity.py --output runs/table-fidelity
python tests/real_document_validation.py --output runs/real-documents-report.json
```

Los gates validan estructura, fuentes incrustadas, `/ToUnicode`, imágenes (`/SMask`), operadores vectoriales SVG, enlaces (`/Annots`), marcadores (`/Outlines`), metadatos `/Info`, extracción y búsqueda de texto, paridad visual, rechazo de PDFs truncados/corruptos en ambos lectores, rechazos en modo estrito y determinismo en sesión persistente con `pypdf` y Google PDFium (`pypdfium2`), además de Poppler `pdftotext` cuando está instalado.

## Worker persistente

Compile con `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native` (pase `--allow-asset-dir DIR` solo cuando hojas de estilo relativas, imágenes o fuentes `@font-face` dentro de `DIR` sean explícitamente confiables). Envíe líneas JSON con rutas absolutas y lea la longitud decimal y los bytes PDF según el [protocolo](worker-protocol.md). La salida estándar contiene datos binarios enmarcados, no directamente un archivo PDF. Un error de entrada o renderización termina el proceso. `--delegate` integra otro proceso y no es renderización nativa.

## Otros lenguajes

Los bindings para Python, JavaScript/TypeScript, C, Java, Go y .NET están planeados, pero todavía no disponibles. Cualquier lenguaje capaz de iniciar subprocesos puede implementar el protocolo documentado; eso no constituye un SDK oficial. Se añadirán y probarán ejemplos para cada integración.

La biblioteca Rust ofrece `Engine::render_profiled` para medir las etapas y el procesamiento de texto del documento. El argumento `measurement_cache` activa o desactiva, para comparar, la caché de anchos acotada a cada renderizado. Los renderizados normales usan la caché.

El texto de los márgenes de página debe caber en el margen superior o inferior y en su espacio horizontal. El renderizador devuelve un error de fragmentación si el texto desborda ese espacio o se solapa con otra caja del mismo margen.

## Worker de producción, sandbox y herramientas de publicación

Para integración persistente en producción con recuperación de errores por trabajo, backpressure, cancelación y registros JSON sanitizados, use el Protocolo v2 (`--protocol v2`) o ejecute dentro del sandbox del SO (`--sandbox`):

```bash
target/release/pdf-worker --protocol v2 --native --max-in-flight 4 --log-json --metrics-file runs/metrics.json
target/release/pdf-worker --sandbox --job-dir /tmp/job1 --require-net-ns -- target/release/pdf-worker --native
python -m pdfbench.release generate-sbom --output runs/sbom.cdx.json
python -m pdfbench.release rollout --binary target/release/pdf-worker --output runs/rollout-audit.json
```

Consulte [Resiliencia e Integración de Producción](resilience-production.md) para políticas de seguridad, límites y SLOs.
