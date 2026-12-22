# Inventario semántico de la fuente

La función interna `render_core::semantics::source_semantics` recibe un `ParsedDom` limitado producido por `parse::parse_input`. Devuelve un árbol en orden de fuente HTML con roles PDF candidatos, `lang` heredado, texto y `alt` de imágenes. Las alternativas ausentes y vacías se mantienen distintas. El inventario excluye contenido de head, script, style y template e ignora nodos de texto que contienen solo espacios.

Esta es una base para [M7](roadmap/documents-performance-production-pdf.md#pdf-especializado), no una función de PDF etiquetado ni un validador PDF/UA. No calcula visibilidad CSS, semántica ARIA, contenido generado, asociaciones de tablas, paginación ni orden final de lectura. No modifica el PDF y no demuestra accesibilidad ni conformidad. El mapeo es provisional y no emite `/StructTreeRoot`, contenido marcado ni anotaciones. PDF/UA-1 y PDF/UA-2, la validación automática y la revisión humana con tecnología asistiva siguen pendientes.

Los ejemplos ejecutables y pruebas de regresión están en `crates/core/engine/tests/source_semantics.rs`; ejecute `cargo test -p render-core --test source_semantics`.
