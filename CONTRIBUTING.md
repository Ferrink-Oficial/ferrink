# Contributing to Ferrink

Thank you for your interest in contributing to **Ferrink** — the open-source document engine built in Rust.

By submitting a contribution (pull request, patch, documentation, or test fixture), you agree that your contribution is licensed under the **[Apache License, Version 2.0](LICENSE)** (Section 5) and that you follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## Core Engineering Principles

1. **Evidence over claims:** State actual behavior and explicit limitations. Do not claim standards compliance, visual fidelity, or performance superiority without reproducible test or benchmark evidence. Do not equate delegated worker execution with native rendering, or PDF byte framing with structural PDF validity.
2. **Fail closed, never silently drop content:** Identify the applicable [roadmap](docs/en/roadmap.md) criterion. Unsupported layout-affecting features must produce identifiable diagnostics (and fail closed in `CompatibilityMode::Strict`) rather than silently discarding content.
3. **Safety and dependency policy:** `unsafe_code = "forbid"` is enforced across the Rust workspace (`Cargo.toml`). External files and network access remain denied by default (`DenyAllResolver`). Any new dependency must satisfy `deny.toml` permissive license and advisory gates (`Apache-2.0`, `MIT`, `BSD-3-Clause`, `Unicode-3.0`, `Zlib`). Never commit secrets, personal data (PII), third-party proprietary documents, or unlicensed fonts.
4. **Comprehensive test coverage:** Every functional change requires positive, negative, boundary, and regression tests, including multi-page fragmentation interactions where applicable.

## Language and Trilingual Documentation Policy

- **Code and collaboration:** Use **English** for all Rust/Python code, identifiers, comments, commit messages, issues, and pull requests. Do not translate CLI flags, code identifiers, or literal API values.
- **User-facing documentation:** Documentation is maintained simultaneously in **English** (`README.md`, `docs/en/`), **Brazilian Portuguese** (`docs/`, `docs/pt-BR/`), and **Spanish** (`docs/es/`).
- Whenever a change affects usage, architecture, roadmap contracts, the [compatibility matrix](docs/en/compatibility.md), or the [changelog](docs/en/changelog.md), update all three languages in the **same pull request** and keep [docs/TRANSLATIONS.md](docs/TRANSLATIONS.md) accurate. Mark unimplemented APIs, CLI subcommands, and language bindings explicitly as **planned**, never functional.

## Local Verification Before Opening a Pull Request

Ensure the pinned Rust toolchain ([rust-toolchain.toml](rust-toolchain.toml)), Python 3.11+ virtual environment ([requirements.txt](requirements.txt)), and Node.js 22.12.0+ (for `site/`) are configured.

### 1. Rust formatting, lints, and tests

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p ferrink-worker
```

If you have `cargo-deny` installed locally, also run:

```bash
cargo deny check advisories licenses sources --locked
```

### 2. Python benchmark and independent two-reader PDF validation

```bash
. .venv/bin/activate
python -m unittest discover -s tests -v
python -m unittest discover -s bench/tests -v
python tests/native_pdf_validation.py
python tests/fidelity/invoice.py --output runs/local/invoice/report.json
python tests/fidelity/table.py --output runs/local/tables
python tests/table_fidelity.py --output runs/local/table-fidelity
python tests/real_document_validation.py --output runs/local/real-documents/report.json
```

### 3. Trilingual documentation staging and Docusaurus build

Whenever Markdown files under `README.md`, `bench/baseline/README.md`, `docs/`, or `site/` change, verify that all three locales stage and compile without broken links or anchors:

```bash
cd site
npm ci
npm run build
```

## Pull Request Checklist

- [ ] Identifies the roadmap milestone/item and documents actual behavior and limits.
- [ ] Includes micro and macro tests (positive, negative, boundary, and pagination cases).
- [ ] Passes `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, and independent PDF reader validations (`pypdf` + `pypdfium2`).
- [ ] Updates affected docs, compatibility matrix, and changelog across `en`, `pt-BR`, and `es`, and passes `npm run build` in `site/`.
- [ ] Contains no secrets, PII, OS metadata files (`:Zone.Identifier`, `.DS_Store`), or unapproved dependency licenses.
