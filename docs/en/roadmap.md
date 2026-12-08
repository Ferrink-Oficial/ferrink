# HTML-to-PDF engine roadmap

Objective: build a library and engine capable of rendering HTML to PDF with broad web-platform compatibility, print CSS and professional publishing, and demonstrate superior performance, efficiency and scalability against alternatives under comparable conditions. There are no deadlines. Unlimited resources do not remove the need for implementation, evidence, explicit limits or validation.

Scope includes HTML, CSS, JavaScript, dynamic content, long documents, internationalization, graphics, accessibility, PDF profiles, security and distributed operation. Early milestones do not exclude later capabilities. No comparison restricted to a corpus proves universal superiority; claims must identify their population and conditions.

## Milestones and detailed specifications

M1–M3 detailed specifications are available in English; the remaining linked detailed specifications are currently in Portuguese while translations are pending.

| Milestone | Objective | Details |
|---|---|---|
| M1 | Foundations and text | [Architecture, fonts, Unicode and PDF](roadmap/m1-m3.md#m1--foundations-and-text) |
| M2 | First native invoice | [HTML, CSS, boxes and tables](roadmap/m1-m3.md#m2--first-native-invoice) |
| M3 | Pagination and long tables | [Fragmentation, counters and tables](roadmap/m1-m3.md#m3--pagination-and-long-tables) |
| M4 | Real-document capabilities | [Images, SVG, documents and layouts](roadmap/m4-m7.md#m4--real-document-capabilities) |
| M5 | Performance and scale | [Reproducible comparison and cost](roadmap/m4-m7.md#m5--performance-and-scale) |
| M6 | Resilience and production | [Isolation, API and operations](roadmap/m4-m7.md#m6--resilience-and-production) |
| M7 | Specialized PDF | [Accessibility and conformance](roadmap/m4-m7.md#m7--specialized-pdf) |
| M8 | Broad web compatibility | [HTML, CSS and JavaScript](roadmap/m8-m10.md#m8--broad-web-compatibility) |
| M9 | Advanced publishing | [Publishing features](roadmap/m8-m10.md#m9--advanced-publishing) |
| M10 | Distributed scale and evolution | [Service, ecosystem and maintenance](roadmap/m8-m10.md#m10--distributed-scale-and-evolution) |
| M11 | Documentation and experience | [Guides, examples and validation](roadmap/m11-documentation.md) |

Dependencies are technical, not chronological: M2 depends on the relevant M1 foundations; M3 depends on M2; M4 depends on its components and its complete typography fixture depends on M8 bidi; M5 depends on fidelity-validated candidates and the M8 runtime for the JavaScript population; M6 has requirements applicable from M1; M7–M11 can advance in parallel when their dependencies are ready. In M10, implement bindings before documenting and testing them in M11; closing M10 requires M11. M5 and M6 do not mean coverage expansion is complete.

## Completion and validation

The [validation plan](roadmap/validation.md) defines evidence, micro and macro tests, CI, benchmarking, evals, determinism and common acceptance criteria. Each milestone item specifies inputs, observables and validation methods; pending detailed matrices, versions and thresholds must be completed and versioned before running the gate, and their absence blocks completion. A checkbox can only be marked with traceable evidence, reproducible execution and a negative check of the test itself; pending targets do not count as success. Every milestone requires all items and dependencies, not just evaluation or documentation.

**Current state:** the native engine completes milestones M1 and M2 (`render-core` modular 8-stage pipeline, explicit encodings, pinned embedded TrueType fonts, `harfrust` shaping, UAX #14 line breaking, `/ToUnicode`, CSS cascade with `font` shorthand, box model, fixed-layout collapsed-border tables, `@page` A4/margin boxes with `counter(page)`/`counter(pages)`, strict diagnostics, limits, deny-by-default resources, two-reader validation via `pypdf` and `pypdfium2`, and frozen-threshold differential validation of `invoice` against WeasyPrint in `tests/invoice_validation.py`). M3+ multipage table repetition/fragmentation, M4+ images/SVG, and comparative native benchmarks remain open; the configured strict `pdfbench` gate still tests the delegated reference worker. Current load testing validates PDF framing only and uses a closed workload. See [usage](usage.md), [benchmark](benchmark.md), [quality](quality.md) and [baseline](../../baseline/README.md).

## Technical references

- [WeasyPrint: HTML, CSS, fonts, PDF and supported features](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html); [untrusted content risks](https://doc.courtbouillon.org/weasyprint/stable/common_use_cases.html).
- [Puppeteer: PDF printing](https://pptr.dev/api/puppeteer.page.pdf) and [PDF options](https://pptr.dev/api/puppeteer.pdfoptions); [Prince: paged media](https://www.princexml.com/doc/paged/).
- [CSS Fragmentation](https://www.w3.org/TR/css-break-3/), [Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/), [PDF and ToUnicode](https://pdf-issues.pdfa.org/32000-2-2020/clause09.html), [veraPDF validation](https://docs.verapdf.org/validation/).

GitHub issues and milestones track execution; these versioned documents define the completion contract. Scope or criteria changes require traceable changes and cross-review, with affected issues updated.
