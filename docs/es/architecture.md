# Arquitectura de PDF Render

[English](../en/architecture.md) · [Português (Brasil)](../architecture.md) · **Español**

## Estado actual

| Componente | Estado |
|---|---|
| Engine Rust | Pipeline Fundamentos, factura, paginación y documentos reales (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`) con codificaciones explícitas, fuentes TrueType fijadas más `@font-face` y caché por contenido, shaping con `harfrust`, mapas `/ToUnicode`, imágenes PNG/JPEG (`/SMask`), SVG vectorial, cascada CSS con combinadores y selectores estructurales/de atributo, modelo de caja (`border-radius`, estilos de borde, `opacity`, `inline-block`), listas, multicolumna, tablas fijas (`colspan`/`rowspan`, `caption`, `border-spacing`, repetición de `thead` y división de filas altas), `orphans`/`widows`, `@page` A4/cajas de margen (`counter(page)`/`counter(pages)`), enlaces internos/externos, `/Outlines`, `/Info`, diagnósticos en modo estricto y límites. Flexbox/grid, scripts y bidi RTL (`bidi-rtl-unsupported`) siguen planificados para M8. |
| Biblioteca y worker | `render-core` expone `Engine` (incluyendo `render_isolated`), `RenderInput`, `RenderOptions` (`CancelToken`, `tenant_id`), `RenderOutput`, `RenderError`, `security::{UrlSecurityPolicy, HttpPolicy}`, `ResourceResolver`, `AuthorizedFileResolver::with_directory`, `FontCatalog`, `coverage_matrix` y la fachada `native::{NativeRenderer, render_html}`. `pdf-worker` ejecuta renderizado nativo o delegado mediante Protocolo v1 (por defecto) o Protocolo v2 (`--protocol v2` con backpressure, cancelación, errores estructurados, logs JSON y métricas) y sandbox del SO (`--sandbox`, `ops::JobStore`). Ambos crates tienen la publicación deshabilitada. |
| Calidad y documentación | Benchmark Python, catálogo real versionado ([corpus/real/catalog.json](../../corpus/real/catalog.json)), CI, gate nativo con dos lectores (`pypdf` + `pypdfium2`), gates diferenciales contra WeasyPrint (`tests/invoice_validation.py`, `tests/table_fidelity.py`, `tests/real_document_validation.py`), gate M6 de resiliencia/aislamiento/publicación (`tests/resilience_validation.py`, `release/slo-policy.json`), [matriz de compatibilidad](compatibility.md), [guía de resiliencia](resilience-production.md) y guías están en el repositorio. La comparación de rendimiento con carga controlada sigue pendiente. |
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
