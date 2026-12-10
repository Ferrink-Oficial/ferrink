# ADR 002 · Engine and local interfaces

**English** · [Português (Brasil)](../../pt-BR/architecture/002-engine-and-local-interfaces.md) · [Español](../../es/architecture/002-engine-and-local-interfaces.md)

**Status:** target architecture. See the [usage guide](../usage.md) for what runs today.

## Context and decision

Use the same renderer from Rust, from other languages, and from isolated processes. Rendering stages use internal types. A public Rust facade owns the contract for inputs, outputs, diagnostics, and lifetime.

- The parser builds the DOM. The cascade computes styles and the box tree resolves geometry and measures text. Layout measures table rows at the resolved width and reuses the results during fragmentation. Fragmentation tracks the next row, headers, cells that span breaks, and passes required for global counters.
- Page fragments produce drawing operations and carry the logical information for links, searchable text, and accessibility structure. The PDF emitter and approximate per-page `SVG` previews use the display list. A structured layout sidecar reports page geometry, bounding boxes, text, fonts, links and destinations from paginated layout; `PNG` preview export remains planned. These outputs do not require a general-purpose third-party PDF parser. Arbitrary ingestion, inspection, or rasterization of external legacy PDFs remains outside the core MVP and is tracked separately as a post-consolidation horizon. PDF/A, PDF/UA, ICC/CMYK color, production boxes, forms, attachments, signatures, and encryption are criteria for evolving or replacing the emitter in PDF profiles and advanced publishing. The initial path uses `html5ever` for HTML, plans to use `cssparser` for CSS syntax, pins Pango and fonts as a typography reference, and evaluates `krilla` for emission with embedded fonts and character maps. Pango is a reference adapter outside the core. Evaluate Rust backends for text and SVG against coverage and profiling results. Qualifying distributed scale and evolution packages requires a pinned backend and font catalog and semantic and visual evidence per target.
- Each call has a context for resource policy, fonts, limits, cancellation, diagnostics, and stage instrumentation. The resolver receives caller-authorized resources. Deny arbitrary files and network by default. The web compatibility runtime accesses the DOM and resources through the same session. Mutations invalidate DOM styles and layout. Synchronous CSSOM and geometry queries bring required results up to date before returning. Print readiness and deadline determine when the print pipeline takes the document state. Tests can fix the clock, fonts, locale, and assets.
- The Rust facade takes HTML bytes, options, and a resource collection or resolver. It returns a PDF (and optional structured layout metadata) with diagnostics, or an error with a code, stage, and safe context. Unsupported features follow explicit compatibility modes: `Strict` fails closed on layout-affecting unsupported features or disallowed resources, whereas `Compatible` mode performs bounded, documented fallback and emits structured per-page/element warnings so callers can accept, reject, or route jobs to a fallback engine. An optional deterministic binary mode pins volatile metadata, identifiers, and font subsetting for bit-reproducible output across platforms. Offline execution without telemetry or sensitive document content in error logs is the default privacy posture. Each run has independent state. Bound shared configuration and caches and document their concurrency guarantees. The library provides cooperative limits. A supervisor enforces hard termination, process memory ceilings, and isolation for untrusted input.
- The `ferrink` CLI performs subcommand-driven operations per invocation (`ferrink render`, plus `ferrink inspect`, `ferrink validate`, and planned post-consolidation `ferrink merge`), reads a file or stdin, writes the PDF or structured report to the chosen destination, and prints diagnostics to stderr. The worker keeps a persistent session. Preserve the [path-based benchmark protocol](../worker-protocol.md), its limits, and its failure behavior. Use that protocol with trusted input. Select the new transport with an explicit process option. Use length-prefixed framing for bytes and metadata, with separate limits and correlated structured responses.
- The C ABI uses the C calling convention, fixed-width types where appropriate, opaque handles, and stable codes. The loader checks the ABI version before using other functions. Borrowed inputs are read only during a call. The initial ABI receives a closed resource collection and exposes no foreign callbacks. Cancellation uses a handle another thread can signal. Keep it alive until the call returns and all concurrent signaling ends. Release result buffers and handles with the library functions that allocated them. Document nullability, sizes, ownership, and concurrent use per function. Recoverable failures and catchable panics become errors at this boundary. Fatal failures may terminate the host process. Bound depth, node count, pages, fonts, decoded dimensions, and memory. Forbid `unsafe` in the core and review our crates that cross native boundaries, including the C ABI, bindings, and external adapters.

## Bindings and local distribution

| Language | Integration | Planned artifact |
|---|---|---|
| Rust | Idiomatic Rust facade (`ferrink` crate wrapping `render-core`) | `ferrink` crate (`cargo add ferrink`) |
| C | C ABI and header | Shared library and matching header |
| Python | PyO3 | Native wheels |
| JavaScript/TypeScript | Node-API addon and TypeScript types | npm package with optional dependencies by OS, architecture, and libc where applicable |
| Java | JNI over C ABI | Maven artifact and native libraries per target, loadable from a configured path |
| Go | cgo over C ABI | Go module with cgo and a C compiler enabled. Install the C package separately and discover it with `pkg-config`. |
| .NET | P/Invoke over C ABI | NuGet package with native assets by platform |
| WebAssembly | Pure-Rust compilation (`wasm32-unknown-unknown` / WASI) and JS/TS wrapper | Browser, edge-worker, and WASI WASM module with explicit in-memory resource and font injection |

Adapters may call the Rust facade directly when their tooling integrates Rust. Bindings translate types, errors, and concurrency into language conventions. Async APIs run rendering off the event-loop thread. Test cleanup, conversions, supported concurrency, cancellation, and the shared document matrix. Node-API targets Node.js. Browser bindings require a separate decision and validation.

## Alternatives and consequences

Separate engines per language would introduce behavioral differences. Using a subprocess for every binding would simplify the memory boundary and add serialization and startup overhead. A shared native engine requires a build matrix, dependency checks, and memory-boundary testing. Process isolation remains available for untrusted input.

References: [Node-API](https://nodejs.org/learn/modules/abi-stability), [Python packaging](https://packaging.python.org/en/latest/guides/packaging-binary-extensions/), [cgo](https://pkg.go.dev/cmd/cgo), [FFI in the Rustonomicon](https://doc.rust-lang.org/nomicon/ffi.html).
