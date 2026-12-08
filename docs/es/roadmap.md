# Roadmap del motor HTML a PDF

Objetivo: construir una biblioteca y un motor capaces de renderizar HTML a PDF con amplia compatibilidad con la plataforma web, CSS de impresión y publicación profesional, y demostrar rendimiento, eficiencia y escalabilidad superiores a las alternativas en condiciones comparables. No hay plazos. Los recursos ilimitados no eliminan la necesidad de implementación, evidencias, límites explícitos ni validación.

El alcance incluye HTML, CSS, JavaScript, contenido dinámico, documentos largos, internacionalización, gráficos, accesibilidad, perfiles PDF, seguridad y operación distribuida. Los hitos iniciales no excluyen funciones posteriores. Una comparación limitada a un corpus no demuestra superioridad universal; las afirmaciones deben identificar su población y condiciones.

## Hitos y especificaciones detalladas

Las especificaciones detalladas enlazadas están actualmente en portugués; sus traducciones están pendientes.

| Hito | Objetivo | Detalles |
|---|---|---|
| M1 | Fundamentos y texto | [Arquitectura, fuentes, Unicode y PDF](roadmap/m1-m3.md#m1--fundamentos-y-texto) |
| M2 | Primera factura nativa | [HTML, CSS, cajas y tablas](roadmap/m1-m3.md#m2--primera-factura-nativa) |
| M3 | Paginación y tablas largas | [Fragmentación, contadores y tablas](roadmap/m1-m3.md#m3--paginación-y-tablas-largas) |
| M4 | Funciones para documentos reales | [Imágenes, SVG, documentos y layouts](roadmap/m4-m7.md#m4--funciones-para-documentos-reales) |
| M5 | Rendimiento y escala | [Comparación reproducible y costo](roadmap/m4-m7.md#m5--rendimiento-y-escala) |
| M6 | Resiliencia y producción | [Aislamiento, API y operación](roadmap/m4-m7.md#m6--resiliencia-y-producción) |
| M7 | PDF especializado | [Accesibilidad y conformidad](roadmap/m4-m7.md#m7--pdf-especializado) |
| M8 | Amplia compatibilidad web | [HTML, CSS y JavaScript](roadmap/m8-m10.md#m8--amplia-compatibilidad-web) |
| M9 | Publicación avanzada | [Funciones editoriales](roadmap/m8-m10.md#m9--publicación-avanzada) |
| M10 | Escala distribuida y evolución | [Servicio, ecosistema y mantenimiento](roadmap/m8-m10.md#m10--escala-distribuida-y-evolución) |
| M11 | Documentación y experiencia | [Guías, ejemplos y validación](roadmap/m11-documentation.md) |

Las dependencias son técnicas, no cronológicas: M2 depende de los fundamentos pertinentes de M1; M3 depende de M2; M4 depende de sus componentes y su fixture tipográfica completa depende del bidi de M8; M5 depende de candidatos con fidelidad demostrada y del runtime de M8 para la población JavaScript; M6 tiene requisitos aplicables desde M1; M7–M11 pueden avanzar en paralelo cuando estén listas sus dependencias. En M10 se implementan los bindings antes de documentarlos y probarlos en M11; cerrar M10 requiere concluir M11. M5 y M6 no significan que haya terminado la ampliación de cobertura.

## Conclusión y validación

El [plan de validación](roadmap/validation.md) define evidencias, pruebas micro y macro, CI, benchmarks, evals, determinismo y criterios comunes de aceptación. Cada elemento de los hitos especifica entradas, observables y métodos; las matrices detalladas, versiones y límites pendientes deben completarse y versionarse antes de ejecutar el gate, y su ausencia bloquea la conclusión. Una casilla solo se marca con evidencia trazable, ejecución reproducible y prueba negativa del propio test; los objetivos pendientes no cuentan como éxito. Cada hito requiere todos los elementos y dependencias, no solo evaluación o documentación.

**Estado actual:** el motor nativo completó los hitos M1 y M2 (pipeline modular de 8 etapas en `render-core`, codificaciones explícitas, fuentes TrueType fijadas e incrustadas, shaping con `harfrust`, saltos de línea UAX #14, `/ToUnicode`, cascada CSS con abreviatura `font`, modelo de caja, tablas de ancho fijo con `border-collapse`, `@page` A4 con márgenes y cajas de margen con `counter(page)`/`counter(pages)`, diagnósticos en modo estricto, límites, denegación de recursos por defecto, validación independiente en dos lectores con `pypdf` y `pypdfium2` y validación diferencial de `invoice` frente a WeasyPrint con umbrales congelados en `tests/invoice_validation.py`). La repetición/fragmentación multipágina de M3, imágenes/SVG de M4+ y las comparativas nativas de rendimiento siguen abiertas; el gate estricto de `pdfbench` continúa probando el worker delegado. La prueba de carga actual valida solo los delimitadores PDF y usa carga cerrada. Consulte [uso](usage.md), [benchmark](benchmark.md), [calidad](quality.md) y [baseline](baseline.md).

## Referencias técnicas

- [WeasyPrint: HTML, CSS, fuentes, PDF y funciones admitidas](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html); [riesgos del contenido no confiable](https://doc.courtbouillon.org/weasyprint/stable/common_use_cases.html).
- [Puppeteer: impresión PDF](https://pptr.dev/api/puppeteer.page.pdf) y [opciones PDF](https://pptr.dev/api/puppeteer.pdfoptions); [Prince: medios paginados](https://www.princexml.com/doc/paged/).
- [CSS Fragmentation](https://www.w3.org/TR/css-break-3/), [Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/), [PDF y ToUnicode](https://pdf-issues.pdfa.org/32000-2-2020/clause09.html), [validación veraPDF](https://docs.verapdf.org/validation/).

Las issues y milestones de GitHub siguen la ejecución; estos documentos versionados definen el contrato de conclusión. Los cambios de alcance o criterios requieren cambios trazables y revisión cruzada, con actualización de las issues afectadas.
