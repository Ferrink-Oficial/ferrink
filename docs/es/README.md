# PDF Render

**Idiomas:** [English](../../README.md) · [Português](../pt-BR/README.md) · Español

Motor experimental en Rust para generar PDF a partir de HTML, acompañado por un conjunto de pruebas de rendimiento. El objetivo es demostrar mayor eficiencia, velocidad y escalabilidad que los motores de referencia, manteniendo una fidelidad medible. Aún no se ha demostrado una ventaja de rendimiento.

El renderizador nativo completa ahora la base de M1: pipeline modular de 8 etapas, codificaciones explícitas, fuentes TrueType incrustadas (`DejaVu` y `Liberation Sans` en `assets/fonts`), shaping OpenType (`rustybuzz`), saltos de línea UAX #14, mapas `/ToUnicode`, diagnósticos en modo estricto, límites explícitos y denegación de recursos externos por defecto. Todavía no implementa el modelo de cajas completo de M2+, tablas, imágenes, scripts ni bidi/árabe de M8, por lo que rechaza los documentos actuales del corpus (`invoice`, `table-*`) en modo estricto. El worker persistente también puede delegar la renderización a WeasyPrint. Las mediciones existentes corresponden a motores de referencia y no al rendimiento del motor nativo. Ninguna de las dos rutas está lista para producción.

| Ruta | Función |
|---|---|
| [render-core](../../crates/render-core) | Contrato Rust y renderizador nativo experimental |
| [pdf-worker](../../crates/pdf-worker) | Worker persistente y adaptador de delegación |
| [pdfbench](../../pdfbench) | Corpus y pruebas de rendimiento en Python |
| [baseline](baseline.md) | Mediciones históricas de referencia |
| [docs](..) | Arquitectura, roadmap, protocolo, calidad y pipeline M1 |

## Primeros pasos

La versión de Rust está fijada en [rust-toolchain.toml](../../rust-toolchain.toml). Para las dependencias del benchmark y los motores de referencia, consulte la [guía de benchmark](benchmark.md).

```bash
cargo test --locked --workspace
cargo build --locked --release -p pdf-worker
python -m pdfbench corpus
python -m pdfbench verify --tag quick
```

El worker nativo usa un protocolo con marcos y no escribe directamente un archivo PDF. Consulte la [guía de uso](usage.md) y el [protocolo del worker](worker-protocol.md). `--delegate` usa un renderizador externo; no es renderización nativa.

El [roadmap](roadmap.md) define los hitos y sus evidencias. El [pipeline experimental de M1](m1-pipeline.md) ejecuta rondas aisladas de implementación y revisión; todavía no aprueba ni integra cambios automáticamente. Las [instrucciones para agentes](../../AGENTS.md) están en inglés.

## Idiomas de la documentación

El proyecto mantiene documentación en inglés, portugués de Brasil y español. La traducción de los documentos detallados existentes está en curso; consulte el [estado de traducción](../TRANSLATIONS.md). Las páginas actualmente solo en portugués no están disponibles todavía en los tres idiomas.
