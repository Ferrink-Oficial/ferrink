# Ferrink architecture

**English** · [Português (Brasil)](../architecture.md) · [Español](../es/architecture.md)

## Current status

| Component | Status |
|---|---|
| Rust engine | native rendering pipeline (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`) with explicit encodings, pinned embedded TrueType fonts plus `@font-face` and content-addressed asset caching, `harfrust` shaping, `/ToUnicode` CMaps, PNG/JPEG images (`/SMask` alpha), pure-vector SVG graphics, CSS cascade with combinators and structural/attribute selectors, box model (`border-radius`, border styles, `opacity`, `inline-block`), lists, multi-column layout, fixed-layout tables (`colspan`/`rowspan`, `caption`, `border-spacing`, repeated `thead` headers, split oversized rows), `orphans`/`widows`, `@page` A4/margin boxes (`counter(page)`/`counter(pages)`), internal/external links, `/Outlines` bookmarks, `/Info` metadata, strict diagnostics, and limits. UAX #9 RTL bidi (`unicode-bidi`, `harfrust` RTL shaping, `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl`, default RTL right alignment) is implemented for the unmodified `typography` fixture (PR `#31`). CSS `unicode-bidi` overrides, logical box properties, flexbox/grid, and scripts beyond the opt-in inline subset remain planned for M8. |
| Library, CLI and worker | `ferrink` exposes the narrow public Rust facade (`render_html`, `Engine::builder`, `CompatibilityMode::{Strict, Compatible}`, `LayoutReport`, `validate_pdf`, `coverage_matrix`) and standalone `ferrink` CLI (`render`, `inspect`, `validate`, `coverage`). `render-core` runs the internal pipeline (dropping intermediate stage IRs during `Engine::render` and retaining them only in `Engine::render_debug`). `pdf-worker` supports `--native`, `--job-protocol` (non-terminating per-job recovery), `--profile-protocol`, and `--delegate`. Crates keep `publish = false` prior to `v0.1`. |
| Quality and documentation | Python benchmark, versioned real-document corpus ([tests/corpus/real/catalog.json](../../tests/corpus/real/catalog.json)), CI, two-reader native PDF gate (`pypdf` + `pypdfium2`), differential gates against WeasyPrint (`tests/fidelity/invoice.py`, `tests/table_fidelity.py`, `tests/real_document_validation.py`), [compatibility matrix](compatibility.md), and guides are in the repository. Strict delegate verification tests transport integration. Controlled comparative load performance remains open. |
| Public integration | Registry publication (`crates.io` under `Apache-2.0`), WebAssembly target, ABI C, Ferrink SDK bindings and HTTP clients, Ferrink Cloud service, and versioned site (`ferrink.dev` / `ferrink.rs`) are planned. |

The worker also provides the session protocol (`--session`), cooperative cancellation, tenant isolation, operational metrics, deterministic mode (pure-Rust TrueType subsetting and canonical PDF ordering), LGPD/GDPR log redaction, and the OS sandbox; see the [resilience guide](resilience-production.md) and `tests/resilience_validation.py`.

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

Accept the HTML and CSS required for the invoice, 240 line table and 1,200 line table. Register selection, cascade, font inheritance and page configuration in the coverage matrix. The invoice protects the short path and memory usage. Tables exercise measurement and fragmentation of long documents. Run the candidate by the current protocol and compare full PDFs with the references under the same conditions. Instrument parsing and styles, text, layout, pagination and emission. [initial benchmark](../../bench/baseline/README.md) records the measurements of the references.

## Decisions

| Record | Decision |
|---|---|
| [ADR 001](architecture/001-monorepo.md) | Monorepo, border of dependency and responsible |
| [ADR 002](architecture/002-engine-and-local-interfaces.md) | Pipeline, Rust library, CLI, worker, ABI and bindings |
| [ADR 003](architecture/003-service-and-sdks.md) | Service, SDKs HTTP, distributed execution and Azure |
| [ADR 004](architecture/004-distribution.md) | Packages, compatibility, releases and governance |
| [ADR 005](architecture/005-documentation-and-evidence.md) | Documentation, validation and sequence by milestone |
