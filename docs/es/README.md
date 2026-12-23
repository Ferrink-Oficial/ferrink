# Ferrink

**Idiomas:** [English](../../README.md) · [Português](../pt-BR/README.md) · Español

**El motor open source de documentos construido en Rust** (*Ferrum + Ink*, `Apache-2.0`). Ferrink es un motor experimental en Rust para generar PDF a partir de `HTML/CSS`, acompañado por el crate público y la CLI `ferrink` (`render`, `inspect`, `validate`, `coverage`) y su laboratorio de evaluación **Ferrink Bench** (`pdfbench`). El objetivo es demostrar mayor eficiencia, velocidad y escalabilidad que los motores de referencia, manteniendo una fidelidad medible. Aún no se ha demostrado una ventaja de rendimiento; los crates permanecen con `publish = false` antes del lanzamiento `v0.1`, y subcomandos de manipulación de PDFs externos como `ferrink merge` siguen planificados para el horizonte posconsolidación.

El renderizador nativo implementa los fundamentos, factura, paginación y capacidades para documentos reales: pipeline modular de 8 etapas, codificaciones explícitas, fuentes TrueType incrustadas más `@font-face` y caché direccionada por contenido, shaping OpenType (`harfrust`), saltos de línea UAX #14, mapas `/ToUnicode`, imágenes PNG/JPEG (alfa `/SMask`), SVG vectorial, cascada CSS con combinadores y selectores de atributo/estructurales, modelo de caja (`border-radius`, estilos de borde, `opacity`, `display: inline-block`), listas (`ul`/`ol`/`dl`), multicolumna, tablas fijas (`colspan`/`rowspan`, `caption`, `border-spacing`, repetición de `thead`), `orphans`/`widows`, `@page` con cajas de margen (`counter(page)`/`counter(pages)`), enlaces internos/externos, marcadores `/Outlines`, metadatos `/Info`, cribado estructural ISO 32000 (`ferrink validate --iso32000`), diagnósticos en modo estricto, límites explícitos y denegación de recursos externos por defecto. Renderiza de forma nativa los fixtures (`invoice`, tablas largas, `images`, `svg`, `contract`, `page-breaks`, `table-spans`, `columns`, `labels`, `typography_ltr`, `typography`) y el catálogo versionado ([tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json)) frente a dos lectores y WeasyPrint (`tests/fidelity/invoice.py`, `tests/table_fidelity.py`, `tests/real_document_validation.py`; véase la [matriz de compatibilidad](compatibility.md)). El bidi RTL básico UAX #9 (`unicode-bidi`, shaping RTL con `harfrust`, `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl` y alineación derecha predeterminada para RTL) está implementado para el fixture `typography` sin modificaciones; las sobrescrituras CSS `unicode-bidi`, las propiedades lógicas de caja (`margin-inline`, `padding-inline`, `border-inline`), y los scripts fuera del subconjunto inline opcional siguen planificados para M8. Flexbox y Grid tienen soporte parcial, incluidos flex en columna y filas con ajuste y Grid estático de pistas iguales. Las propiedades personalizadas y `var()` se limitan a `color`, `font-size`, `width` y `margin-left` en reglas comunes y estilos inline. `:root` permite definir tokens y transmitir color y tamaño de fuente. Consulte las restricciones en la matriz de compatibilidad. El worker persistente también puede delegar la renderización a WeasyPrint. El [baseline nativo intermedio](../../bench/baseline/static-native/README.md) es un diagnóstico histórico en una VM compartida, anterior al subsetting de fuentes. No demuestra una ventaja de rendimiento y el gate M5 en un runner dedicado sigue pendiente. Ninguna de las dos rutas está lista para producción.

| Ruta | Función |
|---|---|
| [ferrink](../../crates/core) | Fachada pública reducida en Rust |
| [ferrink-cli](../../crates/cli) | CLI autónoma `ferrink` (`render`, `inspect`, `validate`, `coverage`) |
| [render-core](../../crates/core/engine) | Pipeline interno de diseño, paginación, inspección y emisión PDF |
| [pdf-worker](../../crates/worker) | Worker persistente (`--native`, `--job-protocol`, `--profile-protocol` y `--delegate`) |
| [fuzz](../../fuzz) | Objetivos `cargo-fuzz` para HTML, CSS, SVG y paginación de tablas |
| [bench](../../bench) | **Ferrink Bench**: corpus y pruebas diferenciales en Python |
| [baseline](baseline.md) | Mediciones históricas de referencia |
| [docs](..) | Arquitectura, roadmap, protocolo, calidad y pipeline de desarrollo |

## Primeros pasos

La versión de Rust está fijada en [rust-toolchain.toml](../../rust-toolchain.toml). Para las dependencias del benchmark y los motores de referencia, consulte la [guía de benchmark](benchmark.md).

```bash
cargo test --locked --workspace
cargo run --locked -p ferrink-cli -- render tests/corpus/real/business-letter.html \
  --allow-asset-dir tests/corpus/real -o runs/quick/business-letter.pdf \
  --layout-json runs/quick/business-letter.layout.json
cargo run --locked -p ferrink-cli -- validate runs/quick/business-letter.pdf
cargo build --locked --release -p ferrink-worker
python -m bench corpus
python -m bench verify --tag quick
```

El worker nativo usa un protocolo con marcos y no escribe directamente un archivo PDF. Consulte la [guía de uso](usage.md) y el [protocolo del worker](worker-protocol.md). `--delegate` usa un renderizador externo; no es renderización nativa.

El [roadmap](roadmap.md) define los hitos y sus evidencias. El [pipeline experimental de desarrollo](development-pipeline.md) ejecuta rondas aisladas de implementación y revisión; todavía no aprueba ni integra cambios automáticamente. Las [instrucciones para agentes](../../AGENTS.md) están en inglés. Licenciado bajo [Apache-2.0](../../LICENSE) (consulte [avisos de terceros](../../NOTICE), [política de seguridad](../../SECURITY.md) y [guía de contribución](../../CONTRIBUTING.md)).

## Idiomas de la documentación

El proyecto mantiene documentación en inglés, portugués de Brasil y español. La traducción de los documentos detallados existentes está en curso; consulte el [estado de traducción](../TRANSLATIONS.md). Las páginas actualmente solo en portugués no están disponibles todavía en los tres idiomas.
