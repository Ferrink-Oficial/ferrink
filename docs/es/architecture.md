# Arquitectura de PDF Render

[English](../en/architecture.md) · [Português (Brasil)](../architecture.md) · **Español**

## Estado actual

| Componente | Estado |
|---|---|
| Engine Rust | Pipeline Fundamentos, factura y paginación (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`) con codificaciones explícitas, fuentes TrueType fijadas e incrustadas, shaping con `harfrust`, mapas `/ToUnicode`, cascada CSS (abreviatura `font`), modelo de caja, tablas fijas con `border-collapse`, `@page` A4 y cajas de margen con `counter(page)`/`counter(pages)`, diagnósticos en modo estricto y límites. Renderiza `invoice` de forma nativa; repite encabezados en páginas posteriores y divide filas altas del cuerpo entre líneas de texto de las celdas. Las imágenes/SVG de capacidades para documentos reales y los scripts/bidi de compatibilidad web siguen incompletos. |
| Biblioteca y worker | `render-core` expone `Engine`, `RenderInput`, `RenderOptions`, `RenderOutput`, `RenderError`, `ResourceResolver`, `FontCatalog`, `coverage_matrix` y la fachada `native::{NativeRenderer, render_html}`. `pdf-worker` ejecuta el motor nativo o delega la renderización mediante el protocolo local por rutas. Ambos crates tienen la publicación deshabilitada. |
| Calidad y documentación | Benchmark Python, corpus, CI, gate nativo con dos lectores independientes (`pypdf` + `pypdfium2`), gate diferencial de `invoice` frente a WeasyPrint (`tests/invoice_validation.py`) y guías están en el repositorio. La verificación estricta con delegado mide la integración por transporte. El gate de tablas largas compara cada página de las dos tablas largas nativas con WeasyPrint y el benchmark aislado mide las etapas nativas. La comparación de rendimiento con carga controlada sigue pendiente. |
| Integraciones públicas | CLI de usuario, ABI C, bindings, SDKs HTTP, servicio y sitio web versionado están planificados. |

Consulte [guía de uso](usage.md), [protocolo actual](worker-protocol.md), [benchmark](benchmark.md) y [gates configurados](quality.md) para reproducir lo que existe hoy.

## Arquitectura objetivo

La engine es compartida por la biblioteca local y por el servicio. El benchmark sigue siendo un consumidor independiente. Las fronteras y los flujos abajo son decisiones de proyecto, con implementación y homologación regidas por [roadmap](roadmap.md).

```mermaid
flowchart LR
    Entrada["HTML, CSS y recursos"] --> DOM["Análisis y DOM"]
    DOM --> Estilos["Cascada y estilos calculados"]
    Estilos --> Caixas["Árbol de cajas y medición de texto"]
    Caixas --> Paginacao["Fragmentos de página"]
    Paginacao --> Desenho["Operaciones de dibujo y estructura lógica"]
    Desenho --> PDF["Generación de PDF"]
    Sessao["Contexto de renderización"] -.-> DOM
    Sessao -.-> Estilos
    Sessao -.-> Caixas
    Sessao -.-> Paginacao
    Sessao -.-> PDF
```

```mermaid
flowchart LR
    Rust["Aplicación Rust"] --> Fachada["Biblioteca Rust"]
    Local["Aplicaciones C, Python, Node, Java, Go y .NET"] --> FFI["ABI C o adaptador nativo"]
    FFI --> Fachada
    CLI["CLI local"] --> Fachada
    Bench["Benchmark"] --> Worker["Proceso trabajador"]
    Worker --> Fachada
    SDK["SDK HTTP o integración directa"] --> API["API de trabajos"]
    API --> Estado["PostgreSQL y bandeja de salida"]
    API --> Objetos["Objetos inmutables"]
    Estado --> Fila["Cola de referencias"]
    Fila --> Supervisor["Ejecutor y supervisor"]
    Supervisor --> Isolado["Entorno efímero de renderización sin credenciales"]
    Isolado --> Fachada
    Supervisor --> Objetos
    Supervisor --> Estado
    Fachada --> Engine["Motor Rust"]
```

## Primer camino nativo

Aceptar HTML y CSS necesarios para la factura, la tabla de 240 líneas y la tabla de 1.200 líneas. Registrar selección, cascada, herencia de fuentes y configuración de página en la matriz de cobertura. La factura protege el camino corto y el uso de memoria. Las tablas ejercitan medición y fragmentación de documentos largos. Ejecutar el candidato por el protocolo actual y comparar PDFs completos con las referencias bajo las mismas condiciones. Instrumentar parsing y estilos, texto, diseño, paginación y emisión. [benchmark inicial](baseline.md) registra las mediciones de las referencias.

## Decisiones

| Registro | Decisión |
|---|---|
| [ADR 001](architecture/001-monorepo.md) | Monorepo, fronteras de dependencia y responsables |
| [ADR 002](architecture/002-engine-and-local-interfaces.md) | Pipeline, biblioteca Rust, CLI, worker, ABI y bindings |
| [ADR 003](architecture/003-service-and-sdks.md) | Servicio, SDKs HTTP, ejecución distribuida y Azure |
| [ADR 004](architecture/004-distribution.md) | Paquetes, compatibilidad, releases y gobernanza |
| [ADR 005](architecture/005-documentation-and-evidence.md) | Documentación, validación y secuencia por marco |
