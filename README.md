# PDF Render

**Languages:** English · [Português](docs/pt-BR/README.md) · [Español](docs/es/README.md)

An experimental Rust HTML-to-PDF engine and benchmark workspace. The goal is to demonstrate better efficiency, speed and scalability than reference engines, with measurable fidelity. No performance advantage has been established yet.

The native renderer implements Foundations, invoice, pagination, and real-document capabilities (M4): modular 8-stage pipeline (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`), explicit encodings, pinned embedded TrueType fonts plus `@font-face` and content-addressed asset caching, OpenType shaping (`harfrust`), UAX #14 line breaking, `/ToUnicode` CMaps, PNG/JPEG images (`/SMask` alpha), vector SVG (`path`, transforms, clipping, gradients, text), CSS cascade with combinators/attribute/structural selectors, box model (padding, margins, `border-radius`, border styles, `opacity`, `display: inline-block`), lists (`ul`/`ol`/`dl`), multi-column layout, fixed-layout tables (`border-collapse: collapse/separate`, `border-spacing`, `caption`, `colspan`/`rowspan`), `orphans`/`widows`, `@page` A4/margin boxes (`counter(page)`/`counter(pages)`), internal/external links, hierarchical `/Outlines` bookmarks, `/Info` metadata, strict-mode diagnostics, resource limits, and deny-by-default external resources. It renders the M2/M3/M4 corpus fixtures (`invoice`, `table-240`, `table-1200`, `images`, `svg`, `contract`, `page-breaks`, `table-spans`, `columns`, `labels`, `typography_ltr`) and the versioned real-document catalog ([corpus/real/catalog.json](corpus/real/catalog.json)) natively against two readers and WeasyPrint (`tests/invoice_validation.py`, `tests/table_fidelity.py`, `tests/m4_validation.py`; see the [compatibility matrix](docs/en/compatibility.md)). Scripts, flexbox/grid, and Arabic RTL bidirectional layout (`bidi-rtl-unsupported`) remain planned for M8. The persistent worker can alternatively delegate rendering to WeasyPrint. The existing baseline measures reference engines, not native engine performance. Neither path is ready for production.

| Path | Purpose |
|---|---|
| [render-core](crates/render-core) | Rust rendering contract and experimental native renderer |
| [pdf-worker](crates/pdf-worker) | Persistent worker and delegate adapter |
| [pdfbench](pdfbench) | Python corpus and benchmarks |
| [baseline](baseline/README.md) | Historical reference-engine measurements |
| [docs](docs) | Architecture, roadmap, protocol, quality and development pipeline |

## Getting started

The current toolchain is pinned in [rust-toolchain.toml](rust-toolchain.toml). For benchmark dependencies and reference engines, follow the [benchmark guide](docs/en/benchmark.md).

```bash
cargo test --locked --workspace
cargo build --locked --release -p pdf-worker
python -m pdfbench corpus
python -m pdfbench verify --tag quick
```

The native worker uses a framed protocol rather than writing a PDF directly. See the [current usage guide](docs/en/usage.md) and [worker protocol](docs/en/worker-protocol.md). `--delegate` exercises integration with an external renderer; it is not native rendering.

The [roadmap](docs/en/roadmap.md) defines milestones and evidence. The [experimental development pipeline](docs/en/development-pipeline.md) runs bounded implementation, test and review rounds; it does not automatically merge changes. [Agent instructions](AGENTS.md) define development and review practices.

## Documentation languages

The project maintains documentation in English, Brazilian Portuguese and Spanish. Translation of the existing detailed documents is in progress; see the [documentation language status](docs/TRANSLATIONS.md). Existing Portuguese-only pages must not be interpreted as available in all languages.
