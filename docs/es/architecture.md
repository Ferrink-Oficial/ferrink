# Arquitectura de PDF Render

[English](../en/architecture.md) · [Português (Brasil)](../architecture.md) · **Español**

## Estado actual

| Componente | Estado |
|---|---|
| Engine Rust | Prototipo experimental para HTML restringido y texto Windows-1252 en Helvetica. Sin CSS, tablas o fuentes incorporadas. Rechaza los documentos del corpus actual. |
| Biblioteca y worker | `render-core` expone un contrato Rust interno. `pdf-worker` ejecuta el prototipo o delega la renderización, usando el protocolo local por caminos. Ambos crates están configurados como no publicables. |
| Calidad y documentación | El benchmark Python, el corpus, CI y las guías actuales están en el repositorio. La estricta verificación con delegado mide la integración por el transporte. La fidelidad nativa y el desempeño comparativo todavía necesitan evidencia. |
| Integraciones públicas | CLI de usuario, ABI C, bindings, SDKs HTTP, servicio y sitio web versionado están planificados. |

Consulte [guía de uso](usage.md), [protocolo actual](worker-protocol.md), [benchmark](../benchmark.md) y [gates configurados](quality.md) para reproducir lo que existe hoy.

## Arquitectura objetivo

La engine es compartida por la biblioteca local y por el servicio. El benchmark sigue siendo un consumidor independiente. Las fronteras y los flujos abajo son decisiones de proyecto, con implementación y homologación regidas por [roadmap](../roadmap.md).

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

Aceptar HTML y CSS necesarios para la factura, la tabla de 240 líneas y la tabla de 1.200 líneas. Registrar selección, cascada, herencia de fuentes y configuración de página en la matriz de cobertura. La factura protege el camino corto y el uso de memoria. Las tablas ejercitan medición y fragmentación de documentos largos. Ejecutar el candidato por el protocolo actual y comparar PDFs completos con las referencias bajo las mismas condiciones. Instrumentar parsing y estilos, texto, diseño, paginación y emisión. [benchmark inicial](../../baseline/README.md) registra las mediciones de las referencias.

## Decisiones

| Registro | Decisión |
|---|---|
| [ADR 001](architecture/001-monorepo.md) | Monorepo, fronteras de dependencia y responsables |
| [ADR 002](architecture/002-engine-and-local-interfaces.md) | Pipeline, biblioteca Rust, CLI, worker, ABI y bindings |
| [ADR 003](architecture/003-service-and-sdks.md) | Servicio, SDKs HTTP, ejecución distribuida y Azure |
| [ADR 004](architecture/004-distribution.md) | Paquetes, compatibilidad, releases y gobernanza |
| [ADR 005](architecture/005-documentation-and-evidence.md) | Documentación, validación y secuencia por marco |
