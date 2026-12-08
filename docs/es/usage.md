# Uso actual del motor

La **engine** es el motor de renderización; la **biblioteca** lo expone a programas Rust; el **worker** es un proceso con protocolo de entrada y salida enmarcado. Esta guía describe el motor nativo M1 implementado y sus límites explícitos, no las funciones planeadas para [M2–M11 en el roadmap](roadmap.md).

## Biblioteca Rust

En el workspace, `render-core` expone la fachada M1 `Engine` (`RenderInput`, `InputEncoding`, `RenderOptions`, `PageOptions`, `CompatibilityMode`, `RenderLimits`, `DenyAllResolver`, `AuthorizedFileResolver`, `FontCatalog`, `coverage_matrix`), además de los auxiliares de compatibilidad `native::render_html` y `native::NativeRenderer`:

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

### Capacidades de M1 y límites explícitos

- **Pipeline:** 8 etapas separadas (`Input`, `Parsing`, `Normalization`, `Styles`, `Layout`, `Fragmentation`, `Drawing`, `Serialization`) que producen snapshots de representación intermedia (`PipelineArtifacts`) y errores tipados (`RenderError` con `ErrorCode`, `PipelineStage`, `SourceLocation` y lista de `Diagnostic`).
- **Entradas y codificaciones:** `RenderInput::HtmlBytes` y `RenderInput::HtmlFile` con codificaciones explícitas o detectadas automáticamente (`UTF-8`, `UTF-16LE`, `UTF-16BE`, `Windows-1252`, `ISO-8859-1`), detección de BOM y lectura de `<meta charset>`. Codificaciones inválidas, bytes NUL y caracteres de control no admitidos fallan con error tipado.
- **Diagnósticos y modo estricto:** distingue `Supported`, `IgnoredByStandard` (propiedades CSS desconocidas y valores CSS inválidos ignorados según la especificación CSS), `Unsupported` (funciones web válidas fuera del alcance de M1, incluidas declaraciones no aplicadas cuyo selector no coincide con ningún elemento) y `Error`. `CompatibilityMode::Strict` (por defecto) falla de forma cerrada ante cualquier diagnóstico `Error` o `Unsupported` que afecte al diseño.
- **Subconjunto HTML y CSS (M1):** cubre elementos documentales y de texto (`html`, `head`, `meta`, `title`, `style`, `body`, `p`, `div`, `h1`–`h6`, `span`, `strong`, `b`, `em`, `i`, `code`, `pre`, `br`, `section`, `article`, `main`, `header`, `footer`), selectores simples (`*`, tipo, `.class`, `#id`, listas), `style` inline, especificidad, herencia, `font-family`, `font-size` (`pt`/`px`/`em`/`%`), `font-weight`, `font-style`, `line-height`, `white-space` (`normal`/`pre`/`pre-wrap`/`nowrap`), `text-align` (`left`/`center`/`right`), `color`, `margin*` y `direction: ltr`. Consulte `render_core::coverage_matrix()` para la matriz versionada de M1.
- **Fuentes, shaping y PDF:** incluye 11 fuentes TrueType fijadas de licencia abierta (`DejaVu Sans`, `DejaVu Serif`, `DejaVu Sans Mono`, `Liberation Sans`) registradas en [assets/fonts/MANIFEST.json](../../assets/fonts/MANIFEST.json). Aplica shaping con `rustybuzz` (kerning, ligaduras OpenType, clústeres NFC/NFD, fallback por carácter), saltos de línea UAX #14 (`unicode-linebreak`), división de palabras largas por límite de clúster sin perder ni duplicar texto, incrusta todas las fuentes usadas comprimidas con `/FlateDecode` (`Type0` / `CIDFontType2` / `/FontFile2`) y emite mapas `/ToUnicode` (ISO 32000-2) y metadatos `/Info` deterministas usando `RenderOptions::clock`.
- **Seguridad y límites:** los recursos externos se deniegan por defecto (`DenyAllResolver`); `AuthorizedFileResolver` permite solo rutas canónicas autorizadas explícitamente. Límites cooperativos (`RenderLimits`) acotan bytes de entrada (16 MiB), nodos DOM (200 000), profundidad DOM (256), CSS (2 MiB), páginas (1 000), glifos (2 000 000), PDF (128 MiB) y recursos secundarios (4 MiB). Sigue siendo necesario aislamiento a nivel de sistema operativo para entradas no confiables.
- **Fuera de M1 (hitos posteriores):** el modelo de caja CSS (`width`, `height`, `padding`, `border`, `background`, `display: flex/grid`, `box-sizing`) y tablas corresponden a M2–M3; imágenes y SVG a M4; el algoritmo bidireccional Unicode completo (`rtl`/árabe/hebreo) a M8. El corpus actual de `pdfbench` (`invoice`, `table-*`) se rechaza en modo `Strict` hasta M2–M3.

Para ejecutar el gate independiente de M1 con dos lectores, instale `requirements.txt` (`pypdf==7.3.1`, `pypdfium2==5.15.2`, `Pillow==13.0.0`) en un entorno aislado, compile `pdf-worker` y ejecute:

```bash
cargo build --locked --release -p pdf-worker
python tests/native_pdf_validation.py
```

El gate valida estructura, fuentes incrustadas, `/ToUnicode`, extracción y búsqueda de texto, rasterización sin desbordamiento de márgenes, rechazo de PDFs truncados/corruptos en ambos lectores, rechazos en modo estricto y determinismo en sesión persistente con `pypdf` y Google PDFium (`pypdfium2`), además de Poppler `pdftotext` cuando está instalado.

## Worker persistente

Compile con `cargo build --locked -p pdf-worker` e inicie `target/debug/pdf-worker --native`. Envíe líneas JSON con rutas absolutas y lea la longitud decimal y los bytes PDF según el [protocolo](worker-protocol.md). La salida estándar contiene datos binarios enmarcados, no directamente un archivo PDF. Un error de entrada o renderización termina el proceso. `--delegate` integra otro proceso y no es renderización nativa.

## Otros lenguajes

Los bindings para Python, JavaScript/TypeScript, C, Java, Go y .NET están planeados, pero todavía no disponibles. Cualquier lenguaje capaz de iniciar subprocesos puede implementar el protocolo documentado; eso no constituye un SDK oficial. Se añadirán y probarán ejemplos para cada integración.
