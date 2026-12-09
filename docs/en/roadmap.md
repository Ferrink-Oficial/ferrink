# HTML-to-PDF engine roadmap

Objective: build a library and engine capable of rendering HTML to PDF with broad web-platform compatibility, print CSS and professional publishing, and demonstrate superior performance, efficiency and scalability against alternatives under comparable conditions. There are no deadlines. Unlimited resources do not remove the need for implementation, evidence, explicit limits or validation.

Scope includes HTML, CSS, JavaScript, dynamic content, long documents, internationalization, graphics, accessibility, PDF profiles, security and distributed operation. Early milestones do not exclude later capabilities. No comparison restricted to a corpus proves universal superiority; claims must identify their population and conditions.

## Milestones and detailed specifications

Detailed specifications are available in English, Brazilian Portuguese and Spanish.

| Milestone | Objective | Details |
|---|---|---|
| Foundations | Foundations and text | [Architecture, fonts, Unicode and PDF](roadmap/foundations-invoice-pagination.md#foundations-and-text) |
| Invoice | First native invoice | [HTML, CSS, boxes and tables](roadmap/foundations-invoice-pagination.md#first-native-invoice) |
| Pagination | Pagination and long tables | [Fragmentation, counters and tables](roadmap/foundations-invoice-pagination.md#pagination-and-long-tables) |
| real-document capabilities | Real-document capabilities | [Images, SVG, documents and layouts](roadmap/documents-performance-production-pdf.md#real-document-capabilities) |
| performance and scale | Performance and scale | [Reproducible comparison and cost](roadmap/documents-performance-production-pdf.md#performance-and-scale) |
| resilience and production | Resilience and production | [Isolation, API and operations](roadmap/documents-performance-production-pdf.md#resilience-and-production) |
| PDF profiles | Specialized PDF | [Accessibility and conformance](roadmap/documents-performance-production-pdf.md#specialized-pdf) |
| web compatibility | Broad web compatibility | [HTML, CSS and JavaScript](roadmap/web-publishing-ecosystem.md#broad-web-compatibility) |
| advanced publishing | Advanced publishing | [Publishing features](roadmap/web-publishing-ecosystem.md#advanced-publishing) |
| distributed scale and evolution | Distributed scale and evolution | [Service, ecosystem and maintenance](roadmap/web-publishing-ecosystem.md#distributed-scale-and-evolution) |
| documentation and experience | Documentation and experience | [Guides, examples and validation](roadmap/documentation-experience.md) |

Dependencies are technical, not chronological: the invoice depends on the relevant foundations; pagination depends on the invoice; real-document capabilities depends on its components and its complete typography fixture depends on web compatibility bidi; performance and scale depends on fidelity-validated candidates and the web compatibility runtime for the JavaScript population; resilience and production has requirements applicable from the foundations; PDF profiles through documentation can advance in parallel when their dependencies are ready. In distributed scale and evolution, implement bindings before documenting and testing them in documentation and experience; closing distributed scale and evolution requires documentation and experience. performance and scale and resilience and production do not mean coverage expansion is complete.

## Completion and validation

The [validation plan](roadmap/validation.md) defines evidence, micro and macro tests, CI, benchmarking, evals, determinism and common acceptance criteria. Each milestone item specifies inputs, observables and validation methods; pending detailed matrices, versions and thresholds must be completed and versioned before running the gate, and their absence blocks completion. A checkbox can only be marked with traceable evidence, reproducible execution and a negative check of the test itself; pending targets do not count as success. Every milestone requires all items and dependencies, not just evaluation or documentation.

**Current state:** the native engine implements foundations, invoices, pagination, and real-document capabilities (`render-core` modular 8-stage pipeline, explicit encodings, pinned embedded TrueType fonts plus `@font-face` and content-addressed asset caching, `harfrust` shaping, UAX #14 line breaking, `/ToUnicode`, PNG/JPEG images with `/SMask`, vector SVG, CSS cascade with `font` shorthand, combinators, attribute/structural selectors, box model with `border-radius`/`opacity`/`inline-block`, lists, multi-column layout, fixed-layout tables with `colspan`/`rowspan`/`caption`/`border-spacing`, `orphans`/`widows`, `@page` A4/margin boxes with `counter(page)`/`counter(pages)`, internal/external links, `/Outlines` bookmarks, `/Info` metadata, strict diagnostics, limits, deny-by-default resources, two-reader validation via `pypdf` and `pypdfium2`, differential validation against WeasyPrint in `tests/invoice_validation.py`, `tests/table_fidelity.py`, and `tests/real_document_validation.py`, plus the versioned catalog [corpus/real/catalog.json](../../corpus/real/catalog.json) and [compatibility matrix](compatibility.md)). Complex Arabic RTL bidi (`bidi-rtl-unsupported`), flex/grid, scripts, PDF/A/UA, and controlled comparative native performance remain open; the configured strict `pdfbench` gate still tests the delegated reference worker. Current load testing validates PDF framing only and uses a closed workload. See [usage](usage.md), [compatibility](compatibility.md), [benchmark](benchmark.md), [quality](quality.md) and [baseline](../../baseline/README.md).

## Technical references

- [WeasyPrint: HTML, CSS, fonts, PDF and supported features](https://doc.courtbouillon.org/weasyprint/stable/api_reference.html); [untrusted content risks](https://doc.courtbouillon.org/weasyprint/stable/common_use_cases.html).
- [Puppeteer: PDF printing](https://pptr.dev/api/puppeteer.page.pdf) and [PDF options](https://pptr.dev/api/puppeteer.pdfoptions); [Prince: paged media](https://www.princexml.com/doc/paged/).
- [CSS Fragmentation](https://www.w3.org/TR/css-break-3/), [Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/), [PDF and ToUnicode](https://pdf-issues.pdfa.org/32000-2-2020/clause09.html), [veraPDF validation](https://docs.verapdf.org/validation/).

GitHub issues and milestones track execution; these versioned documents define the completion contract. Scope or criteria changes require traceable changes and cross-review, with affected issues updated.
