# PDF Render

**Languages:** English · [Português](docs/pt-BR/README.md) · [Español](docs/es/README.md)

An experimental Rust HTML-to-PDF engine and benchmark workspace. The goal is to demonstrate better efficiency, speed and scalability than reference engines, with measurable fidelity. No performance advantage has been established yet.

The native renderer currently supports limited unstyled text; it does not support CSS, tables, images or scripts. The persistent worker can alternatively delegate rendering to WeasyPrint. The existing baseline measures reference engines, not native engine performance. Neither path is ready for production.

| Path | Purpose |
|---|---|
| [render-core](crates/render-core) | Rust rendering contract and experimental native renderer |
| [pdf-worker](crates/pdf-worker) | Persistent worker and delegate adapter |
| [pdfbench](pdfbench) | Python corpus and benchmarks |
| [baseline](baseline/README.md) | Historical reference-engine measurements |
| [docs](docs) | Architecture, roadmap, protocol, quality and M1 pipeline |

## Getting started

The current toolchain is pinned in [rust-toolchain.toml](rust-toolchain.toml). For benchmark dependencies and reference engines, follow the [benchmark guide](docs/benchmark.md).

```bash
cargo test --locked --workspace
cargo build --locked --release -p pdf-worker
python -m pdfbench corpus
python -m pdfbench verify --tag quick
```

The native worker uses a framed protocol rather than writing a PDF directly. See the [current usage guide](docs/en/usage.md) and [worker protocol](docs/en/worker-protocol.md). `--delegate` exercises integration with an external renderer; it is not native rendering.

The [roadmap](docs/en/roadmap.md) defines milestones and evidence. The [experimental M1 pipeline](docs/en/m1-pipeline.md) runs one isolated implementation and review cycle; it does not automatically approve or merge changes. [Agent instructions](AGENTS.md) define development and review practices.

## Documentation languages

The project maintains documentation in English, Brazilian Portuguese and Spanish. Translation of the existing detailed documents is in progress; see the [documentation language status](docs/TRANSLATIONS.md). Existing Portuguese-only pages must not be interpreted as available in all languages.
