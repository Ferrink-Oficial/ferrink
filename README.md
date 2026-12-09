# PDF Render

**Languages:** English · [Português](docs/pt-BR/README.md) · [Español](docs/es/README.md)

An experimental Rust HTML-to-PDF engine and benchmark workspace. The goal is to demonstrate better efficiency, speed and scalability than reference engines, with measurable fidelity. No performance advantage has been established yet.

The native renderer implements Foundations, invoice and pagination: modular 8-stage pipeline (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`), explicit encodings, pinned embedded TrueType fonts (`DejaVu` and `Liberation Sans` in `assets/fonts`), OpenType shaping (`harfrust`), UAX #14 line breaking, `/ToUnicode` CMaps, CSS cascade (`font` shorthand, specificity, `!important`), box model (`box-sizing`, widths, heights, padding, margins, solid borders, backgrounds), fixed-layout tables (`border-collapse: collapse/separate`), `@page` A4/margin boxes (`counter(page)`/`counter(pages)`), strict-mode diagnostics, resource limits, and deny-by-default external resources. It renders the corpus `invoice` fixture natively with verified fidelity against WeasyPrint (`tests/invoice_validation.py`), and renders the long tables with two-reader checks and per-page comparison against WeasyPrint (`tests/table_fidelity.py`). Images/SVG and scripts/RTL/bidi remain incomplete. Table headers repeat on continuation pages, and oversized body rows split between cell lines. The persistent worker can alternatively delegate rendering to WeasyPrint. The existing baseline measures reference engines, not native engine performance. Neither path is ready for production.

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
