# ADR 001 · Organización del código

[English](../../en/architecture/001-monorepo.md) · [Português (Brasil)](../../pt-BR/architecture/001-monorepo.md) · **Español**

**Estado:** decisión de arquitectura. Los directorios nuevos entran según se implementen los componentes.

## Contexto y decisión

Implementación, contratos, corpus y documentación evolucionan juntos. Un **monorepo** permite revisar un cambio de punta a punta en el mismo PR, con artefactos distribuidos separadamente. Conservar el workspace Cargo y su lockfile para el código Rust. Cada ecosistema mantiene sus herramientas, manifiestos y lockfiles aplicables.

| Área | Ubicación | Responsabilidad |
|---|---|---|
| Núcleo Rust y ejecutable | `crates/` | Engine, fachada pública, ABI C, CLI, protocolo y componentes Rust del servicio conforme crezcan |
| Integraciones locales | `bindings/<lenguaje>/` | Adaptación idiomática, empaquetado nativo y ejemplos |
| Integraciones remotas | `sdks/<lenguaje>/` | Clientes HTTP, empaquetado y ejemplos |
| Transporte | `contracts/` | OpenAPI y esquemas de protocolo planificados, fixtures de contrato y reglas de compatibilidad |
| Infraestructura | `infra/` | Ejecución local de referencia, implementación Azure y configuración operativa |
| Validación | `bench/`, `tests/`, `bench/baseline/` | Corpus, referencias, herramientas de comparación y evidencias históricas |
| Documentación | `docs/` | Guías, decisiones, políticas y roadmap |

El núcleo depende de las bibliotecas de parsing, texto, diseño y emisión. La fachada Rust depende del núcleo. La CLI depende de la fachada; el worker depende actualmente del motor interno. Los bindings planificados pueden depender de la fachada o de la ABI. Los SDKs dependen sólo del contrato HTTP. Servicio e infraestructura pueden depender de los contratos y del worker. El benchmark trata motores como sistemas bajo prueba. Usar módulos internos para separar las etapas de la engine y crear crates cuando haya frontera pública, política de dependencias o necesidad de distribución propia.

Cuando un área gana mantenedores, asignar revisión por el camino. Los cambios de contrato requieren una revisión de los responsables de la interfaz y de los consumidores afectados. CI puede seleccionar tareas por área, con cambios de engine, contratos o empaquetado invalidando a todos los consumidores pertinentes.

El workspace Rust actual sitúa la fachada `ferrink` en `crates/core`, la implementación interna existente `render-core` en `crates/core/engine`, el paquete `ferrink-cli` en `crates/cli` y `ferrink-worker` en `crates/worker` (conservando el ejecutable `pdf-worker`). Los alias de archivos preservan las rutas anteriores de benchmark, corpus, WPT, automatización, baseline y sitio; `python -m pdfbench` sigue disponible junto a `python -m bench`. Estos alias heredados son enlaces simbólicos y requieren soporte de symlinks en el checkout; las rutas canónicas funcionan sin ellos.

## Alternativas y consecuencias

Repositorios separados darían autonomía de acceso y publicación desde el inicio, con costo de sincronizar PRs, fixtures y versiones entre equipos. Reevaluar la división cuando haya mantenedores, permisos o ciclos de lanzamiento independientes y el contrato entre las partes pueda ser probado a partir de artefactos publicados. Un posible nuevo repositorio debe consumir contratos versionados y ejecutar la misma matriz de compatibilidad.

Referencia: [workspaces en Cargo Book](https://doc.rust-lang.org/stable/cargo/reference/workspaces.html).
