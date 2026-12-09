# Roadmap del motor HTML a PDF

Objetivo: construir una biblioteca y un motor capaces de renderizar HTML a PDF con amplia compatibilidad con la plataforma web, CSS de impresión y publicación profesional, y demostrar rendimiento, eficiencia y escalabilidad superiores a las alternativas en condiciones comparables. No hay plazos. Los recursos ilimitados no eliminan la necesidad de implementación, evidencias, límites explícitos ni validación.

El alcance incluye HTML, CSS, JavaScript, contenido dinámico, documentos largos, internacionalización, gráficos, accesibilidad, perfiles PDF, seguridad y operación distribuida. Los hitos iniciales no excluyen funciones posteriores. Una comparación limitada a un corpus no demuestra superioridad universal; las afirmaciones deben identificar su población y condiciones.

## Hitos y especificaciones detalladas

Las especificaciones detalladas enlazadas están disponibles en inglés, portugués de Brasil y español.

| Hito | Objetivo | Detalles |
|---|---|---|
| Fundamentos | Fundamentos y texto | [Arquitectura, fuentes, Unicode y PDF](roadmap/foundations-invoice-pagination.md#fundamentos-y-texto) |
| Factura | Primera factura nativa | [HTML, CSS, cajas y tablas](roadmap/foundations-invoice-pagination.md#primera-factura-nativa) |
| Paginación | Paginación y tablas largas | [Fragmentación, contadores y tablas](roadmap/foundations-invoice-pagination.md#paginación-y-tablas-largas) |
| capacidades para documentos reales | Funciones para documentos reales | [Imágenes, SVG, documentos y layouts](roadmap/documents-performance-production-pdf.md#funciones-para-documentos-reales) |
| rendimiento y escala | Rendimiento y escala | [Comparación reproducible y costo](roadmap/documents-performance-production-pdf.md#rendimiento-y-escala) |
| resiliencia y producción | Resiliencia y producción | [Aislamiento, API y operación](roadmap/documents-performance-production-pdf.md#resiliencia-y-producción) |
| perfiles PDF | PDF especializado | [Accesibilidad y conformidad](roadmap/documents-performance-production-pdf.md#pdf-especializado) |
| compatibilidad web | Amplia compatibilidad web | [HTML, CSS y JavaScript](roadmap/web-publishing-ecosystem.md#amplia-compatibilidad-web) |
| publicación avanzada | Publicación avanzada | [Funciones editoriales](roadmap/web-publishing-ecosystem.md#publicación-avanzada) |
| escala distribuida y evolución | Escala distribuida y evolución | [Servicio, ecosistema y mantenimiento](roadmap/web-publishing-ecosystem.md#escala-distribuida-y-evolución) |
| documentación y experiencia | Documentación y experiencia | [Guías, ejemplos y validación](roadmap/documentation-experience.md) |

Las dependencias son técnicas, no cronológicas: la factura depende de los fundamentos pertinentes; la paginación depende de la factura; capacidades para documentos reales depende de sus componentes y su fixture tipográfica completa depende del bidi de compatibilidad web; rendimiento y escala depende de candidatos con fidelidad demostrada y del runtime de compatibilidad web para la población JavaScript; resiliencia y producción tiene requisitos aplicables desde los fundamentos; perfiles PDF hasta documentación pueden avanzar en paralelo cuando estén listas sus dependencias. En escala distribuida y evolución se implementan los bindings antes de documentarlos y probarlos en documentación y experiencia; cerrar escala distribuida y evolución requiere concluir documentación y experiencia. rendimiento y escala y resiliencia y producción no significan que haya terminado la ampliación de cobertura.

## Conclusión y validación

El [plan de validación](roadmap/validation.md) define evidencias, pruebas micro y macro, CI, benchmarks, evals, determinismo y criterios comunes de aceptación. Cada elemento de los hitos especifica entradas, observables y métodos; las matrices detalladas, versiones y límites pendientes deben completarse y versionarse antes de ejecutar el gate, y su ausencia bloquea la conclusión. Una casilla solo se marca con evidencia trazable, ejecución reproducible y prueba negativa del propio test; los objetivos pendientes no cuentan como éxito. Cada hito requiere todos los elementos y dependencias, no solo evaluación o documentación.

**Estado actual:** el motor nativo implementa los fundamentos, factura, paginación y capacidades para documentos reales (pipeline modular de 8 etapas en `render-core`, codificaciones explícitas, fuentes TrueType fijadas más `@font-face` y caché por contenido, shaping con `harfrust`, saltos de línea UAX #14, `/ToUnicode`, imágenes PNG/JPEG con `/SMask`, SVG vectorial, cascada CSS con abreviatura `font`, combinadores y selectores estructurales/de atributo, modelo de caja con `border-radius`/`opacity`/`inline-block`, listas, multicolumna, tablas fijas con `colspan`/`rowspan`/`caption`/`border-spacing`, `orphans`/`widows`, `@page` A4 con cajas de margen `counter(page)`/`counter(pages)`, enlaces internos/externos, marcadores `/Outlines`, metadatos `/Info`, diagnósticos en modo estricto, límites, denegación de recursos por defecto, validación independiente en dos lectores `pypdf` y `pypdfium2`, validación diferencial frente a WeasyPrint en `tests/invoice_validation.py`, `tests/table_fidelity.py` y `tests/real_document_validation.py`, además del catálogo versionado [corpus/real/catalog.json](../../corpus/real/catalog.json) y la [matriz de compatibilidad](compatibility.md)). El bidi árabe RTL complejo (`bidi-rtl-unsupported`), flex/grid, scripts, PDF/A/UA y la comparación nativa de rendimiento con carga controlada siguen pendientes; el gate estricto de `pdfbench` continúa probando el worker delegado. La prueba de carga actual valida solo los delimitadores PDF y usa carga cerrada. Consulte [uso](usage.md), [compatibilidad](compatibility.md), [benchmark](benchmark.md), [calidad](quality.md) y [baseline](baseline.md).

## Referencias técnicas

- [WeasyPrint: HTML, CSS, fuentes, PDF y funciones admitidas](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html); [riesgos del contenido no confiable](https://doc.courtbouillon.org/weasyprint/stable/common_use_cases.html).
- [Puppeteer: impresión PDF](https://pptr.dev/api/puppeteer.page.pdf) y [opciones PDF](https://pptr.dev/api/puppeteer.pdfoptions); [Prince: medios paginados](https://www.princexml.com/doc/paged/).
- [CSS Fragmentation](https://www.w3.org/TR/css-break-3/), [Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/), [PDF y ToUnicode](https://pdf-issues.pdfa.org/32000-2-2020/clause09.html), [validación veraPDF](https://docs.verapdf.org/validation/).

Las issues y milestones de GitHub siguen la ejecución; estos documentos versionados definen el contrato de conclusión. Los cambios de alcance o criterios requieren cambios trazables y revisión cruzada, con actualización de las issues afectadas.
