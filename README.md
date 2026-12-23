# Ferrink

**Languages:** English · [Português](docs/pt-BR/README.md) · [Español](docs/es/README.md)

**The open-source document engine, built in Rust** (*Ferrum + Ink*, `Apache-2.0`). Ferrink is an experimental Rust `HTML/CSS → PDF` document engine, CLI, and benchmark workspace (**Ferrink Bench**). The goal is to demonstrate better efficiency, speed and scalability than reference engines, with measurable fidelity. No performance advantage has been established yet; packages remain unpublished (`publish = false`) prior to `v0.1`, and external-PDF manipulation subcommands such as `ferrink merge` remain planned post-consolidation.

The native renderer implements pagination, invoices, and real-document capabilities: modular 8-stage pipeline (`parse`, `normalize`, `styles`, `layout`, `fragment`, `draw`, `pdf`), explicit encodings, pinned embedded TrueType fonts plus `@font-face` and content-addressed asset caching, OpenType shaping (`harfrust`), UAX #14 line breaking, `/ToUnicode` CMaps, PNG/JPEG images (`/SMask` alpha), vector SVG (`path`, transforms, clipping, gradients, text), CSS cascade with combinators/attribute/structural selectors, box model (padding, margins, `border-radius`, border styles, `opacity`, `display: inline-block`), lists (`ul`/`ol`/`dl`), multi-column layout, fixed-layout tables (`border-collapse: collapse/separate`, `border-spacing`, `caption`, `colspan`/`rowspan`), `orphans`/`widows`, `@page` A4/margin boxes (`counter(page)`/`counter(pages)`), internal/external links, hierarchical `/Outlines` bookmarks, `/Info` metadata, ISO 32000 structural screening (`ferrink validate --iso32000`), strict-mode diagnostics, resource limits, and deny-by-default external resources. It renders the corpus fixtures (`invoice`, `table-240`, `table-1200`, `images`, `svg`, `contract`, `page-breaks`, `table-spans`, `columns`, `labels`, `typography_ltr`, `typography`) and the versioned real-document catalog ([tests/corpus/real/catalog.json](tests/corpus/real/catalog.json)) natively against two readers and WeasyPrint (`tests/fidelity/invoice.py`, `tests/table_fidelity.py`, `tests/real_document_validation.py`; see the [compatibility matrix](docs/en/compatibility.md)). Basic UAX #9 RTL bidi (`unicode-bidi`, `harfrust` RTL shaping, `dir="ltr|rtl|auto"`, CSS `direction: ltr|rtl`, default RTL right alignment) is implemented for the unmodified `typography` fixture; CSS `unicode-bidi` overrides, logical box properties (`margin-inline`, `padding-inline`, `border-inline`), and scripts beyond the opt-in inline subset remain planned for M8. Flexbox and Grid support is partial, including constrained column and wrapping row flex layouts and equal-track static Grid. Custom properties and `var()` support is limited to `color`, `font-size`, `width`, and `margin-left` in ordinary rules and inline styles. `:root` supports token definitions and inherited color and font size. See the compatibility matrix for restrictions. The persistent worker can alternatively delegate rendering to WeasyPrint. The [intermediate native baseline](bench/baseline/static-native/README.md) is a historical shared-VM diagnostic from before font subsetting. It does not establish a performance advantage, and the M5 dedicated-runner gate remains pending. Neither path is ready for production.

| Path | Purpose |
|---|---|
| [ferrink](crates/core) | Narrow public Rust facade library |
| [ferrink-cli](crates/cli) | Standalone `ferrink` CLI (`render`, `inspect`, `validate`, `coverage`) |
| [render-core](crates/core/engine) | Internal rendering pipeline, layout, pagination, inspection, and PDF emitter |
| [pdf-worker](crates/worker) | Persistent worker (`--native`, `--job-protocol`, `--profile-protocol`, and `--delegate`) |
| [fuzz](fuzz) | Initial `cargo-fuzz` targets for HTML, CSS, SVG, and table pagination |
| [bench](bench) | **Ferrink Bench** Python corpus and differential benchmarks |
| [baseline](bench/baseline/README.md) | Historical reference-engine measurements |
| [docs](docs) | Architecture, roadmap, protocol, quality and development pipeline |

## Getting started

The current toolchain is pinned in [rust-toolchain.toml](rust-toolchain.toml). For benchmark dependencies and reference engines, follow the [benchmark guide](docs/en/benchmark.md).

```bash
cargo test --locked --workspace
cargo run --locked -p ferrink-cli -- render tests/corpus/real/business-letter.html \
  --allow-asset-dir tests/corpus/real -o runs/quick/business-letter.pdf \
  --layout-json runs/quick/business-letter.layout.json
cargo run --locked -p ferrink-cli -- validate runs/quick/business-letter.pdf
cargo build --locked --release -p ferrink-worker
python -m bench corpus
python -m bench verify --tag quick
```

The native worker uses a framed protocol rather than writing a PDF directly. See the [current usage guide](docs/en/usage.md) and [worker protocol](docs/en/worker-protocol.md). `--delegate` exercises integration with an external renderer; it is not native rendering.

The [roadmap](docs/en/roadmap.md) defines milestones and evidence. The [experimental development pipeline](docs/en/development-pipeline.md) runs bounded implementation, test and review rounds; it does not automatically merge changes. [Agent instructions](AGENTS.md) define development and review practices. Licensed under [Apache-2.0](LICENSE) (see [third-party notices](NOTICE), [security policy](SECURITY.md), and [contributing guide](CONTRIBUTING.md)).

## Documentation languages

The project maintains documentation in English, Brazilian Portuguese and Spanish. Translation of the existing detailed documents is in progress; see the [documentation language status](docs/TRANSLATIONS.md). Existing Portuguese-only pages must not be interpreted as available in all languages.
