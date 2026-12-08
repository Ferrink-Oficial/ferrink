# PDF Render architecture

**English** · [Português (Brasil)](../architecture.md) · [Español](../es/architecture.md)

## Current status

| Component | Status |
|---|---|
| Rust engine | M1+M2 pipeline (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`) with explicit encodings, pinned embedded TrueType fonts, `harfrust` shaping, `/ToUnicode` CMaps, CSS cascade (`font` shorthand), box model, fixed-layout collapsed-border tables, `@page` A4/margin boxes with `counter(page)`/`counter(pages)`, strict diagnostics, and limits. Renders `invoice` natively; rejects M3+ multipage table repetition/fragmentation, M4 images/SVG, and M8 scripts/RTL/bidi. |
| Library and worker | `render-core` exposes `Engine`, `RenderInput`, `RenderOptions`, `RenderOutput`, `RenderError`, `ResourceResolver`, `FontCatalog`, `coverage_matrix`, and compatibility facade `native::{NativeRenderer, render_html}`. `pdf-worker` runs the native M1+M2 engine or delegates rendering over the path-based protocol. Both crates have publishing disabled. |
| Quality and documentation | Python benchmark, corpus, CI, two-reader native M1 gate (`pypdf` + `pypdfium2`), M2 `invoice` differential gate against WeasyPrint (`tests/invoice_validation.py`), and guides are in the repository. Strict delegate verification tests transport integration. M3+ multipage native fidelity and comparative performance still need evidence. |
| Public integration | User CLI, ABI C, bindings, SDKs HTTP, service and versioned site are planned. |

See [user guide](usage.md), [current protocol](worker-protocol.md), [benchmark](benchmark.md) and [configured gates](quality.md) to reproduce the current behavior.

## Target Architecture

The engine is shared by the local library and the service. The benchmark remains an independent consumer. The boundaries and flows below are design decisions, with implementation and approval governed by [roadmap](roadmap.md).

```mermaid
flowchart LR
    Input["HTML, CSS, and resources"] --> DOM["Parsing and DOM"]
    DOM --> Styles["Cascade and computed styles"]
    Styles --> Boxes["Box tree and text measurement"]
    Boxes --> Pagination["Page fragments"]
    Pagination --> Drawing["Drawing operations and logical structure"]
    Drawing --> PDF["PDF emission"]
    Session["Render context"] -.-> DOM
    Session -.-> Styles
    Session -.-> Boxes
    Session -.-> Pagination
    Session -.-> PDF
```

```mermaid
flowchart LR
    Rust["Rust application"] --> Facade["Rust library"]
    Local["C, Python, Node, Java, Go, and .NET applications"] --> FFI["C ABI or native adapter"]
    FFI --> Facade
    CLI["Local CLI"] --> Facade
    Bench["Benchmark"] --> Worker["Worker process"]
    Worker --> Facade
    SDK["HTTP SDK or direct integration"] --> API["Jobs API"]
    API --> State["PostgreSQL and outbox"]
    API --> Objects["Immutable objects"]
    State --> Queue["Reference queue"]
    Queue --> Supervisor["Executor and supervisor"]
    Supervisor --> Sandbox["Ephemeral rendering sandbox without credentials"]
    Sandbox --> Facade
    Supervisor --> Objects
    Supervisor --> State
    Facade --> Engine["Rust engine"]
```

## First native path

Accept the HTML and CSS required for the invoice, 240 line table and 1,200 line table. Register selection, cascade, font inheritance and page configuration in the coverage matrix. The invoice protects the short path and memory usage. Tables exercise measurement and fragmentation of long documents. Run the candidate by the current protocol and compare full PDFs with the references under the same conditions. Instrument parsing and styles, text, layout, pagination and emission. [initial benchmark](../../baseline/README.md) records the measurements of the references.

## Decisions

| Record | Decision |
|---|---|
| [ADR 001](architecture/001-monorepo.md) | Monorepo, border of dependency and responsible |
| [ADR 002](architecture/002-engine-and-local-interfaces.md) | Pipeline, Rust library, CLI, worker, ABI and bindings |
| [ADR 003](architecture/003-service-and-sdks.md) | Service, SDKs HTTP, distributed execution and Azure |
| [ADR 004](architecture/004-distribution.md) | Packages, compatibility, releases and governance |
| [ADR 005](architecture/005-documentation-and-evidence.md) | Documentation, validation and sequence by milestone |
